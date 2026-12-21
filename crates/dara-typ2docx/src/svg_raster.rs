//! SVG-to-PNG rasterization prior to embedding in `word/media`.
//!
//! Microsoft Word handles embedded SVGs inconsistently across versions, so SVG
//! images are rasterized at `TARGET_WIDTH_PX = 1600` via `resvg`/`usvg`/`tiny-skia`.

use anyhow::{Context, Result, anyhow};

/// Target PNG width in pixels (`1600 px` for crisp print/display output).
const TARGET_WIDTH_PX: u32 = 1600;
const MAX_TARGET_HEIGHT_PX: u32 = 16_384;

fn compute_target_dimensions(svg_w: f32, svg_h: f32) -> Result<(f32, u32, u32)> {
    if !(svg_w.is_finite() && svg_h.is_finite()) || svg_w <= 0.0 || svg_h <= 0.0 {
        return Err(anyhow!("usvg: вырожденный размер дерева {svg_w}×{svg_h}"));
    }
    let scale = TARGET_WIDTH_PX as f32 / svg_w;
    let scaled_h = (svg_h * scale).round().max(1.0);
    if !scaled_h.is_finite() || scaled_h > MAX_TARGET_HEIGHT_PX as f32 {
        return Err(anyhow!(
            "usvg: высота растра превышает допустимый предел ({scaled_h} > {MAX_TARGET_HEIGHT_PX})"
        ));
    }
    Ok((scale, TARGET_WIDTH_PX, scaled_h as u32))
}

fn allocate_pixmap(px_w: u32, px_h: u32) -> Result<tiny_skia::Pixmap> {
    tiny_skia::Pixmap::new(px_w, px_h)
        .ok_or_else(|| anyhow!("tiny-skia: не удалось аллоцировать pixmap {px_w}×{px_h}"))
}

/// Rasterize SVG bytes into PNG bytes while preserving aspect ratio.
///
/// Output width is fixed at `TARGET_WIDTH_PX`; height scales proportionally from `viewBox`.
/// Returns an `Err` if the SVG is invalid or has degenerate bounds so callers can fall back.
pub fn svg_to_png(svg_bytes: &[u8]) -> Result<Vec<u8>> {
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(svg_bytes, &opt, &usvg::Resolvers::default())
        .context("usvg: не удалось распарсить SVG")?;

    let svg_size = tree.size();
    let (scale, px_w, px_h) = compute_target_dimensions(svg_size.width(), svg_size.height())?;

    allocate_pixmap(px_w, px_h).and_then(|mut pixmap| {
        let transform = tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap
            .encode_png()
            .context("tiny-skia: кодирование pixmap → PNG")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal valid SVG (100x100 blue square) testing parsing, rendering, and PNG header.
    #[test]
    fn rasterizes_minimal_svg() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <rect width="100" height="100" fill="blue"/>
        </svg>"#;
        let png = svg_to_png(svg).expect("растеризация должна пройти");
        assert!(
            png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "ожидался PNG-сигнатура, получено: {:?}",
            &png[..8.min(png.len())]
        );
    }

    /// Non-square viewBox should preserve aspect ratio when scaled to `TARGET_WIDTH_PX`.
    #[test]
    fn preserves_aspect_ratio() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100">
            <rect width="200" height="100" fill="red"/>
        </svg>"#;
        let png = svg_to_png(svg).expect("растеризация должна пройти");
        // Decode PNG IHDR dimensions: bytes 16..20 = big-endian width, 20..24 = height.
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert_eq!(w, TARGET_WIDTH_PX);
        assert_eq!(h, TARGET_WIDTH_PX / 2);
    }

    /// Corrupted SVG bytes should return an error cleanly without panicking.
    #[test]
    fn rejects_garbage() {
        let result = svg_to_png(b"not an svg at all");
        assert!(result.is_err(), "должна быть ошибка для не-SVG");
    }

    #[test]
    fn rejects_degenerate_dimensions_and_invalid_pixmap() {
        assert!(compute_target_dimensions(0.0, 10.0).is_err());
        assert!(compute_target_dimensions(10.0, -5.0).is_err());
        assert!(compute_target_dimensions(f32::NAN, 10.0).is_err());
        assert!(allocate_pixmap(0, 10).is_err());
        let oversized_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="10000000"><rect width="1" height="1"/></svg>"#;
        assert!(svg_to_png(oversized_svg).is_err());
    }
}
