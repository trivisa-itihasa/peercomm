# PeerComm - Software Specification

## 1. Overview

**PeerComm** is a peer-to-peer (P2P) voice and video communication application supporting IPv6 direct connectivity. The application runs as a desktop application using Tauri (Rust backend + web frontend) and allows users to establish 1-to-1 audio/video calls and screen sharing without requiring heavy infrastructure.

## 2. Goals

- Enable direct P2P audio/video calls using IPv6 (and IPv4 as fallback).
- Support screen sharing as part of the MVP.
- Provide real-time communication statistics (ping, bitrate).
- Allow manual override of resolution and frame rate via advanced settings.
- Support LAN-debug auto-discovery via IPv6 link-local multicast as a fallback path.
- Provide seamless auto-reconnection when a peer drops or the network changes.

## 3. Non-Goals (MVP)

- Group calls (mesh or SFU). The architecture must be extensible for future group support, but the MVP is strictly 1-to-1.
- Text chat via DataChannel.
- User accounts, persistent identity, display names, or friend lists.
- Mobile application support.
- End-to-end encryption beyond WebRTC's built-in DTLS/SRTP.

## 4. Architecture

### 4.1 Client (Tauri)

- **Backend**: Rust (`tokio`, `axum` ecosystem familiarity for shared types).
- **Frontend**: Svelte (compiled, minimal bundle size).
- **Media Stack**: Browser's native WebRTC APIs (`RTCPeerConnection`, `getUserMedia`, `getDisplayMedia`). No custom WebRTC library is built or bundled.
- **IPC**: Tauri commands and events between Rust backend and Svelte frontend.

### 4.2 Signaling Server

- **Language**: Rust.
- **Protocol**: WebSocket over TLS (WSS).
- **Runtime**: `tokio` + `axum` + `tokio-tungstenite` (or `axum::extract::ws`).
- **Function**: Lightweight room-based message relay. It does NOT handle media traffic.
- **Deployment**: Single binary deployable to a low-cost VPS.

### 4.3 NAT Traversal

- **STUN**: Public STUN servers (e.g., Google STUN) or a self-hosted lightweight STUN server. Used by the browser's ICE agent to discover reflexive candidates.
- **TURN**: **Not included in MVP**. The design should not preclude future TURN addition, but no relay server is implemented now.

## 5. Network & Connectivity Model

### 5.1 Global Connectivity (Primary)

1. User A creates a room (or joins by room ID).
2. Both peers connect to the signaling server via WebSocket.
3. The server relays SDP offer/answer and ICE candidates between the two peers.
4. The browser's ICE agent collects host (IPv6/IPv4), server-reflexive (via STUN), and attempts P2P connection.
5. Media flows directly peer-to-peer over UDP (DTLS/SRTP).

### 5.2 LAN Auto-Discovery (Debug Fallback)

1. The Rust backend listens on a UDP socket bound to a link-local multicast group (`ff02::/16` or a specific application multicast address).
2. It periodically broadcasts a small beacon containing the **room ID** the user is currently in.
3. If another peer on the same LAN is in the same room, the backend discovers its link-local IPv6 address.
4. The backend passes the discovered address to the frontend via Tauri command.
5. The frontend injects it as a `host` ICE candidate using `peerConnection.addIceCandidate({type: 'host', address: 'fe80::...'})`.
6. **SDP offer/answer exchange still goes through the signaling server** (Pattern 3). The ICE agent then prioritizes the LAN path if reachable.

> **UX**: This is completely transparent. The user does not switch modes. The app always tries LAN discovery in the background and falls back to global signaling automatically.

## 6. Signaling Protocol (WebSocket)

### 6.1 Connection

- Clients connect to `wss://<server>/ws` (or `ws://` for local dev).
- On connect, the client sends a `join` message with `room_id`.

### 6.2 Message Types (JSON)

All messages are JSON objects with a `type` field.

