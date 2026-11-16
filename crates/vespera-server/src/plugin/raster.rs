//! SVG drawn by plugins, turned into PNG or JPEG pictures by the panel. Plugins
//! bring their own fonts (files under `fonts/` in the package); without any, text
//! is left out of the picture. Nothing in the SVG is fetched: no files, no network.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg;
pub use resvg::usvg::fontdb;

/// Longest SVG a plugin may hand over.
pub const MAX_SVG: usize = 2 << 20;
/// Largest picture, in pixels a side, after scaling.
const MAX_SIDE: u32 = 4096;
/// Largest font file loaded from a plugin.
const MAX_FONT: u64 = 32 << 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Png,
    Jpeg,
}

/// How a picture is made.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub format: Format,
    /// 1 to 4: how many pixels per SVG unit.
    pub scale: f32,
    /// What shows through transparent parts. JPEG has no transparency, so it is white there unless given.
    pub background: Option<[u8; 3]>,
    /// JPEG quality, 30 to 100.
    pub quality: u8,
}

impl Look {
    /// From the options a plugin answered with: `format`, `scale`, `background` (`#rrggbb`) and `quality`.
    pub fn from_answer(v: &serde_json::Value, format: Format) -> Self {
        let scale = v.get("scale").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        let quality = v.get("quality").and_then(serde_json::Value::as_u64).unwrap_or(85);
        Self {
            format,
            scale: if scale.is_finite() { scale.clamp(1.0, 4.0) as f32 } else { 1.0 },
            background: v.get("background").and_then(serde_json::Value::as_str).and_then(hex),
            quality: quality.clamp(30, 100) as u8,
        }
    }
}

/// `#rrggbb` as bytes.
pub fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// The fonts of a plugin: every `.ttf`, `.otf` and `.ttc` under its `fonts/`. The
/// first family found stands in for the generic ones (sans-serif, monospace, ...),
/// so any font-family list in the SVG ends on it.
pub fn load_fonts(root: &Path) -> Arc<fontdb::Database> {
    let mut db = fontdb::Database::new();
    let mut files: Vec<_> = std::fs::read_dir(root.join("fonts"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc"))
                && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MAX_FONT)
        })
        .collect();
    files.sort();
    for f in files {
        if let Ok(data) = std::fs::read(&f) {
            db.load_font_data(data);
        }
    }
    let first = db.faces().find_map(|f| f.families.first().map(|(name, _)| name.clone()));
    if let Some(family) = first {
        db.set_sans_serif_family(family.clone());
        db.set_serif_family(family.clone());
        db.set_monospace_family(family.clone());
        db.set_cursive_family(family.clone());
        db.set_fantasy_family(family);
    }
    Arc::new(db)
}

/// Draw an SVG and encode the picture.
pub fn render(svg: &str, fonts: &Arc<fontdb::Database>, look: Look) -> Result<Vec<u8>> {
    if svg.len() > MAX_SVG {
        bail!("the SVG is larger than {} MiB", MAX_SVG >> 20);
    }
    let opt = usvg::Options { fontdb: fonts.clone(), ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &opt).context("not a valid SVG")?;
    let size = tree.size();
    let (w, h) = ((size.width() * look.scale).ceil(), (size.height() * look.scale).ceil());
    if !(1.0..=MAX_SIDE as f32).contains(&w) || !(1.0..=MAX_SIDE as f32).contains(&h) {
        bail!("the picture would be {w}×{h} pixels; at most {MAX_SIDE} a side");
    }
    let mut pixmap = Pixmap::new(w as u32, h as u32).context("out of memory")?;
    let background = match look.format {
        Format::Jpeg => Some(look.background.unwrap_or([255, 255, 255])),
        Format::Png => look.background,
    };
    if let Some([r, g, b]) = background {
        pixmap.fill(Color::from_rgba8(r, g, b, 255));
    }
    resvg::render(&tree, Transform::from_scale(look.scale, look.scale), &mut pixmap.as_mut());
    match look.format {
        Format::Png => pixmap.encode_png().context("PNG encoding failed"),
        Format::Jpeg => {
            // Opaque throughout: the background was painted first.
            let rgb: Vec<u8> = pixmap.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let mut out = Vec::with_capacity(rgb.len() / 8);
            jpeg_encoder::Encoder::new(&mut out, look.quality)
                .encode(&rgb, pixmap.width() as u16, pixmap.height() as u16, jpeg_encoder::ColorType::Rgb)
                .context("JPEG encoding failed")?;
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><rect x="10" y="10" width="40" height="20" fill="#ff0000"/><text x="60" y="28" font-family="Helvetica,sans-serif" font-size="16">东京 ok</text></svg>"##;

    fn look(format: Format) -> Look {
        Look { format, scale: 1.0, background: None, quality: 85 }
    }

    #[test]
    fn pictures_of_svg() {
        let none = Arc::new(fontdb::Database::new());
        let png = render(SVG, &none, look(Format::Png)).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let jpeg = render(SVG, &none, look(Format::Jpeg)).unwrap();
        assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF]);
        // Twice the scale, twice the size: the PNG header holds width and height.
        let big = render(SVG, &none, Look { scale: 2.0, ..look(Format::Png) }).unwrap();
        assert_eq!(
            (u32::from_be_bytes(big[16..20].try_into().unwrap()), u32::from_be_bytes(big[20..24].try_into().unwrap())),
            (240, 80)
        );
        assert!(render("not svg", &none, look(Format::Png)).is_err());
        let huge = r#"<svg xmlns="http://www.w3.org/2000/svg" width="5000" height="10"/>"#;
        assert!(render(huge, &none, look(Format::Png)).is_err(), "pictures have a size limit");
    }

    #[test]
    fn text_needs_a_font() {
        let none = Arc::new(fontdb::Database::new());
        let dir = std::env::temp_dir().join(format!("vespera-raster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        // The font the status image plugin ships.
        std::fs::write(
            dir.join("fonts/font.ttf"),
            include_bytes!("../../../../examples/plugin-status-image/fonts/NotoSansSC-Medium-subset.ttf"),
        )
        .unwrap();
        let fonts = load_fonts(&dir);
        assert!(!fonts.is_empty());
        let only_text = SVG.replace(r##"<rect x="10" y="10" width="40" height="20" fill="#ff0000"/>"##, "");
        let ink = |db: &Arc<fontdb::Database>| {
            let png = render(&only_text, db, Look { background: Some([255, 255, 255]), ..look(Format::Png) }).unwrap();
            let p = Pixmap::decode_png(&png).unwrap();
            p.data().as_chunks::<4>().0.iter().filter(|px| px[0] < 128).count()
        };
        assert_eq!(ink(&none), 0, "no font, no text");
        assert!(ink(&fonts) > 50, "Chinese and Latin text drawn with the plugin's font");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn options() {
        assert_eq!(hex("#0a0B0c"), Some([10, 11, 12]));
        assert_eq!((hex("0a0b0c"), hex("#zzzzzz"), hex("#fff")), (None, None, None));
        let l =
            Look::from_answer(&serde_json::json!({"scale": 9, "quality": 5, "background": "#102030"}), Format::Jpeg);
        assert_eq!((l.scale, l.quality, l.background), (4.0, 30, Some([16, 32, 48])));
        assert_eq!(Look::from_answer(&serde_json::json!({}), Format::Png).scale, 1.0);
    }
}
