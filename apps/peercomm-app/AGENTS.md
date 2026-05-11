# PeerComm Desktop App

Tauri v2 desktop application: Svelte 5 frontend + Rust backend.

## STRUCTURE

```
peercomm-app/
├── src/
│   ├── main.ts           # Entry: mount App to #app
│   ├── App.svelte        # Single-file app: home / waiting / call views
│   └── lib/
│       ├── webrtc.ts     # PeerConnectionManager (RTCPeerConnection wrapper)
│       ├── signaling.ts  # Tauri invoke() wrappers + event listeners
│       └── types.ts      # SignalPayload, LanPeerEvent, StatsInfo
├── src-tauri/
│   ├── src/
│   │   ├── lib.rs        # Tauri commands, WebSocket client, LAN multicast
│   │   └── main.rs       # Entry point (DO NOT REMOVE windows_subsystem)
│   ├── Cargo.toml        # Tauri crate config
│   ├── tauri.conf.json   # Window config, CSP disabled, build hooks
│   └── build.rs          # Standard tauri_build::build()
├── package.json          # Vite + Tauri CLI scripts
├── vite.config.ts        # Svelte plugin, port 5173
├── svelte.config.js      # Runes enabled
└── tsconfig.json         # Extends @tsconfig/svelte, strict mode
```

## WHERE TO LOOK

| Task | Location | Notes |
|------|----------|-------|
| Change UI flow | `src/App.svelte` | 3-view state machine: home → waiting → call |
| Add Tauri command | `src-tauri/src/lib.rs` | `#[tauri::command]` async fn, emit events via `app.emit()` |
| Call Rust from TS | `src/lib/signaling.ts` | One-liner `invoke("cmd_name", args)` wrappers |
| WebRTC changes | `src/lib/webrtc.ts` | `startCamera`, `startScreenShare`, `createOffer`, stats polling |
| Frontend types | `src/lib/types.ts` | Mirror of Rust enums (offer/answer/ice_candidate) |
| Build config | `src-tauri/tauri.conf.json` | `frontendDist: ../dist`, `csp: null` |

## CONVENTIONS

- **Svelte 5 runes**: `$state` for reactive variables; no stores
- **Tauri v2 IPC**: Commands return `Result<T, String>`; events use `app.emit("event_name", payload)`
- **No tests**: Manual testing only
- **No linting**: No ESLint, Prettier, or formatting config

## ANTI-PATTERNS

- `as any` cast at `webrtc.ts:69` for `getDisplayMedia` constraints
- `unwrap()` in Tauri lib.rs (startup paths only)
- `windows_subsystem` comment in `main.rs` says "DO NOT REMOVE!!"
