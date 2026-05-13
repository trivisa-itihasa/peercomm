<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import * as signaling from "./lib/signaling";

  let currentView = $state<"home" | "waiting" | "call">("home");
  let roomId = $state("");
  let serverUrl = $state("ws://localhost:3000/ws");
  let localPeerId = $state("");
  let remotePeerId = $state<string | null>(null);
  let connectionState = $state("");

  let localStreamUrl = $state<string | null>(null);
  let remoteStreamUrl = $state<string | null>(null);

  const TEST_ROOM_ID = import.meta.env.VITE_PEERCOMM_TEST_ROOM;

  let unlistenFns: (() => void)[] = [];

  async function setupListeners() {
    const fn1 = await signaling.onPeerJoined((peer) => {
      console.log("[PeerComm] Peer joined:", peer, "local:", localPeerId);
      remotePeerId = peer;
    });
    const fn2 = await signaling.onPeerLeft(() => {
      console.log("[PeerComm] Peer left");
      remotePeerId = null;
      leaveCall();
    });
    const fn3 = await signaling.onConnectionStateChange((state) => {
      connectionState = state;
      if (state === "connected") {
        currentView = "call";
      }
    });
    const fn4 = await signaling.onRemoteStreamReady(() => {
      console.log("[PeerComm] Remote stream ready");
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
    console.log("[PeerComm] Joining room:", roomId);
    currentView = "waiting";
    localPeerId = await signaling.getPeerId();
    console.log("[PeerComm] Local peer ID:", localPeerId);

    await setupListeners();

    try {
      const connectedPeerId = await signaling.connectSignaling(roomId, serverUrl);
      console.log("[PeerComm] Connected to signaling server, peer ID:", connectedPeerId);
    } catch (e) {
      console.error("[PeerComm] Failed to connect to signaling server:", e);
      alert("Failed to connect: " + e);
      leaveCall();
      return;
    }

    try {
      const urls = await signaling.startCall();
      localStreamUrl = urls.local;
      remoteStreamUrl = urls.remote;
      console.log("[PeerComm] Call started, stream URLs:", urls);
    } catch (e) {
      console.error("[PeerComm] Failed to start call:", e);
      alert("Failed to start call: " + e);
      leaveCall();
      return;
    }

    try {
      await signaling.startLanDiscovery();
      console.log("[PeerComm] LAN discovery started");
    } catch (e) {
      console.warn("[PeerComm] LAN discovery failed (non-critical):", e);
    }
  }

  function leaveCall() {
    signaling.stopCall();
    signaling.disconnect();
    signaling.stopLanDiscovery();
    unlistenFns.forEach((f) => f());
    unlistenFns = [];
    currentView = "home";
    connectionState = "";
    localStreamUrl = null;
    remoteStreamUrl = null;
  }

  onMount(() => {
    console.log("[PeerComm] onMount, TEST_ROOM_ID:", TEST_ROOM_ID);
    if (TEST_ROOM_ID) {
      console.log("[PeerComm] Auto-joining test room:", TEST_ROOM_ID);
      roomId = TEST_ROOM_ID;
      joinRoom();
    }
  });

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
        {#if remoteStreamUrl}
          <img
            src={remoteStreamUrl}
            class="remote"
            alt="Remote video"
          />
        {:else}
          <div class="remote placeholder">Waiting for remote video...</div>
        {/if}
        {#if localStreamUrl}
          <img
            src={localStreamUrl}
            class="local"
            alt="Local video"
          />
        {:else}
          <div class="local placeholder">No local video</div>
        {/if}
      </div>

      <div class="controls">
        <button class="danger" onclick={leaveCall}>End Call</button>
      </div>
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
    display: block;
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
    display: block;
  }
  .placeholder {
    display: flex;
    align-items: center;
    justify-content: center;
    color: #888;
    font-size: 0.9rem;
  }
  .controls {
    display: flex;
    gap: 0.5rem;
    justify-content: center;
    padding: 0.75rem;
    background: #1a1a22;
  }
</style>
