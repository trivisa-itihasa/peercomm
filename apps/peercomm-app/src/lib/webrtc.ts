import type { StatsInfo } from "./types";

const ICE_SERVERS: RTCIceServer[] = [
  { urls: "stun:stun.l.google.com:19302" },
];

interface PeerConnectionOptions {
  onRemoteStream: (stream: MediaStream) => void;
  onConnectionStateChange: (state: RTCPeerConnectionState) => void;
  onIceCandidate: (candidate: RTCIceCandidate) => void;
  onStatsUpdate?: (stats: StatsInfo) => void;
}

export class PeerConnectionManager {
  private pc: RTCPeerConnection | null = null;
  private localStream: MediaStream | null = null;
  private cameraStream: MediaStream | null = null;
  private screenStream: MediaStream | null = null;
  private options: PeerConnectionOptions;
  private statsInterval: ReturnType<typeof setInterval> | null = null;
  private lastInboundBytes = 0;
  private lastOutboundBytes = 0;
  private lastStatsTime = 0;

  constructor(options: PeerConnectionOptions) {
    this.options = options;
  }

  private createPeerConnection() {
    const pc = new RTCPeerConnection({ iceServers: ICE_SERVERS });
    pc.ontrack = (event) => {
      if (event.streams && event.streams[0]) {
        this.options.onRemoteStream(event.streams[0]);
      }
    };
    pc.onicecandidate = (event) => {
      if (event.candidate) {
        this.options.onIceCandidate(event.candidate);
      }
    };
    pc.onconnectionstatechange = () => {
      this.options.onConnectionStateChange(pc.connectionState);
    };
    this.pc = pc;
    return pc;
  }

  async startCamera(audio = true, video = true): Promise<MediaStream> {
    if (this.pc) this.close();
    this.createPeerConnection();

    const constraints: MediaStreamConstraints = {
      audio,
      video: video ? { width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } } : false,
    };
    const stream = await navigator.mediaDevices.getUserMedia(constraints);
    this.cameraStream = stream;
    this.localStream = stream;

    for (const track of stream.getTracks()) {
      this.pc!.addTrack(track, stream);
    }

    return stream;
  }

  async startScreenShare(): Promise<MediaStream> {
    const stream = await navigator.mediaDevices.getDisplayMedia({
      video: { cursor: "always" } as any,
      audio: false,
    });
    this.screenStream = stream;
    this.localStream = stream;

    const sender = this.pc?.getSenders().find((s) => s.track?.kind === "video");
    const videoTrack = stream.getVideoTracks()[0];
    if (sender && videoTrack) {
      await sender.replaceTrack(videoTrack);
    }

    // Stop camera video track when screen sharing starts
    this.cameraStream?.getVideoTracks().forEach((t) => t.stop());

    // Auto-stop when user ends screen share via browser UI
    videoTrack.onended = () => {
      this.stopScreenShare();
    };

    return stream;
  }

  async stopScreenShare() {
    this.screenStream?.getTracks().forEach((t) => t.stop());
    this.screenStream = null;

    // Restart camera
    if (this.cameraStream) {
      const newCamera = await navigator.mediaDevices.getUserMedia({
        video: { width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } },
        audio: false,
      });
      this.cameraStream = newCamera;
      this.localStream = newCamera;
      const sender = this.pc?.getSenders().find((s) => s.track?.kind === "video");
      const videoTrack = newCamera.getVideoTracks()[0];
      if (sender && videoTrack) {
        await sender.replaceTrack(videoTrack);
      }
    }
  }

  async applyVideoConstraints(width: number, height: number, frameRate: number) {
    const sender = this.pc?.getSenders().find((s) => s.track?.kind === "video");
    if (sender?.track) {
      await sender.track.applyConstraints({ width, height, frameRate });
    }
  }

  async createOffer(): Promise<RTCSessionDescriptionInit> {
    if (!this.pc) throw new Error("PeerConnection not initialized");
    const offer = await this.pc.createOffer();
    await this.pc.setLocalDescription(offer);
    return offer;
  }

  async createAnswer(offer: RTCSessionDescriptionInit): Promise<RTCSessionDescriptionInit> {
    if (!this.pc) throw new Error("PeerConnection not initialized");
    await this.pc.setRemoteDescription(offer);
    const answer = await this.pc.createAnswer();
    await this.pc.setLocalDescription(answer);
    return answer;
  }

  async setRemoteDescription(desc: RTCSessionDescriptionInit) {
    if (!this.pc) throw new Error("PeerConnection not initialized");
    await this.pc.setRemoteDescription(desc);
  }

  async addIceCandidate(candidate: RTCIceCandidateInit) {
    if (!this.pc) return;
    await this.pc.addIceCandidate(candidate);
  }

  addLocalIceCandidate(candidate: RTCIceCandidateInit) {
    // Used for manually injecting LAN-discovered candidates
    if (!this.pc) return;
    this.pc.addIceCandidate(candidate).catch(() => {});
  }

  startStatsCollection() {
    if (!this.pc || this.statsInterval) return;
    this.lastStatsTime = performance.now();
    this.statsInterval = setInterval(async () => {
      if (!this.pc) return;
      const stats = await this.pc.getStats();
      const now = performance.now();
      const dt = (now - this.lastStatsTime) / 1000;
      this.lastStatsTime = now;

      let ping = 0;
      let inboundBitrate = 0;
      let outboundBitrate = 0;
      let width = 0;
      let height = 0;
      let fps = 0;
      let codec = "";
      let packetsLost = 0;

      let inboundBytes = 0;
      let outboundBytes = 0;

      stats.forEach((report) => {
        if (report.type === "inbound-rtp" && report.kind === "video") {
          inboundBytes = report.bytesReceived || 0;
          width = report.frameWidth || 0;
          height = report.frameHeight || 0;
          fps = report.framesPerSecond || 0;
          packetsLost = report.packetsLost || 0;
          if (report.codecId) {
            const codecReport = stats.get(report.codecId);
            if (codecReport) codec = codecReport.mimeType || "";
          }
        }
        if (report.type === "outbound-rtp" && report.kind === "video") {
          outboundBytes = report.bytesSent || 0;
        }
        if (report.type === "remote-inbound-rtp" && report.kind === "video") {
          ping = Math.round((report.roundTripTime || 0) * 1000);
        }
      });

      if (dt > 0) {
        inboundBitrate = Math.max(0, ((inboundBytes - this.lastInboundBytes) * 8) / dt / 1_000_000);
        outboundBitrate = Math.max(0, ((outboundBytes - this.lastOutboundBytes) * 8) / dt / 1_000_000);
      }
      this.lastInboundBytes = inboundBytes;
      this.lastOutboundBytes = outboundBytes;

      this.options.onStatsUpdate?.({
        ping,
        inboundBitrate: Math.round(inboundBitrate * 100) / 100,
        outboundBitrate: Math.round(outboundBitrate * 100) / 100,
        width,
        height,
        fps,
        codec: codec.replace("video/", ""),
        packetsLost,
      });
    }, 1000);
  }

  stopStatsCollection() {
    if (this.statsInterval) {
      clearInterval(this.statsInterval);
      this.statsInterval = null;
    }
  }

  getLocalStream(): MediaStream | null {
    return this.localStream;
  }

  close() {
    this.stopStatsCollection();
    this.pc?.getSenders().forEach((s) => {
      if (s.track) s.track.stop();
    });
    this.pc?.close();
    this.pc = null;
    this.localStream = null;
    this.cameraStream = null;
    this.screenStream = null;
  }
}
