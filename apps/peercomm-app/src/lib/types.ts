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
