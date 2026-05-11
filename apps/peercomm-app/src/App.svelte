<script lang="ts">
  import { onDestroy } from "svelte";
  import { PeerConnectionManager } from "./lib/webrtc";
  import * as signaling from "./lib/signaling";
  import type { SignalPayload, StatsInfo, LanPeerEvent } from "./lib/types";

  let currentView = $state<"home" | "waiting" | "call">("home");
  let roomId = $state("");
  let serverUrl = $state("ws://localhost:3000/ws");
  let localPeerId = $state("");
  let remotePeerId = $state<string | null>(null);
  let connectionState = $state("");
  let stats = $state<StatsInfo | null>(null);
  let isMuted = $state(false);
  let isVideoOff = $state(false);
  let isScreenSharing = $state(false);
  let showStats = $state(false);
  let showSettings = $state(false);
  let settings = $state({ width: 1280, height: 720, frameRate: 30 });

  let localVideoEl = $state<HTMLVideoElement | null>(null);
  let remoteVideoEl = $state<HTMLVideoElement | null>(null);

  let pcManager = $state<PeerConnectionManager | null>(null);
  let unlistenFns: (() => void)[] = [];

  async function setupListeners() {
    const fn1 = await signaling.onPeerJoined(async (peer) => {
      remotePeerId = peer;
      if (pcManager) {
        const offer = await pcManager.createOffer();
        await signaling.sendSignal(peer, { type: "offer", sdp: offer.sdp! });
      }
    });
    const fn2 = await signaling.onPeerLeft(() => {
      remotePeerId = null;
      leaveCall();
    });
    const fn3 = await signaling.onSignalReceived(async (from, payload) => {
      if (!pcManager) return;
      if (payload.type === "offer" && payload.sdp) {
        remotePeerId = from;
        const answer = await pcManager.createAnswer({ type: "offer", sdp: payload.sdp });
        await signaling.sendSignal(from, { type: "answer", sdp: answer.sdp! });
      } else if (payload.type === "answer" && payload.sdp) {
        await pcManager.setRemoteDescription({ type: "answer", sdp: payload.sdp });
      } else if (payload.type === "ice_candidate" && payload.candidate) {
        await pcManager.addIceCandidate({
          candidate: payload.candidate,
          sdpMid: payload.sdpMid,
          sdpMLineIndex: payload.sdpMLineIndex ?? undefined,
        });
      }
    });
    const fn4 = await signaling.onLanPeerDiscovered((ev: LanPeerEvent) => {
      console.log("LAN peer discovered:", ev);
      // Optional: inject host candidate for direct LAN connection
      pcManager?.addLocalIceCandidate({
        candidate: `candidate:1 1 UDP 2130706431 ${ev.address} 5000 typ host`,
        sdpMid: "0",
        sdpMLineIndex: 0,
      });
    });
    unlistenFns = [fn1, fn2, fn3, fn4];
  }

  async function createRoom() {
    const chars = "abcdefghijklmnopqrstuvwxyz0123456789";
    let id = "";
    for (let i = 0; i < 8; i++) id += chars[Math.floor(Math.random() * chars.length)];
    roomId = id;
    await joinRoom();
  }

  async function joinRoom() {
    if (!roomId) return;
    currentView = "waiting";
    localPeerId = await signaling.getPeerId();

    pcManager = new PeerConnectionManager({
      onRemoteStream: (stream) => {
        if (remoteVideoEl) remoteVideoEl.srcObject = stream;
      },
      onConnectionStateChange: (state) => {
        connectionState = state;
        if (state === "connected") {
          currentView = "call";
          pcManager?.startStatsCollection();
        } else if (state === "failed" || state === "disconnected") {
          // Auto reconnect is handled by backend command reconnect, but here we just update UI
        }
      },
      onIceCandidate: (candidate) => {
        if (remotePeerId) {
          signaling.sendSignal(remotePeerId, {
            type: "ice_candidate",
            candidate: candidate.candidate,
            sdpMid: candidate.sdpMid,
            sdpMLineIndex: candidate.sdpMLineIndex ?? null,
          });
        }
      },
      onStatsUpdate: (s) => {
        stats = s;
      },
    });

    const localStream = await pcManager.startCamera(true, true);
    if (localVideoEl) localVideoEl.srcObject = localStream;

    await setupListeners();
    try {
      await signaling.connectSignaling(roomId, serverUrl);
      await signaling.startLanDiscovery();
    } catch (e) {
      alert("Failed to connect: " + e);
      leaveCall();
      return;
    }
  }

  function leaveCall() {
    pcManager?.close();
    pcManager = null;
    remotePeerId = null;
    signaling.disconnect();
    signaling.stopLanDiscovery();
    unlistenFns.forEach((f) => f());
    unlistenFns = [];
    currentView = "home";
    connectionState = "";
    stats = null;
    isMuted = false;
    isVideoOff = false;
    isScreenSharing = false;
  }

  async function toggleMute() {
    const audioTrack = pcManager?.getLocalStream()?.getAudioTracks()[0];
    if (audioTrack) {
      audioTrack.enabled = !audioTrack.enabled;
      isMuted = !audioTrack.enabled;
    }
  }

  async function toggleVideo() {
    const videoTrack = pcManager?.getLocalStream()?.getVideoTracks()[0];
    if (videoTrack) {
      videoTrack.enabled = !videoTrack.enabled;
      isVideoOff = !videoTrack.enabled;
    }
  }

  async function toggleScreenShare() {
    if (isScreenSharing) {
      await pcManager?.stopScreenShare();
      isScreenSharing = false;
      if (localVideoEl) localVideoEl.srcObject = pcManager?.getLocalStream() ?? null;
    } else {
      await pcManager?.startScreenShare();
      isScreenSharing = true;
      if (localVideoEl) localVideoEl.srcObject = pcManager?.getLocalStream() ?? null;
    }
  }

  async function applySettings() {
    await pcManager?.applyVideoConstraints(settings.width, settings.height, settings.frameRate);
    showSettings = false;
  }

  onDestroy(() => {
    leaveCall();
  });
