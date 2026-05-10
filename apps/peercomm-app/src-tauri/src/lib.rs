use futures::{SinkExt, StreamExt};
use peercomm_types::*;
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};

const LAN_MULTICAST_ADDR: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0x7b);
const LAN_MULTICAST_PORT: u16 = 34567;

pub struct AppState {
    ws_tx: Arc<Mutex<Option<mpsc::UnboundedSender<WsMessage>>>>,
    peer_id: PeerId,
    room_id: Arc<RwLock<Option<RoomId>>>,
    lan_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            ws_tx: Arc::new(Mutex::new(None)),
            peer_id: PeerId::new(),
            room_id: Arc::new(RwLock::new(None)),
            lan_handle: Arc::new(Mutex::new(None)),
        }
    }
}

#[derive(serde::Serialize, Clone)]
struct LanPeerEvent {
    room_id: String,
    peer_id: String,
    address: String,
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

    // Send join message
    let join_msg = ClientMessage::Join {
        room_id: RoomId(room_id),
        peer_id: state.peer_id.clone(),
    };
    let join_text = serde_json::to_string(&join_msg).map_err(|e| e.to_string())?;
    let _ = write.send(WsMessage::Text(join_text.into())).await;

    // Forward channel -> websocket
    let write_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write.send(msg).await.is_err() {
                break;
            }
        }
    });

    // Read websocket -> tauri events
    let app_clone = app.clone();
    let read_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = read.next().await {
            if let WsMessage::Text(text) = msg {
                match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(ServerMessage::PeerJoined { peer_id }) => {
                        let _ = app_clone.emit("peer_joined", peer_id.0);
                    }
                    Ok(ServerMessage::PeerLeft { peer_id }) => {
                        let _ = app_clone.emit("peer_left", peer_id.0);
                    }
                    Ok(ServerMessage::Signal { from, payload }) => {
                        let _ = app_clone.emit("signal_received", (from.0, payload));
                    }
                    Ok(ServerMessage::Error { message }) => {
                        let _ = app_clone.emit("signaling_error", message);
                    }
                    _ => {}
                }
            }
        }
    });

    // Monitor tasks (optional cleanup)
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
async fn start_lan_discovery(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let room_guard = state.room_id.read().await;
    let room_id = match room_guard.as_ref() {
        Some(r) => r.0.clone(),
        None => return Err("Not in a room".into()),
    };
    drop(room_guard);

    let peer_id = state.peer_id.0.clone();

    // Bind UDP socket
    let socket = UdpSocket::bind(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0))
        .map_err(|e| format!("UDP bind failed: {}", e))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("set_nonblocking failed: {}", e))?;

    // Join multicast group on all interfaces (best effort)
    // Note: precise interface selection is platform-specific; here we rely on the OS routing
    let multicast_sock_addr = SocketAddrV6::new(LAN_MULTICAST_ADDR, LAN_MULTICAST_PORT, 0, 0);

    let socket = Arc::new(socket);
    let send_socket = socket.clone();
    let recv_socket = socket.try_clone().map_err(|e| e.to_string())?;

    let beacon = serde_json::json!({
        "room_id": room_id,
        "peer_id": peer_id,
    })
    .to_string();

    // Beacon sender task
    let sender_task = tokio::spawn(async move {
        loop {
            let _ = send_socket.send_to(beacon.as_bytes(), &multicast_sock_addr);
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // Beacon receiver task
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
            start_lan_discovery,
            stop_lan_discovery,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
