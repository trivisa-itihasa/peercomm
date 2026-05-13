use std::sync::Arc;
use webrtc::{
    api::{
        media_engine::{MediaEngine, MIME_TYPE_VP8},
        APIBuilder,
    },
    ice_transport::ice_server::RTCIceServer,
    peer_connection::{
        configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState,
        sdp::session_description::RTCSessionDescription,
        RTCPeerConnection,
    },
    rtp_transceiver::rtp_codec::RTCRtpCodecCapability,
    track::track_local::track_local_static_sample::TrackLocalStaticSample,
};

pub struct WebRtcPeer {
    pc: Arc<RTCPeerConnection>,
}

impl WebRtcPeer {
    pub async fn new(
        on_ice_candidate: Box<dyn Fn(String, Option<String>, Option<u16>) + Send + Sync>,
        on_connection_state_change: Box<dyn Fn(RTCPeerConnectionState) + Send + Sync>,
        on_remote_track: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        let mut m = MediaEngine::default();
        m.register_default_codecs()?;

        let api = APIBuilder::new()
            .with_media_engine(m)
            .build();

        let config = RTCConfiguration {
            ice_servers: vec![RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".to_owned()],
                ..Default::default()
            }],
            ..Default::default()
        };

        let pc = Arc::new(api.new_peer_connection(config).await?);

        pc.on_ice_candidate(Box::new(move |c| {
            if let Some(candidate) = c {
                if let Ok(init) = candidate.to_json() {
                    on_ice_candidate(
                        init.candidate,
                        init.sdp_mid,
                        init.sdp_mline_index.map(|v| v as u16),
                    );
                }
            }
            Box::pin(async {})
        }));

        pc.on_peer_connection_state_change(Box::new(move |s| {
            on_connection_state_change(s);
            Box::pin(async {})
        }));

        pc.on_track(Box::new(move |_track, _receiver, _transceiver| {
            on_remote_track();
            Box::pin(async {})
        }));

        Ok(Arc::new(Self { pc }))
    }

    pub async fn add_video_track(
        &self,
        track: Arc<TrackLocalStaticSample>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _ = self.pc.add_track(track).await?;
        Ok(())
    }

    pub async fn create_offer(&self) -> Result<RTCSessionDescription, Box<dyn std::error::Error>> {
        let offer = self.pc.create_offer(None).await?;
        self.pc.set_local_description(offer.clone()).await?;
        Ok(offer)
    }

    pub async fn create_answer(
        &self,
        offer: RTCSessionDescription,
    ) -> Result<RTCSessionDescription, Box<dyn std::error::Error>> {
        self.pc.set_remote_description(offer).await?;
        let answer = self.pc.create_answer(None).await?;
        self.pc.set_local_description(answer.clone()).await?;
        Ok(answer)
    }

    pub async fn set_remote_description(
        &self,
        desc: RTCSessionDescription,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.pc.set_remote_description(desc).await?;
        Ok(())
    }

    pub async fn add_ice_candidate(
        &self,
        candidate: String,
        sdp_mid: Option<String>,
        sdp_mline_index: Option<u16>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.pc.add_ice_candidate(webrtc::ice_transport::ice_candidate::RTCIceCandidateInit {
            candidate,
            sdp_mid,
            sdp_mline_index,
            ..Default::default()
        }).await?;
        Ok(())
    }

    pub async fn close(&self) {
        let _ = self.pc.close().await;
    }
}

pub fn create_video_track(
    id: String,
    stream_id: String,
) -> Arc<TrackLocalStaticSample> {
    Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: MIME_TYPE_VP8.to_owned(),
            ..Default::default()
        },
        id,
        stream_id,
    ))
}
