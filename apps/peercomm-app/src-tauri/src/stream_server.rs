use axum::{
    body::Body,
    extract::State,
    response::{Response, IntoResponse},
    routing::get,
    Router,
};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tokio::net::TcpListener;

/// A single JPEG frame broadcast channel.
/// Subscribers receive Vec<u8> JPEG bytes.
#[derive(Clone)]
pub struct MjpegStream {
    pub tx: broadcast::Sender<Vec<u8>>,
}

impl MjpegStream {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel::<Vec<u8>>(4);
        Self { tx }
    }

    pub fn publish(&self, frame: Vec<u8>) {
        let _ = self.tx.send(frame);
    }
}

/// Shared state for the HTTP streaming server.
pub struct StreamServerState {
    pub local_stream: MjpegStream,
    pub remote_stream: MjpegStream,
}

impl StreamServerState {
    pub fn new() -> Arc<RwLock<Self>> {
        Arc::new(RwLock::new(Self {
            local_stream: MjpegStream::new(),
            remote_stream: MjpegStream::new(),
        }))
    }
}

/// Start the local MJPEG streaming server.
/// Returns the bound port number.
pub async fn start_stream_server(state: Arc<RwLock<StreamServerState>>) -> Result<u16, std::io::Error> {
    let app = Router::new()
        .route("/local", get(local_stream_handler))
        .route("/remote", get(remote_stream_handler))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(port)
}

async fn local_stream_handler(
    State(state): State<Arc<RwLock<StreamServerState>>>,
) -> impl IntoResponse {
    let stream = {
        let guard = state.read().await;
        guard.local_stream.clone()
    };
    mjpeg_response(stream)
}

async fn remote_stream_handler(
    State(state): State<Arc<RwLock<StreamServerState>>>,
) -> impl IntoResponse {
    let stream = {
        let guard = state.read().await;
        guard.remote_stream.clone()
    };
    mjpeg_response(stream)
}

fn mjpeg_response(stream: MjpegStream) -> Response<Body> {
    let mut rx = stream.tx.subscribe();

    let body_stream = async_stream::stream! {
        loop {
            match rx.recv().await {
                Ok(frame) => {
                    let header = format!(
                        "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                        frame.len()
                    );
                    yield Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(header));
                    yield Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(frame));
                    yield Ok::<_, std::convert::Infallible>(axum::body::Bytes::from_static(b"\r\n"));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };

    Response::builder()
        .header("Content-Type", "multipart/x-mixed-replace; boundary=frame")
        .body(Body::from_stream(body_stream))
        .unwrap()
}
