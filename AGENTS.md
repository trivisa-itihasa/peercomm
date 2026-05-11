# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-11
**Commit:** cd78800
**Branch:** main

## OVERVIEW

PeerComm is a peer-to-peer video/voice call desktop app built with Tauri v2 (Rust backend + Svelte 5 frontend). Includes a standalone Axum WebSocket signaling server for SDP/ICE relay.

## STRUCTURE

```
peercomm/
├── apps/peercomm-app/      # Tauri desktop app (Svelte + Rust)
│   ├── src/                # Frontend: Svelte 5 + TypeScript
│   ├── src-tauri/          # Backend: Tauri commands, WebSocket client, LAN multicast
│   └── package.json        # Vite scripts, tauri CLI
├── crates/
│   ├── peercomm-server/    # Axum WebSocket signaling server (port 3000)
│   └── peercomm-types/     # Shared serde types: RoomId, PeerId, ClientMessage, ServerMessage, SignalPayload
├── SPEC.md                 # Software specification (architecture, network model, API)
└── test_ws.js              # Manual WebSocket test client (Node.js)
```

## WHERE TO LOOK

| Task | Location | Notes |
|------|----------|-------|
| Add IPC command | `apps/peercomm-app/src-tauri/src/lib.rs` | Tauri `#[tauri::command]` + emit events |
| Call Rust from TS | `apps/peercomm-app/src/lib/signaling.ts` | Thin wrappers around `invoke()` |
| Change WebRTC logic | `apps/peercomm-app/src/lib/webrtc.ts` | `PeerConnectionManager` class |
| Modify signaling protocol | `crates/peercomm-types/src/lib.rs` | All message enums tagged with `type` |
| Server room logic | `crates/peercomm-server/src/main.rs` | Axum routes, peer/room HashMaps |
| UI/views | `apps/peercomm-app/src/App.svelte` | Single-file Svelte app with 3 views |

## CODE MAP

| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `AppState` | struct | `apps/peercomm-app/src-tauri/src/lib.rs` | Holds ws_tx, peer_id, room_id, lan_handle |
| `connect_signaling` | fn | `apps/peercomm-app/src-tauri/src/lib.rs` | Tauri command: connects to WS server |
| `PeerConnectionManager` | class | `apps/peercomm-app/src/lib/webrtc.ts` | Wraps RTCPeerConnection + stats |
| `AppState` | struct | `crates/peercomm-server/src/main.rs` | Server: peers + rooms RwLock HashMaps |
| `ClientMessage` | enum | `crates/peercomm-types/src/lib.rs` | Join, Signal tagged enum |
| `ServerMessage` | enum | `crates/peercomm-types/src/lib.rs` | PeerJoined, PeerLeft, Signal, Error |
| `SignalPayload` | enum | `crates/peercomm-types/src/lib.rs` | Offer, Answer, IceCandidate |

## CONVENTIONS

- **Rust workspace** with shared deps in root `Cargo.toml`; crates use `{ workspace = true }`
- **No tests** in any crate; manual testing only via `test_ws.js`
- **No linting configs**: no ESLint, Prettier, rustfmt.toml, or clippy config
- **Svelte 5 runes** (`$state`) used in `App.svelte`
- **Tauri v2** IPC: commands return `Result<T, String>`; events emitted with `app.emit()`
- **serde tag + rename_all = snake_case** on all message enums
- **UUID v4** for PeerId; 8-char alphanumeric for RoomId

## ANTI-PATTERNS (THIS PROJECT)

- `unwrap()` used extensively in server `main.rs` and Tauri lib (startup paths only, not runtime)
- `as any` cast in `webrtc.ts:69` for `getDisplayMedia` video constraints
- `rand::Rng` imported at bottom of `lib.rs` (non-standard placement)
- Manual WebSocket test script (`test_ws.js`) instead of automated tests

## UNIQUE STYLES

- **LAN multicast fallback**: IPv6 link-local multicast (`ff02::7b:34567`) for LAN peer discovery when server unavailable
- **MVP room cap**: Hardcoded max 2 peers per room in server
- **No TURN**: STUN only (Google public); TURN is explicit non-goal per SPEC.md
- **Screen share replaces camera track**: `replaceTrack()` on existing sender instead of renegotiation

## COMMANDS

```bash
# Dev (frontend only, Vite HMR)
cd apps/peercomm-app && npm run dev

# Dev (Tauri desktop with Rust rebuild)
cd apps/peercomm-app && npm run tauri dev

# Build desktop app
cd apps/peercomm-app && npm run tauri build

# Run signaling server
cargo run -p peercomm-server

# Type-check Svelte
cd apps/peercomm-app && npx svelte-check
```

## NOTES

- **No CI/CD**: No GitHub Actions, Makefile, or Docker files
- **Windows subsystem**: `main.rs` has `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` — comment says "DO NOT REMOVE!!"
- **CSP disabled**: `tauri.conf.json` sets `"csp": null`
- **Frontend dist**: Tauri expects `../dist` relative to `src-tauri/`
- **Server CORS**: `CorsLayer::permissive()` on signaling server (dev-only, not production-safe)
