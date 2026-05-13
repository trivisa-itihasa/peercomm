import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { SignalPayload, LanPeerEvent } from "./types";

export async function connectSignaling(roomId: string, serverUrl: string): Promise<string> {
  return await invoke("connect_signaling", { roomId, serverUrl });
}

export async function disconnect(): Promise<void> {
  return await invoke("disconnect");
}

export async function sendSignal(target: string, payload: SignalPayload): Promise<void> {
  return await invoke("send_signal", { target, payload });
}

export async function getPeerId(): Promise<string> {
  return await invoke("get_peer_id");
}

export async function startLanDiscovery(): Promise<void> {
  return await invoke("start_lan_discovery");
}

export async function stopLanDiscovery(): Promise<void> {
  return await invoke("stop_lan_discovery");
}

export async function startCall(): Promise<{ local: string; remote: string }> {
  return await invoke("start_call");
}

export async function stopCall(): Promise<void> {
  return await invoke("stop_call");
}

export async function getStreamUrls(): Promise<{ local: string; remote: string } | null> {
  return await invoke("get_stream_urls");
}

export async function onPeerJoined(callback: (peerId: string) => void): Promise<UnlistenFn> {
  return listen("peer_joined", (event) => callback(event.payload as string));
}

export async function onPeerLeft(callback: (peerId: string) => void): Promise<UnlistenFn> {
  return listen("peer_left", (event) => callback(event.payload as string));
}

export async function onSignalReceived(
  callback: (from: string, payload: SignalPayload) => void
): Promise<UnlistenFn> {
  return listen("signal_received", (event) => {
    const [from, payload] = event.payload as [string, SignalPayload];
    callback(from, payload);
  });
}

export async function onLanPeerDiscovered(
  callback: (event: LanPeerEvent) => void
): Promise<UnlistenFn> {
  return listen("lan_peer_discovered", (event) => callback(event.payload as LanPeerEvent));
}

export async function onConnectionStateChange(
  callback: (state: string) => void
): Promise<UnlistenFn> {
  return listen("connection_state_changed", (event) => callback(event.payload as string));
}

export async function onRemoteStreamReady(
  callback: () => void
): Promise<UnlistenFn> {
  return listen("remote_stream_ready", () => callback());
}
