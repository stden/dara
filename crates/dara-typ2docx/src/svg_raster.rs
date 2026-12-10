//! Растеризация SVG → PNG до записи в `word/media`.
//!
//! Зачем: MS Word рендерит встроенный SVG нестабильно. Спецификация ECMA-376
//! ввела расширение SVG-в-DOCX позже основного стандарта; Word 2019/2021
//! на Windows падает на сложных Plotly-выгрузках, а LibreOffice
//! пересохраняет SVG-часть в `.svgz` без реального gzip — после чего
//! Word отказывается открыть файл (см. `tools/fix_docx_svgz.py`).
//! Python-компилятор `tools/typst2docx` обходит это через
//! `cairosvg.svg2png(output_width=1600)`. Здесь — то же самое на Rust,
//! через `resvg`/`usvg`/`tiny-skia`, которые Typst и так тянет
//! транзитивно.

use anyhow::{Context, Result, anyhow};

/// Ширина PNG в пикселях. Совпадает со значением `output_width=1600`
/// в [`tools/typst2docx/docx_writer.py::DocxWriter._resolve_image`],
/// чтобы оба компилятора отдавали одинаково растрированный артефакт.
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

/// Растеризовать SVG-байты в PNG-байты, сохраняя пропорции.
///
/// Ширина результата фиксируется на `TARGET_WIDTH_PX`; высота
/// масштабируется по `viewBox`. Если SVG невалиден или у дерева нулевой
/// размер — возвращается `Err`, и вызывающий код должен оставить
/// исходные байты (fallback на сырое SVG-вложение, чтобы не терять
/// картинку вовсе).
pub fn svg_to_png(svg_bytes: &[u8]) -> Result<Vec<u8>> {
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(svg_bytes, &opt).context("usvg: не удалось распарсить SVG")?;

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

    /// Минимальный валидный SVG — синий квадрат 100×100.
    /// Проверяет happy-path: парсинг, рендер, заголовок PNG.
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

    /// SVG с непропорциональным viewBox — высота должна масштабироваться.
    #[test]
    fn preserves_aspect_ratio() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100">
            <rect width="200" height="100" fill="red"/>
        </svg>"#;
        let png = svg_to_png(svg).expect("растеризация должна пройти");
        // Декодируем заголовок PNG: байты 16..20 — width BE, 20..24 — height BE.
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert_eq!(w, TARGET_WIDTH_PX);
        assert_eq!(h, TARGET_WIDTH_PX / 2);
    }

    /// Битый SVG — должны получить ошибку, а не панику.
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
