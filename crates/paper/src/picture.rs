//! Our own drawings as pixels, with the fonts that travel along: no system font, no file and no address is ever looked at.
use crate::{Error, Result, fonts::current};
use resvg::{tiny_skia, usvg};
use std::sync::Arc;

/// Draws an SVG `scale` times its size as a PNG.
pub fn to_png(svg: &str, scale: f32) -> Result<Vec<u8>> {
    let say = |e: String| Error::Render(e); let fonts = current(); let mut db = usvg::fontdb::Database::new();
    for f in &fonts.fonts { if f.index() == 0 { db.load_font_source(usvg::fontdb::Source::Binary(Arc::new(f.data().clone()))); } }
    let options = usvg::Options { fontdb: Arc::new(db), font_family: "Noto Sans".into(), resources_dir: None, image_href_resolver: usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _| None), resolve_string: Box::new(|_, _| None) }, ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &options).map_err(|e| say(e.to_string()))?; let size = tree.size(); let (w, h) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
    if w == 0 || h == 0 || w > 12_000 || h > 12_000 || w as u64 * h as u64 > 60_000_000 { return Err(Error::TooLarge("the picture is larger than 60 million dots")); }
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or_else(|| say("no room for the picture".into()))?; map.fill(tiny_skia::Color::WHITE); resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut()); map.encode_png().map_err(|e| say(e.to_string()))
}
