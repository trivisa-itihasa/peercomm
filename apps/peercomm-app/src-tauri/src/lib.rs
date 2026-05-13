mod stream_server;
mod media_capture;
mod webrtc_manager;
mod video_encoder;

use futures::{SinkExt, StreamExt};
use peercomm_types::*;
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;

use stream_server::{StreamServerState, start_stream_server};
use media_capture::{CameraCapture, start_camera_loop};
use webrtc_manager::{WebRtcPeer, create_video_track};

const LAN_MULTICAST_ADDR: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0x7b);
const LAN_MULTICAST_PORT: u16 = 34567;

pub struct AppState {
    ws_tx: Arc<Mutex<Option<mpsc::UnboundedSender<WsMessage>>>>,
    peer_id: PeerId,
    room_id: Arc<RwLock<Option<RoomId>>>,
    lan_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    webrtc_peer: Arc<Mutex<Option<Arc<WebRtcPeer>>>>,
    stream_state: Arc<RwLock<StreamServerState>>,
    camera_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    stream_port: Arc<Mutex<Option<u16>>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            ws_tx: Arc::new(Mutex::new(None)),
            peer_id: PeerId::new(),
            room_id: Arc::new(RwLock::new(None)),
            lan_handle: Arc::new(Mutex::new(None)),
            webrtc_peer: Arc::new(Mutex::new(None)),
            stream_state: StreamServerState::new(),
            camera_handle: Arc::new(Mutex::new(None)),
            stream_port: Arc::new(Mutex::new(None)),
        }
    }
}

#[derive(serde::Serialize, Clone)]
struct LanPeerEvent {
    room_id: String,
    peer_id: String,
    address: String,
}

#[derive(serde::Serialize, Clone)]
struct StreamUrls {
    local: String,
    remote: String,
}

