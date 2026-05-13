use std::io::Cursor;
use image::{ImageEncoder, codecs::jpeg::JpegEncoder, RgbImage, Rgb};

pub struct CameraCapture {
    width: u32,
    height: u32,
    frame_count: u64,
}

impl CameraCapture {
    pub fn new() -> Result<Self, String> {
        Ok(Self { width: 640, height: 480, frame_count: 0 })
    }

    pub fn start(&mut self) -> Result<(), String> {
        Ok(())
    }

    pub fn stop(&mut self) {}

    pub fn capture_frame(&mut self) -> Result<Vec<u8>, String> {
        self.frame_count += 1;
        let mut img = RgbImage::new(self.width, self.height);
        let t = (self.frame_count % 60) as f32 / 60.0;
        let r = (t * 255.0) as u8;
        let g = ((1.0 - t) * 255.0) as u8;
        let b = 128u8;
        for y in 0..self.height {
            for x in 0..self.width {
                let px = ((x as f32 / self.width as f32) * 255.0) as u8;
                let py = ((y as f32 / self.height as f32) * 255.0) as u8;
                img.put_pixel(x, y, Rgb([r.wrapping_add(px), g.wrapping_add(py), b]));
            }
        }
        let mut buffer = Cursor::new(Vec::new());
        let encoder = JpegEncoder::new_with_quality(&mut buffer, 80);
        encoder.write_image(
            img.as_raw(),
            self.width,
            self.height,
            image::ExtendedColorType::Rgb8,
        ).map_err(|e| format!("JPEG encode failed: {}", e))?;
        Ok(buffer.into_inner())
    }
}

pub fn start_camera_loop(
    mut camera: CameraCapture,
    stream: crate::stream_server::MjpegStream,
) -> tokio::task::JoinHandle<()> {
    tokio::task::spawn_blocking(move || {
        if let Err(e) = camera.start() {
            eprintln!("[MediaCapture] Camera start failed: {}", e);
            return;
        }
        loop {
            match camera.capture_frame() {
                Ok(frame) => stream.publish(frame),
                Err(e) => eprintln!("[MediaCapture] Frame capture error: {}", e),
            }
            std::thread::sleep(std::time::Duration::from_millis(33));
        }
    })
}