```json
// Client -> Server
{ "type": "join", "room_id": "string", "peer_id": "string" }
{ "type": "signal", "room_id": "string", "target_peer_id": "string", "payload": { ... } }

// Server -> Client
{ "type": "peer_joined", "peer_id": "string" }
{ "type": "peer_left", "peer_id": "string" }
{ "type": "signal", "from_peer_id": "string", "payload": { ... } }
```

### 6.3 Signal Payload

The `payload` inside a `signal` message wraps WebRTC signaling data:

```json
// SDP Offer
{ "type": "offer", "sdp": "..." }

// SDP Answer
{ "type": "answer", "sdp": "..." }

// ICE Candidate
{ "type": "ice_candidate", "candidate": "...", "sdpMid": "...", "sdpMLineIndex": ... }
```

### 6.4 Room Lifecycle

- A room is implicitly created when the first peer joins a `room_id`.
- The server tracks peers per room (up to 2 for MVP).
- When the second peer joins, the server notifies both peers (`peer_joined`). Either peer may initiate the WebRTC handshake.
- If a third peer attempts to join, the server rejects (MVP limitation).
- The room is destroyed when the last peer leaves.

## 7. Room ID Format

- **Format**: Random 8-character alphanumeric string (e.g., `a3k9m7p2`).
- **Generation**: Generated client-side on the home screen when the user clicks "Create Room".
- **Input**: Users may also type a room ID manually to join an existing room. Case-insensitive.

## 8. User Identity

- **Anonymous**: No display names, accounts, or persistent identity in MVP.
- **Peer Identification**: Peers are identified internally by a `PeerId` (e.g., a UUID generated on app startup). In the UI, the remote peer is shown simply as "Peer" or "Remote".

## 9. WebRTC Media Behavior

### 9.1 Tracks

- **Audio**: Always enabled on call start. Can be muted.
- **Video (Camera)**: Enabled on call start. Can be disabled.
- **Screen Share**: Exclusive with camera video. When screen share starts, camera track is replaced on the sender side. The receiver sees the active video track switch seamlessly.

### 9.2 Sender/Receiver Logic

- The local video display shows the currently active sender track (camera or screen share).
- The remote video display shows the single incoming video track from the peer.
- If the remote peer is screen sharing, the UI indicates this (e.g., label or icon).

### 9.3 Constraints & Settings

**Default (Automatic)**:
- The app does not enforce manual constraints initially. `getUserMedia()` is called with ideal defaults (e.g., `{ video: { width: 1280, height: 720, frameRate: 30 } }`).
- WebRTC's built-in adaptive bitrate control (GCC) manages quality dynamically.

**Manual Override (Advanced Settings)**:
- Accessible via a settings panel.
- Applies to the **outgoing** camera video track via `track.applyConstraints()`.
- Options:
  - **Resolution**: `640x480`, `1280x720`, `1920x1080`
  - **Frame Rate**: `15`, `30`, `60`
- Does **not** apply to screen sharing (screen sharing uses the native capture resolution).
- Codec selection is **not** exposed in MVP. The browser's default (typically VP8) is used.

## 10. Statistics Display (UI)

A statistics panel (collapsible or overlay) shows real-time data fetched via `RTCPeerConnection.getStats()`:

| Metric | Source |
|--------|--------|
| **Round-trip time (RTT / Ping)** | `remote-inbound-rtp` -> `roundTripTime` (seconds, displayed as ms) |
| **Inbound Bitrate** | `inbound-rtp` -> `bytesReceived` (calculated as Mbps over time) |
| **Outbound Bitrate** | `outbound-rtp` -> `bytesSent` (calculated as Mbps over time) |
| **Resolution & FPS (Remote)** | `inbound-rtp` -> `frameWidth`, `frameHeight`, `framesPerSecond` |
| **Codec** | `inbound-rtp` -> `codecId` (resolved to mimeType, e.g., `video/VP8`) |
| **Packets Lost** | `remote-inbound-rtp` -> `packetsLost` |