#[tauri::command]
async fn connect_signaling(
    app: AppHandle,
    state: State<'_, AppState>,
    room_id: String,
    server_url: String,
) -> Result<String, String> {
    let url = url::Url::parse(&server_url).map_err(|e| format!("Invalid URL: {}", e))?;

    let (ws_stream, _) = connect_async(url.to_string()).await.map_err(|e| format!("WebSocket connect failed: {}", e))?;
    println!("[PeerComm Tauri] WebSocket connected to {}", url);
    let (mut write, mut read) = ws_stream.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<WsMessage>();

    {
        let mut guard = state.ws_tx.lock().await;
        *guard = Some(tx.clone());
    }
    {
        let mut guard = state.room_id.write().await;
        *guard = Some(RoomId(room_id.clone()));
    }

    let join_msg = ClientMessage::Join {
        room_id: RoomId(room_id.clone()),
        peer_id: state.peer_id.clone(),
    };
    let join_text = serde_json::to_string(&join_msg).map_err(|e| e.to_string())?;
    println!("[PeerComm Tauri] Sending join message: {}", join_text);
    let _ = write.send(WsMessage::Text(join_text.into())).await;

    let write_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write.send(msg).await.is_err() {
                break;
            }
        }
    });

    let app_clone = app.clone();
    let peer_id_clone = state.peer_id.0.clone();
    let webrtc_peer_clone = state.webrtc_peer.clone();
    let ws_tx_clone = state.ws_tx.clone();
    let read_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = read.next().await {
            if let WsMessage::Text(text) = msg {
                println!("[PeerComm Tauri] WS received: {}", text);
                match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(ServerMessage::PeerJoined { peer_id }) => {
                        let _ = app_clone.emit("peer_joined", peer_id.0.clone());
                        let pc = {
                            let guard = webrtc_peer_clone.lock().await;
                            guard.clone()
                        };
                        let ws_tx = ws_tx_clone.clone();
                        let target_peer = peer_id.clone();
                        let local_id = peer_id_clone.clone();
                        if local_id < target_peer.0 {
                            tokio::spawn(async move {
                                if let Some(pc) = pc {
                                    if let Some(offer) = pc.create_offer().await.ok() {
                                        let payload = SignalPayload::Offer { sdp: offer.sdp };
                                        let guard = ws_tx.lock().await;
                                        if let Some(tx) = guard.as_ref() {
                                            let msg = ClientMessage::Signal {
                                                target: target_peer,
                                                payload,
                                            };
                                            if let Ok(text) = serde_json::to_string(&msg) {
                                                let _ = tx.send(WsMessage::Text(text.into()));
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    }
                    Ok(ServerMessage::PeerLeft { peer_id }) => {
                        let _ = app_clone.emit("peer_left", peer_id.0.clone());
                    }
                    Ok(ServerMessage::Signal { from, payload }) => {
                        let _ = app_clone.emit("signal_received", (from.0.clone(), payload.clone()));
                        let pc = {
                            let guard = webrtc_peer_clone.lock().await;
                            guard.clone()
                        };
                        let ws_tx = ws_tx_clone.clone();
                        tokio::spawn(async move {
                            if let Some(pc) = pc {
                                match payload {
                                    SignalPayload::Offer { sdp } => {
                                        if let Ok(offer) = RTCSessionDescription::offer(sdp) {
                                            if let Some(answer) = pc.create_answer(offer).await.ok() {
                                                let answer_payload = SignalPayload::Answer { sdp: answer.sdp };
                                                let guard = ws_tx.lock().await;
                                                if let Some(tx) = guard.as_ref() {
                                                    let msg = ClientMessage::Signal {
                                                        target: from,
                                                        payload: answer_payload,
                                                    };
                                                    if let Ok(text) = serde_json::to_string(&msg) {
                                                        let _ = tx.send(WsMessage::Text(text.into()));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    SignalPayload::Answer { sdp } => {
                                        if let Ok(answer) = RTCSessionDescription::answer(sdp) {
                                            let _ = pc.set_remote_description(answer).await;
                                        }
                                    }
                                    SignalPayload::IceCandidate { candidate, sdp_mid, sdp_m_line_index } => {
                                        let _ = pc.add_ice_candidate(candidate, sdp_mid, sdp_m_line_index.map(|v| v as u16)).await;
                                    }
                                }
                            }
                        });
                    }
                    Ok(ServerMessage::Error { message }) => {
                        let _ = app_clone.emit("signaling_error", message);
                    }
                    _ => {}
                }
            }
        }
    });

    tokio::spawn(async move {
        let _ = tokio::join!(write_task, read_task);
    });

    Ok(state.peer_id.0.clone())
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.ws_tx.lock().await;
    *guard = None;
    let mut room = state.room_id.write().await;
    *room = None;
    Ok(())
}

#[tauri::command]
async fn send_signal(
    state: State<'_, AppState>,
    target: String,
    payload: SignalPayload,
) -> Result<(), String> {
    let guard = state.ws_tx.lock().await;
    if let Some(tx) = guard.as_ref() {
        let msg = ClientMessage::Signal {
            target: PeerId(target),
            payload,
        };
        let text = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
        let _ = tx.send(WsMessage::Text(text.into()));
        Ok(())
    } else {
        Err("Not connected to signaling server".into())
    }
}

#[tauri::command]
async fn get_peer_id(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.peer_id.0.clone())
}

#[tauri::command]
async fn start_call(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StreamUrls, String> {
    // Start stream server
    let stream_state = state.stream_state.clone();
    let port = start_stream_server(stream_state.clone()).await
        .map_err(|e| format!("Failed to start stream server: {}", e))?;
    {
        let mut guard = state.stream_port.lock().await;
        *guard = Some(port);
    }

    let app_ice = app.clone();
    let app_state = app.clone();
    let app_remote = app.clone();
    let peer = WebRtcPeer::new(
        Box::new(move |candidate, sdp_mid, sdp_mline_index| {
            let _ = app_ice.emit("ice_candidate", (candidate, sdp_mid, sdp_mline_index));
        }),
        Box::new(move |s| {
            let state_str = match s {
                RTCPeerConnectionState::New => "new",
                RTCPeerConnectionState::Connecting => "connecting",
                RTCPeerConnectionState::Connected => "connected",
                RTCPeerConnectionState::Disconnected => "disconnected",
                RTCPeerConnectionState::Failed => "failed",
                RTCPeerConnectionState::Closed => "closed",
                _ => "unknown",
            };
            let _ = app_state.emit("connection_state_changed", state_str);
        }),
        Box::new(move || {
            let _ = app_remote.emit("remote_stream_ready", ());
        }),
    ).await.map_err(|e| format!("WebRTC peer creation failed: {}", e))?;

    // Create video track and add to peer connection
    let video_track = create_video_track("video".to_owned(), "stream".to_owned());
    peer.add_video_track(video_track.clone()).await
        .map_err(|e| format!("Failed to add video track: {}", e))?;

    {
        let mut guard = state.webrtc_peer.lock().await;
        *guard = Some(peer);
    }

    // Start camera capture
    let camera = CameraCapture::new()
        .map_err(|e| format!("Camera init failed: {}", e))?;
    let local_stream = {
        let guard = state.stream_state.read().await;
        guard.local_stream.clone()
    };
    let handle = start_camera_loop(camera, local_stream);
    {
        let mut guard = state.camera_handle.lock().await;
        *guard = Some(handle);
    }

    Ok(StreamUrls {
        local: format!("http://127.0.0.1:{}/local", port),
        remote: format!("http://127.0.0.1:{}/remote", port),
    })
}

#[tauri::command]
async fn stop_call(state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut guard = state.camera_handle.lock().await;
        if let Some(handle) = guard.take() {
            handle.abort();
        }
    }
    {
        let mut guard = state.webrtc_peer.lock().await;
        if let Some(peer) = guard.take() {
            peer.close().await;
        }
    }
    {
        let mut guard = state.stream_port.lock().await;
        *guard = None;
    }
    Ok(())
}

#[tauri::command]
async fn get_stream_urls(state: State<'_, AppState>) -> Result<Option<StreamUrls>, String> {
    let guard = state.stream_port.lock().await;
    Ok(guard.map(|port| StreamUrls {
        local: format!("http://127.0.0.1:{}/local", port),
        remote: format!("http://127.0.0.1:{}/remote", port),
    }))
}

#[tauri::command]
async fn start_lan_discovery(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let room_guard = state.room_id.read().await;
    let room_id = match room_guard.as_ref() {
        Some(r) => r.0.clone(),
        None => return Err("Not in a room".into()),
    };
    drop(room_guard);

    let peer_id = state.peer_id.0.clone();

    let socket = UdpSocket::bind(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0))
        .map_err(|e| format!("UDP bind failed: {}", e))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("set_nonblocking failed: {}", e))?;

    let multicast_sock_addr = SocketAddrV6::new(LAN_MULTICAST_ADDR, LAN_MULTICAST_PORT, 0, 0);

    let socket = Arc::new(socket);
    let send_socket = socket.clone();
    let recv_socket = socket.try_clone().map_err(|e| e.to_string())?;

    let beacon = serde_json::json!({
        "room_id": room_id,
        "peer_id": peer_id,
    })
    .to_string();

    let sender_task = tokio::spawn(async move {
        loop {
            let _ = send_socket.send_to(beacon.as_bytes(), &multicast_sock_addr);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    let app_clone = app.clone();
    let room_id_clone = room_id.clone();
    let peer_id_clone = peer_id.clone();
    let receiver_task = tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        loop {
            match recv_socket.recv_from(&mut buf) {
                Ok((len, addr)) => {
                    if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
                            if let (Some(remote_room), Some(remote_peer)) = (
                                json.get("room_id").and_then(|v| v.as_str()),
                                json.get("peer_id").and_then(|v| v.as_str()),
                            ) {
                                if remote_room == room_id_clone && remote_peer != peer_id_clone {
                                    if let SocketAddr::V6(v6_addr) = addr {
                                        let event = LanPeerEvent {
                                            room_id: remote_room.to_string(),
                                            peer_id: remote_peer.to_string(),
                                            address: v6_addr.ip().to_string(),
                                        };
                                        let _ = app_clone.emit("lan_peer_discovered", event);
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Err(_) => break,
            }
        }
    });

    let handle = tokio::spawn(async move {
        let _ = tokio::join!(sender_task, receiver_task);
    });

    let mut guard = state.lan_handle.lock().await;
    *guard = Some(handle);

    Ok(())
}

#[tauri::command]
async fn stop_lan_discovery(state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.lan_handle.lock().await;
    if let Some(handle) = guard.take() {
        handle.abort();
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            connect_signaling,
            disconnect,
            send_signal,
            get_peer_id,
            start_call,
            stop_call,
            get_stream_urls,
            start_lan_discovery,
            stop_lan_discovery,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
