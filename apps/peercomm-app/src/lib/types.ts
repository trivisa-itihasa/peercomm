export interface SignalPayload {
  type: "offer" | "answer" | "ice_candidate";
  sdp?: string;
  candidate?: string;
  sdpMid?: string | null;
  sdpMLineIndex?: number | null;
}

export interface LanPeerEvent {
  room_id: string;
  peer_id: string;
  address: string;
}

export interface StatsInfo {
  ping: number;
  inboundBitrate: number;
  outboundBitrate: number;
  width: number;
  height: number;
  fps: number;
  codec: string;
  packetsLost: number;
}