Stats are polled every 1-2 seconds and smoothed for display.

## 11. User Flow (UX)

1. **Home Screen**: User clicks "Create Room" to generate a random 8-character room ID, or types an existing ID and clicks "Join Room".
2. **Waiting Room**: User is placed in the room. If alone, a "Waiting for peer..." message is shown. The room ID is prominently displayed for manual sharing.
3. **Peer Joins**: When the second peer joins, the WebRTC handshake begins automatically.
4. **In Call**:
   - Local video (camera or screen share) is shown (picture-in-picture or corner).
   - Remote video/audio plays.
   - Controls: Mute Audio, Disable/Enable Video, Start/Stop Screen Share, End Call, Toggle Stats Panel, Open Settings.
5. **Call End**: Both peers return to the home screen. The room is closed on the server.

## 12. Auto-Reconnection

- If the WebRTC connection state transitions to `failed` or `disconnected`, or the signaling WebSocket drops unexpectedly, the client initiates an automatic reconnection sequence.
- **Reconnection flow**:
  1. Retain the current `room_id`.
  2. Re-establish the signaling WebSocket.
  3. Re-join the room with the same `peer_id`.
  4. Re-negotiate the WebRTC connection (new offer/answer).
  5. If the remote peer is still present, the call resumes seamlessly.
- **Retry policy**: Exponential backoff with a maximum retry limit (e.g., 5 attempts over 30 seconds). If the limit is reached, the user is shown a "Connection lost" message and returned to the home screen.
- **UI feedback**: A subtle indicator (e.g., "Reconnecting...") is shown during reconnection attempts.

## 13. Data Model (Shared Rust Types)

A shared crate (or module) used by both the Tauri backend and the signaling server:

```rust
// Simplified schema
pub struct RoomId(pub String);
pub struct PeerId(pub String);

pub enum ClientMessage {
    Join { room_id: RoomId },
    Signal { target: PeerId, payload: SignalPayload },
}

pub enum ServerMessage {
    PeerJoined { peer_id: PeerId },
    PeerLeft { peer_id: PeerId },
    Signal { from: PeerId, payload: SignalPayload },
}

pub enum SignalPayload {
    Offer { sdp: String },
    Answer { sdp: String },
    IceCandidate { candidate: String, sdp_mid: Option<String>, sdp_m_line_index: Option<u32> },
}
```

## 14. Security Considerations (MVP)

- **Signaling**: WebSocket over TLS (WSS) in production.
- **Media**: Encrypted by WebRTC (DTLS key exchange + SRTP).
- **Room Access**: Room IDs are randomly generated (8 alphanumeric characters). No password or authentication in MVP.
- **LAN Discovery**: Multicast beacons contain only the room ID. No sensitive data is transmitted link-local.

## 15. Tech Stack Summary

| Component | Technology |
|-----------|------------|
| Client Framework | Tauri v2 |
| Frontend | Svelte + TypeScript |
| Backend (Client) | Rust (`tokio`) |
| Signaling Server | Rust (`axum`, `tokio-tungstenite`) |
| Shared Types | Rust crate (workspace member) |
| Signaling Protocol | WebSocket + JSON |
| Media | Browser WebRTC APIs |
| LAN Discovery | UDP IPv6 Multicast (`std::net` or `tokio::net::UdpSocket`) |
| Packaging | Tauri CLI (single binary per platform) |

## 16. Future Extensibility (Phase 2+)

- **Group calls**: Mesh topology (up to 4 peers) or SFU integration.
- **TURN server**: For symmetric NAT / corporate firewall traversal.
- **Text chat**: WebRTC DataChannel.
- **Codec selection**: Expose VP9 / H.264 / AV1 preferences.
- **Noise suppression / echo cancellation**: Control via `getUserMedia` constraints.
- **Persistent settings**: User preferences stored locally.
- **Display names / persistent identity**: Optional user profiles.
