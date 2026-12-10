//! Icons and brand assets: gpui-kit's selected Lucide icons plus Fjor's Feather-themed emblem.
//!
//! Only the Lucide icons actually used by Fjor are embedded via `icon_assets!`, keeping
//! binary size small while remaining compatible with `gpui_kit::component` defaults.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::{
    AssetSource, RenderImage, Result, SharedString,
    assets::{Assets as ComponentDefaultAssets, icon_assets},
};
use image::{Frame, ImageBuffer, Rgba, imageops::FilterType};

icon_assets!(
    FjorIcons,
    [
        ArrowLeft,
        ArrowRight,
        RotateCw,
        RefreshCw,
        Star,
        Copy,
        Check,
        Plus,
        X,
        Settings,
        PanelLeft,
        Columns2,
        Shield,
        Globe,
        Search,
        Terminal,
        Puzzle,
        Keyboard,
        Network,
        Lock,
        Sparkles,
        SlidersHorizontal,
        ExternalLink,
        Command,
        Compass,
        Eye,
        EyeOff,
    ]
);

const FJOR_ICON_SVG: &[u8] = include_bytes!("../assets/fjor.svg");
pub const FJOR_ICON_PNG: &[u8] = include_bytes!("../assets/fjor-256.png");

/// Decodes Fjor's embedded Feather-themed app icon into a 64×64 BGRA [`RenderImage`].
pub fn load_brand_icon_image() -> Option<Arc<RenderImage>> {
    let dynamic = image::load_from_memory(FJOR_ICON_PNG).ok()?;
    let resized = dynamic
        .resize_exact(64, 64, FilterType::Triangle)
        .to_rgba8();
    let mut bgra = resized.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(64, 64, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

/// Fjor's icon for the window (64×64 RGBA), which the desktop shows in the
/// dock and the window switcher.
pub fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let icon = image::load_from_memory(FJOR_ICON_PNG).ok()?;
    Some(Arc::new(
        icon.resize_exact(64, 64, FilterType::Triangle).to_rgba8(),
    ))
}

/// Composite asset source serving Fjor's app icon, selected Lucide SVGs, and GPUI defaults.
pub struct FjorAssets;

impl AssetSource for FjorAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "icons/fjor.svg" {
            return Ok(Some(Cow::Borrowed(FJOR_ICON_SVG)));
        }
        if let Ok(Some(bytes)) = FjorIcons.load(path) {
            return Ok(Some(bytes));
        }
        ComponentDefaultAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = ComponentDefaultAssets.list(path).unwrap_or_default();
        if "icons/fjor.svg".starts_with(path) && !paths.iter().any(|p| p == "icons/fjor.svg") {
            paths.push("icons/fjor.svg".into());
        }
        if let Ok(selected) = FjorIcons.list(path) {
            for item in selected {
                if !paths.contains(&item) {
                    paths.push(item);
                }
            }
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::{load_brand_icon_image, window_icon};

    #[test]
    fn window_icon_is_64_pixels_square() {
        let icon = window_icon().expect("decode window icon");
        assert_eq!(icon.dimensions(), (64, 64));
    }

    #[test]
    fn embedded_brand_icon_png_decodes_to_render_image() {
        let icon = load_brand_icon_image().expect("decode brand png");
        let size = icon.size(0);
        assert_eq!(size.width.0, 64);
        assert_eq!(size.height.0, 64);
    }
}
