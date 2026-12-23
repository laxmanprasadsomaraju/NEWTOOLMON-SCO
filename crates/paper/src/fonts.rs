//! Fonts travel inside the binary so a document looks the same on every machine and needs no download.
//! Noto covers the scripts; the Chinese, Japanese and Korean file is cut down to everyday and name characters
//! (`fonts/README.md`). `add_fonts` adds a complete one for rarer characters.
use crate::{Error, Result, input};
use std::path::Path;
use std::sync::{Arc, LazyLock, RwLock};
use typst::foundations::Bytes;
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;

macro_rules! bundled { ($($f:literal),* $(,)?) => { &[$(include_bytes!(concat!("../fonts/", $f)) as &[u8]),*] } }
static FILES: &[&[u8]] = bundled![
    "Caveat-SemiBold.ttf",
    "NotoEmoji-Regular.ttf",
    "NotoSans-Bold.ttf",
    "NotoSans-BoldItalic.ttf",
    "NotoSans-Italic.ttf",
    "NotoSans-Regular.ttf",
    "NotoSansArabic-Bold.ttf",
    "NotoSansArabic-Regular.ttf",
    "NotoSansArmenian-Regular.ttf",
    "NotoSansBengali-Bold.ttf",
    "NotoSansBengali-Regular.ttf",
    "NotoSansCJK-Subset.otf",
    "NotoSansDevanagari-Bold.ttf",
    "NotoSansDevanagari-Regular.ttf",
    "NotoSansEthiopic-Regular.ttf",
    "NotoSansGeorgian-Regular.ttf",
    "NotoSansGujarati-Bold.ttf",
    "NotoSansGujarati-Regular.ttf",
    "NotoSansGurmukhi-Bold.ttf",
    "NotoSansGurmukhi-Regular.ttf",
    "NotoSansHebrew-Bold.ttf",
    "NotoSansHebrew-Regular.ttf",
    "NotoSansKannada-Bold.ttf",
    "NotoSansKannada-Regular.ttf",
    "NotoSansKhmer-Regular.ttf",
    "NotoSansLao-Regular.ttf",
    "NotoSansMalayalam-Bold.ttf",
    "NotoSansMalayalam-Regular.ttf",
    "NotoSansMono-Regular.ttf",
    "NotoSansMyanmar-Regular.ttf",
    "NotoSansSinhala-Regular.ttf",
    "NotoSansTamil-Bold.ttf",
    "NotoSansTamil-Regular.ttf",
    "NotoSansTelugu-Bold.ttf",
    "NotoSansTelugu-Regular.ttf",
    "NotoSansThai-Bold.ttf",
    "NotoSansThai-Regular.ttf",
];
/// Tried in this order for every character. Latin first, so digits and punctuation match across scripts.
pub(crate) const FAMILIES: &[&str] = &[
    "Noto Sans", "Noto Sans Arabic", "Noto Sans Devanagari", "Noto Sans Hebrew", "Noto Sans Thai", "Noto Sans Bengali", "Noto Sans Tamil",
    "Noto Sans Telugu", "Noto Sans Gujarati", "Noto Sans Gurmukhi", "Noto Sans Kannada", "Noto Sans Malayalam", "Noto Sans Sinhala",
    "Noto Sans Armenian", "Noto Sans Georgian", "Noto Sans Ethiopic", "Noto Sans Khmer", "Noto Sans Lao", "Noto Sans Myanmar",
    "Noto Sans CJK SC", "Noto Emoji", "Noto Sans Mono",
];

pub(crate) struct Fonts { pub book: LazyHash<FontBook>, pub fonts: Vec<Font>, pub families: Vec<String> }
fn build(fonts: Vec<Font>, extra: Vec<String>) -> Arc<Fonts> {
    let families = FAMILIES.iter().map(|f| f.to_string()).chain(extra).collect();
    Arc::new(Fonts { book: LazyHash::new(FontBook::from_fonts(&fonts)), fonts, families })
}
static FONTS: LazyLock<RwLock<Arc<Fonts>>> = LazyLock::new(|| {
    RwLock::new(build(FILES.iter().flat_map(|f| Font::iter(Bytes::new(*f))).collect(), vec![]))
});
pub(crate) fn current() -> Arc<Fonts> { FONTS.read().unwrap_or_else(|e| e.into_inner()).clone() }

/// Adds the `.ttf`, `.otf` and `.ttc` files of a folder, for characters the bundled fonts lack. Call once at start.
/// Returns how many fonts were added.
pub fn add_fonts(dir: &Path) -> Result<usize> {
    let mut new = vec![];
    for e in std::fs::read_dir(dir).map_err(|e| Error::Input(format!("Can't read the font folder: {e}")))?.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| ["ttf", "otf", "ttc"].iter().any(|k| x.eq_ignore_ascii_case(k))) { continue; }
        let Ok(b) = std::fs::read(&p) else { return input(format!("Can't read the font {}", p.display())) };
        new.extend(Font::iter(Bytes::new(b)));
    }
    let n = new.len();
    let mut lock = FONTS.write().unwrap_or_else(|e| e.into_inner());
    let mut extra: Vec<String> = lock.families[FAMILIES.len()..].to_vec();
    for f in &new { let name = f.info().family.as_str().to_string(); if !FAMILIES.contains(&name.as_str()) && !extra.contains(&name) { extra.push(name); } }
    let fonts = lock.fonts.iter().cloned().chain(new).collect();
    *lock = build(fonts, extra);
    Ok(n)
}

/// Characters no font here can draw: they would print as empty boxes. Tell people before they send.
pub fn missing_glyphs(text: &str) -> Vec<char> {
    let fonts = current();
    let mut out: Vec<char> = vec![];
    for c in text.chars() {
        // Joiners, variation selectors and direction marks have no shape of their own.
        let silent = c.is_whitespace() || c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}');
        if !silent && !out.contains(&c) && !fonts.fonts.iter().any(|f| f.info().coverage.contains(c as u32)) { out.push(c); }
    }
    out
}
