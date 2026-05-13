use axum::{
    extract::{State, WebSocketUpgrade},
    response::IntoResponse,
    routing::get,
    Router,
};
use axum::extract::ws::{Message, WebSocket};
use peercomm_types::*;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use futures::{sink::SinkExt, stream::StreamExt};
use tracing::{info, warn};

struct AppState {
    peers: RwLock<HashMap<PeerId, mpsc::UnboundedSender<Message>>>,
    rooms: RwLock<HashMap<RoomId, Vec<PeerId>>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            peers: RwLock::new(HashMap::new()),
            rooms: RwLock::new(HashMap::new()),
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let state = Arc::new(AppState::new());

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .layer(tower_http::cors::CorsLayer::permissive())
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    info!("Signaling server listening on 0.0.0.0:3000");
    axum::serve(listener, app).await.unwrap();
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();

    // Spawn task to forward messages from channel to WebSocket
    let mut send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut peer_id: Option<PeerId> = None;
    let mut room_id: Option<RoomId> = None;

    // Process incoming messages
    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(text) = msg {
            match serde_json::from_str::<ClientMessage>(&text) {
                Ok(ClientMessage::Join { room_id: rid, peer_id: pid }) => {
                    let mut rooms = state.rooms.write().await;
                    let mut peers = state.peers.write().await;

                    // Check room capacity (MVP: max 2 peers)
                    if let Some(room_peers) = rooms.get(&rid) {
                        if room_peers.len() >= 2 {
                            warn!("Peer {} rejected: room {} is full", pid.0, rid.0);
                            let _ = tx.send(Message::Text(
                                serde_json::to_string(&ServerMessage::Error {
                                    message: "Room is full".to_string(),
                                }).unwrap()
                            ));
                            break;
                        }
                    }

                    peer_id = Some(pid.clone());
                    room_id = Some(rid.clone());

                    peers.insert(pid.clone(), tx.clone());
                    rooms.entry(rid.clone()).or_default().push(pid.clone());

                    info!("Peer {} joined room {} (peers in room: {})", pid.0, rid.0, rooms.get(&rid).map(|v| v.len()).unwrap_or(0));

                    // Notify other peer(s) in the room
                    if let Some(room_peers) = rooms.get(&rid) {
                        for other in room_peers {
                            if other != &pid {
                                if let Some(other_tx) = peers.get(other) {
                                    let _ = other_tx.send(Message::Text(
                                        serde_json::to_string(&ServerMessage::PeerJoined {
                                            peer_id: pid.clone(),
                                        }).unwrap()
                                    ));
                                    info!("Notified peer {} that {} joined", other.0, pid.0);
                                }
                                let _ = tx.send(Message::Text(
                                    serde_json::to_string(&ServerMessage::PeerJoined {
                                        peer_id: other.clone(),
                                    }).unwrap()
                                ));
                                info!("Notified peer {} that {} is already in room", pid.0, other.0);
                            }
                        }
                    }
                }
                Ok(ClientMessage::Signal { target, payload }) => {
                    if let Some(pid) = &peer_id {
                        let peers = state.peers.read().await;
                        if let Some(target_tx) = peers.get(&target) {
                            let msg = ServerMessage::Signal {
                                from: pid.clone(),
                                payload,
                            };
                            let _ = target_tx.send(Message::Text(
                                serde_json::to_string(&msg).unwrap()
                            ));
                        }
                    }
                }
                Err(e) => {
                    warn!("Failed to parse message: {}", e);
                }
            }
        }
    }

    // Cleanup on disconnect
    if let (Some(pid), Some(rid)) = (peer_id, room_id) {
        let mut peers = state.peers.write().await;
        let mut rooms = state.rooms.write().await;

        peers.remove(&pid);
        if let Some(room_peers) = rooms.get_mut(&rid) {
            room_peers.retain(|p| p != &pid);
            if room_peers.is_empty() {
                rooms.remove(&rid);
            } else {
                // Notify remaining peers
                for other in room_peers.iter() {
                    if let Some(other_tx) = peers.get(other) {
                        let _ = other_tx.send(Message::Text(
                            serde_json::to_string(&ServerMessage::PeerLeft {
                                peer_id: pid.clone(),
                            }).unwrap()
                        ));
                    }
                }
            }
        }
        info!("Peer {} left room {}", pid.0, rid.0);
    }

    send_task.abort();
}
