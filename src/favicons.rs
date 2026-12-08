//! Asynchronous website favicon fetcher, decoder, and in-memory RenderImage cache.
//!
//! Fetches favicon bytes off the UI thread using the system `curl` tool (avoiding an
//! extra HTTP/TLS crate in the UI binary), decodes PNG/ICO/JPEG/WebP via `image`,
//! scales to 16×16 BGRA, and delivers `Arc<RenderImage>` values back to GPUI tabs.

use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{Frame, ImageBuffer, Rgba};

/// Decoded favicon size in physical pixels for tab pills.
const FAVICON_SIZE: u32 = 16;

/// Maximum favicon download size (256 KiB) to stay light and safe.
const MAX_FAVICON_BYTES: &str = "262144";

/// Manages background favicon downloads and caches decoded `RenderImage`s by URL.
pub struct FaviconCache {
    cache: HashMap<String, Option<Arc<RenderImage>>>,
    in_flight: HashSet<String>,
    tx: Sender<(String, Option<Arc<RenderImage>>)>,
    rx: Receiver<(String, Option<Arc<RenderImage>>)>,
}

impl Default for FaviconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl FaviconCache {
    /// Creates an empty favicon cache.
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            cache: HashMap::new(),
            in_flight: HashSet::new(),
            tx,
            rx,
        }
    }

    /// Returns a cached favicon image if already decoded.
    pub fn get(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.cache.get(url).and_then(|entry| entry.clone())
    }

    /// Schedules a background fetch for `url` if not already cached or in flight.
    pub fn request(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty()
            || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://"))
            || self.cache.contains_key(trimmed)
            || !self.in_flight.insert(trimmed.to_string())
        {
            return;
        }

        let target = trimmed.to_string();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let decoded = fetch_and_decode_favicon(&target);
            let _ = tx.send((target, decoded));
        });
    }

    /// Drains completed background decodes into the cache. Returns true if any new icon arrived.
    pub fn drain_ready(&mut self) -> bool {
        let mut changed = false;
        while let Ok((url, image)) = self.rx.try_recv() {
            self.in_flight.remove(&url);
            let had_image = image.is_some();
            self.cache.insert(url, image);
            if had_image {
                changed = true;
            }
        }
        changed
    }
}

fn fetch_and_decode_favicon(url: &str) -> Option<Arc<RenderImage>> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "4",
            "--max-filesize",
            MAX_FAVICON_BYTES,
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    decode_favicon_bytes(&output.stdout)
}

/// Decodes raw PNG/ICO/JPEG/WebP bytes into a 16×16 BGRA [`RenderImage`].
pub fn decode_favicon_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let dynamic = image::load_from_memory(bytes).ok()?;
    let resized = dynamic
        .resize_exact(FAVICON_SIZE, FAVICON_SIZE, FilterType::Triangle)
        .to_rgba8();
    let mut bgra = resized.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(FAVICON_SIZE, FAVICON_SIZE, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, Rgba, RgbaImage};

    use super::decode_favicon_bytes;

    #[test]
    fn valid_png_favicon_decodes_to_16x16_bgra_render_image() {
        let mut src = RgbaImage::new(32, 32);
        for pixel in src.pixels_mut() {
            *pixel = Rgba([0x10, 0x80, 0xf0, 0xff]);
        }
        let mut encoded = Vec::new();
        src.write_to(&mut Cursor::new(&mut encoded), ImageFormat::Png)
            .expect("encode png");

        let rendered = decode_favicon_bytes(&encoded).expect("decode favicon");
        let bytes = rendered.as_bytes(0).expect("bgra frame bytes");
        assert_eq!(bytes.len(), 16 * 16 * 4);
        // R and B channels swapped into BGRA order for GPUI.
        assert_eq!(bytes[0], 0xf0);
        assert_eq!(bytes[1], 0x80);
        assert_eq!(bytes[2], 0x10);
        assert_eq!(bytes[3], 0xff);
    }
}