</script>

<main class="app">
  {#if currentView === "home"}
    <div class="home">
      <h1>PeerComm</h1>
      <div class="card">
        <input
          type="text"
          placeholder="Room ID"
          bind:value={roomId}
          maxlength="20"
        />
        <input
          type="text"
          placeholder="Server URL"
          bind:value={serverUrl}
        />
        <button onclick={joinRoom} disabled={!roomId}>Join Room</button>
        <button onclick={createRoom}>Create Room</button>
      </div>
    </div>
  {:else if currentView === "waiting"}
    <div class="waiting">
      <h2>Waiting for peer...</h2>
      <p>Room ID: <strong>{roomId}</strong></p>
      <p>Your Peer ID: <code>{localPeerId}</code></p>
      <button onclick={leaveCall}>Cancel</button>
    </div>
  {:else if currentView === "call"}
    <div class="call">
      <div class="videos">
        <video
          bind:this={remoteVideoEl}
          class="remote"
          autoplay
          playsinline
        ></video>
        <video
          bind:this={localVideoEl}
          class="local"
          autoplay
          playsinline
          muted
        ></video>
      </div>

      {#if showStats && stats}
        <div class="stats">
          <div>Ping: {stats.ping} ms</div>
          <div>In: {stats.inboundBitrate} Mbps</div>
          <div>Out: {stats.outboundBitrate} Mbps</div>
          <div>Res: {stats.width}x{stats.height} @{stats.fps}fps</div>
          <div>Codec: {stats.codec}</div>
          <div>Lost: {stats.packetsLost}</div>
        </div>
      {/if}

      <div class="controls">
        <button onclick={toggleMute}>{isMuted ? "Unmute" : "Mute"}</button>
        <button onclick={toggleVideo}>{isVideoOff ? "Video On" : "Video Off"}</button>
        <button onclick={toggleScreenShare}>
          {isScreenSharing ? "Stop Share" : "Share Screen"}
        </button>
        <button onclick={() => (showStats = !showStats)}>Stats</button>
        <button onclick={() => (showSettings = true)}>Settings</button>
        <button class="danger" onclick={leaveCall}>End</button>
      </div>

      {#if showSettings}
        <div class="modal">
          <div class="modal-content">
            <h3>Video Settings</h3>
            <label>
              Resolution
              <select bind:value={settings.width}>
                <option value={640}>640x480</option>
                <option value={1280}>1280x720</option>
                <option value={1920}>1920x1080</option>
              </select>
            </label>
            <label>
              Frame Rate
              <select bind:value={settings.frameRate}>
                <option value={15}>15 fps</option>
                <option value={30}>30 fps</option>
                <option value={60}>60 fps</option>
              </select>
            </label>
            <div class="modal-actions">
              <button onclick={applySettings}>Apply</button>
              <button onclick={() => (showSettings = false)}>Cancel</button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</main>

<style>
  :global(body) {
    margin: 0;
    font-family: system-ui, -apple-system, sans-serif;
    background: #0f0f13;
    color: #eee;
  }
  .app {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
  }
  .home, .waiting {
    text-align: center;
    padding: 2rem;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    background: #1a1a22;
    padding: 1.5rem;
    border-radius: 12px;
    min-width: 300px;
  }
  input {
    padding: 0.6rem;
    border-radius: 8px;
    border: 1px solid #333;
    background: #111;
    color: inherit;
  }
  button {
    padding: 0.6rem 1rem;
    border-radius: 8px;
    border: none;
    background: #3b82f6;
    color: white;
    cursor: pointer;
    font-weight: 600;
  }
  button:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  button.danger {
    background: #ef4444;
  }
  .call {
    width: 100vw;
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  .videos {
    flex: 1;
    position: relative;
    background: #000;
  }
  .remote {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .local {
    position: absolute;
    bottom: 1rem;
    right: 1rem;
    width: 240px;
    height: 180px;
    border-radius: 10px;
    border: 2px solid rgba(255,255,255,0.2);
    object-fit: cover;
    background: #111;
  }
  .controls {
    display: flex;
    gap: 0.5rem;
    justify-content: center;
    padding: 0.75rem;
    background: #1a1a22;
  }
  .stats {
    position: absolute;
    top: 1rem;
    left: 1rem;
    background: rgba(0,0,0,0.7);
    padding: 0.75rem;
    border-radius: 8px;
    font-size: 0.85rem;
    font-family: monospace;
    line-height: 1.4;
    pointer-events: none;
  }
  .modal {
    position: fixed;
    inset: 0;
    background: rgba(0,0,0,0.6);
    display: grid;
    place-items: center;
    z-index: 10;
  }
  .modal-content {
    background: #1a1a22;
    padding: 1.5rem;
    border-radius: 12px;
    min-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  .modal-actions {
    display: flex;
    gap: 0.5rem;
    justify-content: flex-end;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: 0.9rem;
  }
  select {
    padding: 0.4rem;
    border-radius: 6px;
    border: 1px solid #333;
    background: #111;
    color: inherit;
  }
</style>
