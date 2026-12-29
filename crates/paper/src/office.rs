//! The same document as a Word file and as a web page. Everything people wrote is escaped here; no file refers to anything
//! outside itself, so opening one loads nothing.
use crate::render::{accent, bill_blocks, rtl_lang};
use crate::{Bill, Brand, Error, Layout, Paper, Party, Result, Table, image_info};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

/// Safe inside text and quoted attributes of XML and HTML. Characters XML has no place for are left out.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), '\'' => o.push_str("&#39;"),
            '\t' | '\n' | '\r' => o.push(c), c if (c as u32) < 0x20 || matches!(c as u32, 0xfffe | 0xffff) => {}
            c => o.push(c),
        }
    }
    o
}
fn st<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> { v[k].as_array().into_iter().flatten() }
fn mime(b: &[u8]) -> (&'static str, &'static str) { if b.starts_with(b"\x89PNG") { ("png", "image/png") } else { ("jpeg", "image/jpeg") } }
fn rtl(b: &Bill) -> bool { rtl_lang(&b.language.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()) }

// --- Web page -----------------------------------------------------------------------------------------------------------
struct Html<'a>(&'a Bill);
impl Html<'_> {
    fn picture(&self, n: &Value) -> String {
        match self.0.images.get(st(n, "src")) { Some(b) if !n["key"].is_null() => format!("<img alt=\"{}\" width=\"{}\" src=\"data:{};base64,{}\">", esc(st(n, "alt")), n["w"].as_f64().unwrap_or(300.0) as u32, mime(b).1, STANDARD.encode(b)), _ => format!("<i>{}</i>", esc(st(n, "alt"))) }
    }
    fn inline(&self, n: &Value, k: &str) -> String {
        list(n, k).map(|n| match st(n, "t") {
            "text" => {
                let mut s = esc(st(n, "s")).replace('\n', "<br>");
                for (k, tag) in [("b", "b"), ("i", "i"), ("u", "u"), ("x", "s"), ("sub", "sub"), ("sup", "sup"), ("code", "code")] { if n[k] == true { s = format!("<{tag}>{s}</{tag}>"); } }
                if let Some(c) = n["hl"].as_str() { s = format!("<mark style=\"background:{}\">{s}</mark>", esc(c)); }
                if let Some(c) = n["color"].as_str() { s = format!("<span style=\"color:{}\">{s}</span>", esc(c)); }
                if let Some(h) = n["href"].as_str() { s = format!("<a href=\"{}\" rel=\"noopener noreferrer\">{s}</a>", esc(h)); }
                s
            }
            "br" => "<br>".into(), "image" => self.picture(n), _ => String::new(),
        }).collect()
    }
    fn blocks(&self, ns: &[Value]) -> String {
        let kids = |n: &Value| self.blocks(n["c"].as_array().map_or(&[], Vec::as_slice));
        let align = |n: &Value| n["align"].as_str().map(|a| format!(" style=\"text-align:{}\"", esc(a))).unwrap_or_default();
        ns.iter().map(|n| match st(n, "t") {
            "p" => format!("<p dir=\"auto\"{}>{}</p>", align(n), self.inline(n, "c")),
            "h" => { let l = n["level"].as_u64().unwrap_or(1).clamp(1, 5) + 1; format!("<h{l} dir=\"auto\"{}>{}</h{l}>", align(n), self.inline(n, "c")) }
            "ul" => format!("<ul>{}</ul>", list(n, "c").map(|i| format!("<li>{}</li>", kids(i))).collect::<String>()),
            "ol" => format!("<ol start=\"{}\">{}</ol>", n["start"].as_u64().unwrap_or(1), list(n, "c").map(|i| format!("<li>{}</li>", kids(i))).collect::<String>()),
            "todo" => list(n, "c").map(|i| format!("<div class=\"todo\"><span>{}</span><div>{}</div></div>", if i["on"] == true { "☑" } else { "☐" }, kids(i))).collect(),
            "quote" => format!("<blockquote>{}</blockquote>", kids(n)), "note" => format!("<div class=\"note\">{}</div>", kids(n)),
            "code" => format!("<pre>{}</pre>", esc(st(n, "s"))), "hr" => "<hr>".into(), "break" => "<div class=\"break\"></div>".into(),
            "image" => format!("<p{}>{}</p>", align(n), self.picture(n)),
            "table" => format!("<table class=\"own\">{}</table>", list(n, "rows").map(|r| format!("<tr>{}</tr>", r.as_array().into_iter().flatten().map(|c| { let t = if c["head"] == true { "th" } else { "td" }; format!("<{t} colspan=\"{}\" rowspan=\"{}\">{}</{t}>", c["cols"].as_u64().unwrap_or(1), c["rows"].as_u64().unwrap_or(1), kids(c)) }).collect::<String>())).collect::<String>()),
            _ => String::new(),
        }).collect()
    }
}
fn lines(s: &str) -> String { esc(s).replace('\n', "<br>") }
fn party(p: &Party) -> String { format!("<div>{}<b>{}</b>{}</div>", if p.label.is_empty() { String::new() } else { format!("<small>{}</small><br>", esc(&p.label)) }, esc(&p.name), p.lines.iter().map(|l| format!("<br>{}", esc(l))).collect::<String>()) }
fn grid(t: &Table) -> String {
    let end = |i: usize| if t.columns[i].end { " class=\"end\"" } else { "" };
    let mut o = format!("<table class=\"lines\"><thead><tr>{}</tr></thead><tbody>", t.columns.iter().enumerate().map(|(i, c)| format!("<th scope=\"col\"{}>{}</th>", end(i), esc(&c.label))).collect::<String>());
    for r in &t.rows {
        if r.section { let _ = write!(o, "<tr class=\"section\"><th scope=\"rowgroup\" colspan=\"{}\">{}</th><td class=\"end\">{}</td></tr>", t.columns.len() - 1, esc(&r.cells[0]), esc(r.cells.last().map_or("", String::as_str))); continue; }
        let _ = write!(o, "<tr{}>{}</tr>", if r.muted { " class=\"muted\"" } else { "" }, r.cells.iter().enumerate().map(|(i, c)| format!("<td{}>{}{}</td>", end(i), lines(c), if i == 0 { r.note.as_ref().map(|n| format!("<br><small>{}</small>", lines(n))).unwrap_or_default() } else { String::new() })).collect::<String>());
    }
    o + "</tbody></table>"
}
/// One self-contained page: styles and pictures are inside it, and it runs no scripts.
pub fn bill_html(b: &Bill, brand: &Brand) -> Result<String> {
    let (before, after, _) = bill_blocks(b)?; let h = Html(b); let color = accent(brand.color.as_deref());
    let logo = brand.logo.as_ref().filter(|l| b.show_logo && image_info(l).is_ok()).map(|l| format!("<img class=\"logo\" alt=\"{}\" src=\"data:{};base64,{}\">", esc(&brand.name), mime(l).1, STANDARD.encode(l))).unwrap_or_default();
    let look = match b.layout { Layout::Classic => "classic", Layout::Modern => "modern", Layout::Compact => "compact", Layout::Letter => "letter" };
    let facts = b.facts.iter().map(|(k, v)| format!("<dt>{}</dt><dd>{}</dd>", esc(k), esc(v))).collect::<String>();
    let state = b.state.as_ref().map(|s| format!("<p class=\"state\">{}</p>", esc(s))).unwrap_or_default();
    let mut o = format!("<!doctype html><html lang=\"{}\" dir=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\"><title>{}</title><style>\
:root{{--a:{color}}}*{{box-sizing:border-box}}body{{margin:0 auto;max-width:820px;padding:40px 24px;font:{}px/1.5 system-ui,sans-serif;color:#1c1f26;background:#fff}}small,dt,.lines th,.sums dt,.notes p{{color:#5b6270}}\
header{{display:flex;flex-wrap:wrap;gap:24px;justify-content:space-between}}h1{{margin:0;font-size:2em;color:var(--a)}}.logo{{max-height:56px;max-width:220px;display:block;margin-bottom:8px}}.state{{margin:4px 0;font-weight:600;color:#8a6a00}}\
dl{{display:grid;grid-template-columns:auto auto;gap:4px 16px;margin:8px 0;justify-content:end}}dd{{margin:0;text-align:end}}.to{{margin:24px 0}}table{{width:100%;border-collapse:collapse;margin:20px 0}}td,th{{padding:7px 6px;text-align:start;vertical-align:top}}\
.lines thead th{{border-bottom:2px solid var(--a)}}.lines td{{border-bottom:1px solid #d5d9e0}}.lines .end{{text-align:end;white-space:nowrap}}.section th,.section td{{color:#1c1f26;font-weight:700;padding-top:14px}}.muted{{color:#5b6270}}.own td,.own th{{border:1px solid #d5d9e0}}\
.sums{{width:min(100%,340px);margin-inline-start:auto;display:block}}.sums div{{display:flex;justify-content:space-between;padding:4px 6px}}.sums .strong{{border-top:2px solid var(--a);font-weight:700;font-size:1.15em}}.sums .strong dt{{color:inherit}}\
blockquote,.note{{margin:12px 0;padding:8px 14px;border-inline-start:3px solid var(--a);background:#f6f7f9}}pre{{background:#f6f7f9;padding:10px;overflow:auto}}img{{max-width:100%;height:auto}}.todo{{display:flex;gap:8px}}\
.modern header{{background:var(--a);color:#fff;padding:18px;border-radius:6px}}.modern h1,.modern .state{{color:#fff}}.modern .logo{{background:#fff;padding:6px;border-radius:4px}}.modern .lines thead th{{background:var(--a);color:#fff}}.compact{{font-size:.88em}}.compact td,.compact th{{padding:4px 5px}}.letter h1{{color:inherit;font-size:1.5em}}\
.annex{{margin-top:48px}}@media print{{body{{max-width:none;padding:0}}.break,.annex{{break-before:page}}tr{{break-inside:avoid}}}}</style></head><body class=\"{look}\">", esc(&b.language), if rtl(b) { "rtl" } else { "ltr" }, esc(&b.heading), (if b.size > 0.0 { b.size.clamp(8.0, 13.0) } else { 10.0 }) * 1.4);
    let _ = write!(o, "<header>{}<div><h1>{}</h1>{state}{}</div></header>", if b.layout == Layout::Modern { logo.clone() } else { format!("<div>{logo}{}</div>", party(&b.from)) }, esc(&b.heading), if b.layout == Layout::Modern { String::new() } else { format!("<dl>{facts}</dl>") });
    if b.layout == Layout::Modern { let _ = write!(o, "<div style=\"display:flex;flex-wrap:wrap;gap:24px;justify-content:space-between;margin:20px 0\">{}{}<dl>{facts}</dl></div>", party(&b.to), party(&b.from)); } else { let _ = write!(o, "<div class=\"to\">{}</div>", party(&b.to)); }
    if let Some(t) = &b.title { let _ = write!(o, "<h2>{}</h2>", esc(t)); }
    if let Some(t) = &b.intro { let _ = write!(o, "<p>{}</p>", lines(t)); }
    o += &h.blocks(&before); o += &grid(&b.lines);
    let _ = write!(o, "<dl class=\"sums\">{}</dl>", b.sums.iter().map(|s| format!("<div{}><dt>{}</dt><dd>{}</dd></div>", if s.strong { " class=\"strong\"" } else { "" }, esc(&s.label), esc(&s.value))).collect::<String>());
    o += &h.blocks(&after);
    if let Some((t, p)) = &b.code { let _ = write!(o, "<section class=\"notes\"><p><img alt=\"{0}\" width=\"130\" src=\"data:image/png;base64,{1}\"><br>{0}</p></section>", esc(t), STANDARD.encode(p)); }
    for (k, v) in &b.notes { let _ = write!(o, "<section class=\"notes\"><h3>{}</h3><p>{}</p></section>", esc(k), lines(v)); }
    for a in &b.annexes { let _ = write!(o, "<section class=\"annex\">{}{}</section>", a.title.as_ref().map(|t| format!("<h2>{}</h2>", esc(t))).unwrap_or_default(), grid(a)); }
    if let Some(f) = &b.footer { let _ = write!(o, "<footer><small>{}</small></footer>", esc(f)); }
    Ok(o + "</body></html>")
}

// --- Word ---------------------------------------------------------------------------------------------------------------
/// Widths are in twentieths of a point: what is left of the page between its margins.
struct Word<'a> { b: &'a Bill, media: Vec<(&'static str, Vec<u8>)>, links: Vec<String>, ordered: Vec<u64>, width: u32, ids: usize }
#[derive(Clone, Copy, Default)]
struct Look<'a> { bold: bool, size: Option<f64>, color: Option<&'a str> }
impl Word<'_> {
    fn run(s: &str, l: Look) -> String {
        let mut p = String::new();
        if l.bold { p += "<w:b/><w:bCs/>"; }
        if let Some(c) = l.color { let _ = write!(p, "<w:color w:val=\"{}\"/>", c.trim_start_matches('#')); }
        if let Some(z) = l.size { let z = (z * 2.0).round() as u32; let _ = write!(p, "<w:sz w:val=\"{z}\"/><w:szCs w:val=\"{z}\"/>"); }
        Self::styled(s, &p)
    }
    fn styled(s: &str, props: &str) -> String { s.split('\n').enumerate().map(|(i, x)| format!("<w:r><w:rPr>{props}</w:rPr>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>", if i > 0 { "<w:br/>" } else { "" }, esc(x))).collect() }
    fn para(props: &str, body: &str) -> String { format!("<w:p><w:pPr>{props}</w:pPr>{body}</w:p>") }
    fn picture(&mut self, bytes: &[u8], alt: &str, w_px: f64) -> String {
        let Ok((w, h)) = image_info(bytes) else { return Self::run(alt, Look::default()) };
        let i = self.media.iter().position(|m| m.1 == bytes).unwrap_or_else(|| { self.media.push((mime(bytes).0, bytes.to_vec())); self.media.len() - 1 });
        self.ids += 1; let id = self.ids;
        let cx = (w_px * 9525.0).min(self.width as f64 * 635.0).max(9525.0) as u64; let cy = (cx as f64 * h as f64 / w as f64) as u64;
        format!("<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rIdM{i}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>", esc(alt))
    }
    fn image(&mut self, n: &Value) -> String { let b = self.b; match b.images.get(st(n, "src")) { Some(x) if !n["key"].is_null() => self.picture(x, st(n, "alt"), n["w"].as_f64().unwrap_or(300.0)), _ => Self::run(st(n, "alt"), Look::default()) } }
    fn inline(&mut self, n: &Value) -> String {
        let mut o = String::new();
        for n in list(n, "c") {
            match st(n, "t") {
                "text" => {
                    // The order of these is fixed by the format.
                    let mut p = String::new(); let on = |k: &str| n[k] == true;
                    if on("code") { p += "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>"; }
                    if on("b") { p += "<w:b/><w:bCs/>"; }
                    if on("i") { p += "<w:i/><w:iCs/>"; }
                    if on("x") { p += "<w:strike/>"; }
                    if let Some(c) = n["color"].as_str() { let _ = write!(p, "<w:color w:val=\"{}\"/>", esc(c.trim_start_matches('#'))); } else if n["href"].is_string() { p += "<w:color w:val=\"1F4FA3\"/>"; }
                    if on("u") || n["href"].is_string() { p += "<w:u w:val=\"single\"/>"; }
                    if let Some(c) = n["hl"].as_str() { let _ = write!(p, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", esc(c.trim_start_matches('#'))); }
                    if on("sub") { p += "<w:vertAlign w:val=\"subscript\"/>"; } else if on("sup") { p += "<w:vertAlign w:val=\"superscript\"/>"; }
                    let r = Self::styled(st(n, "s"), &p);
                    if let Some(h) = n["href"].as_str() { self.links.push(h.into()); let _ = write!(o, "<w:hyperlink r:id=\"rIdL{}\">{r}</w:hyperlink>", self.links.len() - 1); } else { o += &r; }
                }
                "br" => o += "<w:r><w:br/></w:r>", "image" => o += &self.image(n), _ => {}
            }
        }
        o
    }
    fn blocks(&mut self, ns: &[Value], lead: &str) -> String {
        let mut o = String::new(); let kids = |n: &Value| n["c"].as_array().cloned().unwrap_or_default();
        for n in ns {
            let jc = match st(n, "align") { "center" => "<w:jc w:val=\"center\"/>", "right" => "<w:jc w:val=\"right\"/>", "justify" => "<w:jc w:val=\"both\"/>", _ => "" };
            match st(n, "t") {
                "p" => { let i = self.inline(n); o += &Self::para(&format!("{lead}{jc}"), &i); }
                "h" => { let i = self.inline(n); let l = n["level"].as_u64().unwrap_or(1).clamp(1, 3); o += &Self::para(&format!("<w:pStyle w:val=\"Heading{l}\"/>{jc}"), &i); }
                t @ ("ul" | "ol") => {
                    let id = if t == "ul" { 1 } else { self.ordered.push(n["start"].as_u64().unwrap_or(1)); self.ordered.len() + 1 };
                    // The depth is how often a list is already open around this one.
                    let depth = lead.split_once("w:ilvl w:val=\"").and_then(|x| x.1.split('"').next()).and_then(|x| x.parse::<u32>().ok()).map_or(0, |d| (d + 1).min(8));
                    for i in kids(n) { let c = kids(&i); for (k, b) in c.iter().enumerate() { let nested = matches!(st(b, "t"), "ul" | "ol"); let lead = if k == 0 || nested { format!("<w:numPr><w:ilvl w:val=\"{depth}\"/><w:numId w:val=\"{id}\"/></w:numPr>") } else { format!("<w:ind w:left=\"{}\"/>", 720 * (depth + 1)) }; o += &self.blocks(std::slice::from_ref(b), &lead); } }
                }
                "todo" => for i in kids(n) { let mut first = true; for b in kids(&i) { if first && st(&b, "t") == "p" { let r = self.inline(&b); o += &Self::para("", &format!("{}{r}", Self::run(if i["on"] == true { "☑ " } else { "☐ " }, Look::default()))); } else { o += &self.blocks(&[b], lead); } first = false; } },
                "quote" | "note" => o += &self.blocks(&kids(n), "<w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"8A93A3\"/></w:pBdr>"),
                "code" => o += &Self::para("", &Self::styled(st(n, "s"), "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>")),
                "hr" => o += "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"D5D9E0\"/></w:pBdr></w:pPr></w:p>",
                "break" => o += "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>",
                "image" => { let i = self.image(n); o += &Self::para(jc, &i); }
                "table" => {
                    let widths: Vec<f64> = list(n, "widths").map(|w| w.as_f64().unwrap_or(1.0)).collect(); let all = widths.iter().sum::<f64>().max(1.0); let w: Vec<u32> = widths.iter().map(|x| (x / all * self.width as f64) as u32).collect();
                    let _ = write!(o, "<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/>{}</w:tblPr><w:tblGrid>{}</w:tblGrid>", self.width, borders("D5D9E0"), w.iter().map(|x| format!("<w:gridCol w:w=\"{x}\"/>")).collect::<String>());
                    // A cell over several rows has to be named again in each of them.
                    let mut down: Vec<(u64, u64)> = vec![(0, 0); w.len()];
                    for r in list(n, "rows") {
                        o += "<w:tr>"; let mut x = 0; let mut cells = r.as_array().into_iter().flatten();
                        while x < w.len() {
                            if down[x].0 > 0 { let span = down[x].1; down[x].0 -= 1; let _ = write!(o, "<w:tc><w:tcPr><w:gridSpan w:val=\"{span}\"/><w:vMerge/></w:tcPr><w:p/></w:tc>"); x += span.max(1) as usize; continue; }
                            let Some(c) = cells.next() else { break }; let (cols, rows) = (c["cols"].as_u64().unwrap_or(1), c["rows"].as_u64().unwrap_or(1)); if rows > 1 { down[x] = (rows - 1, cols); }
                            let mut body = self.blocks(&kids(c), ""); if !body.ends_with("</w:p>") { body += "<w:p/>"; }
                            let _ = write!(o, "<w:tc><w:tcPr><w:gridSpan w:val=\"{cols}\"/>{}{}</w:tcPr>{body}</w:tc>", if rows > 1 { "<w:vMerge w:val=\"restart\"/>" } else { "" }, if c["head"] == true { "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EEF1F5\"/>" } else { "" }); x += cols as usize;
                        }
                        o += "</w:tr>";
                    }
                    o += "</w:tbl><w:p/>";
                }
                _ => {}
            }
        }
        o
    }
    fn party(p: &Party) -> String {
        let mut b = String::new(); if !p.label.is_empty() { b += &Self::run(&format!("{}\n", p.label), Look { color: Some("5B6270"), ..Default::default() }); }
        b += &Self::run(&p.name, Look { bold: true, ..Default::default() }); if !p.lines.is_empty() { b += &Self::run(&format!("\n{}", p.lines.join("\n")), Look::default()); }
        Self::para("", &b)
    }
    fn grid(&self, t: &Table, color: &str) -> String {
        // Figures get what they need; the wide columns share the rest.
        let need: Vec<u32> = t.columns.iter().enumerate().map(|(i, c)| (t.rows.iter().filter(|r| !r.section).map(|r| r.cells[i].chars().count()).max().unwrap_or(0).max(c.label.chars().count()) as u32 * 115 + 220).clamp(700, 2600)).collect();
        let (wide, fixed) = (t.columns.iter().filter(|c| c.wide).count() as u32, t.columns.iter().zip(&need).filter(|(c, _)| !c.wide).map(|(_, n)| *n).sum::<u32>());
        let w: Vec<u32> = t.columns.iter().zip(&need).map(|(c, n)| if c.wide { (self.width.saturating_sub(fixed) / wide.max(1)).max(1200) } else { *n }).collect();
        let cell = |w: u32, span: usize, end: bool, runs: String, line: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/><w:gridSpan w:val=\"{span}\"/><w:tcBorders><w:bottom w:val=\"single\" {line}/></w:tcBorders></w:tcPr>{}</w:tc>", Self::para(if end { "<w:spacing w:before=\"60\" w:after=\"60\"/><w:jc w:val=\"end\"/>" } else { "<w:spacing w:before=\"60\" w:after=\"60\"/>" }, &runs));
        let hard = format!("w:sz=\"12\" w:color=\"{}\"", color.trim_start_matches('#')); let soft = "w:sz=\"4\" w:color=\"D5D9E0\"";
        let mut o = format!("<w:tbl><w:tblPr>{}<w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>{}</w:tblGrid><w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>", if rtl(self.b) { "<w:bidiVisual/>" } else { "" }, w.iter().sum::<u32>(), w.iter().map(|x| format!("<w:gridCol w:w=\"{x}\"/>")).collect::<String>());
        for (i, c) in t.columns.iter().enumerate() { o += &cell(w[i], 1, c.end, Self::run(&c.label, Look { bold: true, color: Some("5B6270"), ..Default::default() }), &hard); }
        o += "</w:tr>";
        for r in &t.rows {
            o += "<w:tr><w:trPr><w:cantSplit/></w:trPr>"; let last = t.columns.len() - 1;
            if r.section { let b = Look { bold: true, ..Default::default() }; o += &cell(w[..last].iter().sum(), last, false, Self::run(&r.cells[0], b), soft); o += &cell(w[last], 1, true, Self::run(&r.cells[last], b), soft); }
            else { for (i, c) in r.cells.iter().enumerate() { let mut runs = Self::run(c, Look { color: r.muted.then_some("5B6270"), ..Default::default() }); if let Some(n) = r.note.as_ref().filter(|_| i == 0) { runs += &Self::run(&format!("\n{n}"), Look { color: Some("5B6270"), ..Default::default() }); } o += &cell(w[i], 1, t.columns[i].end, runs, soft); } }
            o += "</w:tr>";
        }
        o + "</w:tbl>"
    }
}
fn borders(c: &str) -> String { format!("<w:tblBorders>{}</w:tblBorders>", ["top", "left", "bottom", "right", "insideH", "insideV"].map(|s| format!("<w:{s} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"{c}\"/>")).concat()) }

pub fn bill_word(b: &Bill, brand: &Brand) -> Result<Vec<u8>> {
    let (before, after, _) = bill_blocks(b)?; let color = accent(brand.color.as_deref()); let size = if b.size > 0.0 { b.size.clamp(8.0, 13.0) } else { 10.0 };
    let (page_w, page_h) = match b.paper { Paper::A4 => (11906, 16838), Paper::Letter => (12240, 15840) }; let margin = 1134;
    let mut w = Word { b, media: vec![], links: vec![], ordered: vec![], width: page_w - 2 * margin, ids: 0 };
    let mut left = String::new();
    if let Some(l) = brand.logo.as_ref().filter(|_| b.show_logo) && let Ok((lw, lh)) = image_info(l) { let px = (lw as f64 * 52.0 / lh as f64).min(220.0); let r = w.picture(l, &brand.name, px); left += &Word::para("", &r); }
    left += &Word::party(&b.from);
    let mut right = Word::para("<w:jc w:val=\"end\"/>", &Word::run(&b.heading, Look { bold: true, size: Some(size * 2.0), color: (b.layout != Layout::Letter).then_some(color.as_str()) }));
    if let Some(s) = &b.state { right += &Word::para("<w:jc w:val=\"end\"/>", &Word::run(s, Look { bold: true, color: Some("8A6A00"), ..Default::default() })); }
    for (k, v) in &b.facts { right += &Word::para("<w:spacing w:before=\"0\" w:after=\"20\"/><w:jc w:val=\"end\"/>", &format!("{}{}", Word::run(&format!("{k}  "), Look { color: Some("5B6270"), ..Default::default() }), Word::run(v, Look::default()))); }
    let half = w.width / 2; let bidi = if rtl(b) { "<w:bidiVisual/>" } else { "" };
    let mut body = format!("<w:tbl><w:tblPr>{bidi}<w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"{half}\"/><w:gridCol w:w=\"{half}\"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w=\"{half}\" w:type=\"dxa\"/></w:tcPr>{left}</w:tc><w:tc><w:tcPr><w:tcW w:w=\"{half}\" w:type=\"dxa\"/></w:tcPr>{right}</w:tc></w:tr></w:tbl><w:p/>", half * 2);
    body += &Word::party(&b.to);
    if let Some(t) = &b.title { body += &Word::para("<w:pStyle w:val=\"Heading1\"/>", &Word::run(t, Look::default())); }
    if let Some(t) = &b.intro { body += &Word::para("", &Word::run(t, Look::default())); }
    body += &w.blocks(&before, ""); body += "<w:p/>"; body += &w.grid(&b.lines, &color);
    for (i, s) in b.sums.iter().enumerate() {
        let l = Look { bold: s.strong, size: s.strong.then_some(size * 1.15), ..Default::default() }; let at = w.width; let from = w.width * 11 / 20;
        body += &Word::para(&format!("{}<w:tabs><w:tab w:val=\"right\" w:pos=\"{at}\"/></w:tabs><w:spacing w:before=\"{}\" w:after=\"40\"/><w:ind w:left=\"{from}\"/>", if s.strong { format!("<w:pBdr><w:top w:val=\"single\" w:sz=\"8\" w:space=\"3\" w:color=\"{}\"/></w:pBdr>", color.trim_start_matches('#')) } else { String::new() }, if i == 0 { 160 } else { 40 }), &format!("{}<w:r><w:tab/></w:r>{}", Word::run(&s.label, l), Word::run(&s.value, l)));
    }
    body += &w.blocks(&after, "");
    if let Some((t, p)) = &b.code { let picture = w.picture(p, t, 130.0); body += &Word::para("<w:keepNext/><w:spacing w:before=\"280\" w:after=\"0\"/>", &picture); body += &Word::para("", &Word::run(t, Look { color: Some("5B6270"), ..Default::default() })); }
    for (k, v) in &b.notes { body += &Word::para("<w:spacing w:before=\"280\" w:after=\"40\"/>", &format!("{}{}", Word::run(&format!("{k}\n"), Look { bold: true, ..Default::default() }), Word::run(v, Look { color: Some("5B6270"), ..Default::default() }))); }
    for a in &b.annexes { body += "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>"; if let Some(t) = &a.title { body += &Word::para("<w:pStyle w:val=\"Heading1\"/>", &Word::run(t, Look::default())); } body += &w.grid(a, &color); }
    const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"";
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"; const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"; const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    let document = format!("{HEAD}<w:document {NS}><w:body>{body}<w:p/><w:sectPr><w:footerReference w:type=\"default\" r:id=\"rIdF\"/><w:pgSz w:w=\"{page_w}\" w:h=\"{page_h}\"/><w:pgMar w:top=\"{margin}\" w:right=\"{margin}\" w:bottom=\"{margin}\" w:left=\"{margin}\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/>{}</w:sectPr></w:body></w:document>", if rtl(b) { "<w:bidi/>" } else { "" });
    let field = |f: &str| format!("<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> {f} </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
    let footer = format!("{HEAD}<w:ftr {NS}>{}</w:ftr>", Word::para(&format!("<w:tabs><w:tab w:val=\"right\" w:pos=\"{}\"/></w:tabs>", w.width), &format!("{}<w:r><w:tab/></w:r>{}{}{}", Word::run(b.footer.as_deref().unwrap_or(&b.heading), Look { size: Some(8.0), color: Some("5B6270"), ..Default::default() }), field("PAGE"), Word::run(" / ", Look::default()), field("NUMPAGES"))));
    let level = |fmt: &str, text: &dyn Fn(u32) -> String| (0..9).map(|l| format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", text(l), 720 * (l + 1))).collect::<String>();
    let numbering = format!("{HEAD}<w:numbering {NS}><w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>{}</w:numbering>", level("bullet", &|_| "•".into()), level("decimal", &|l| format!("%{}.", l + 1)),
        w.ordered.iter().enumerate().map(|(i, s)| format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/>{}</w:num>", i + 2, (0..9).map(|l| format!("<w:lvlOverride w:ilvl=\"{l}\"><w:startOverride w:val=\"{}\"/></w:lvlOverride>", s)).collect::<String>())).collect::<String>());
    let z = (size * 2.0).round() as u32;
    let styles = format!("{HEAD}<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Arial\"/><w:sz w:val=\"{z}\"/><w:szCs w:val=\"{z}\"/><w:lang w:val=\"{}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"100\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:pPr>{}</w:pPr></w:style>{}</w:styles>", esc(&b.language), if rtl(b) { "<w:bidi/>" } else { "" },
        [(1, 1.6), (2, 1.3), (3, 1.15)].map(|(l, k)| { let z = (size * 2.0 * k) as u32; format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"100\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val=\"{z}\"/><w:szCs w:val=\"{z}\"/></w:rPr></w:style>", l - 1) }).concat());
    let rels = format!("{HEAD}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rIdS\" Type=\"{REL}/styles\" Target=\"styles.xml\"/><Relationship Id=\"rIdN\" Type=\"{REL}/numbering\" Target=\"numbering.xml\"/><Relationship Id=\"rIdF\" Type=\"{REL}/footer\" Target=\"footer1.xml\"/>{}{}</Relationships>",
        w.media.iter().enumerate().map(|(i, m)| format!("<Relationship Id=\"rIdM{i}\" Type=\"{REL}/image\" Target=\"media/p{i}.{}\"/>", m.0)).collect::<String>(), w.links.iter().enumerate().map(|(i, l)| format!("<Relationship Id=\"rIdL{i}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>", esc(l))).collect::<String>());
    let main = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let types = format!("{HEAD}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Override PartName=\"/word/document.xml\" ContentType=\"{main}.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"{main}.styles+xml\"/><Override PartName=\"/word/numbering.xml\" ContentType=\"{main}.numbering+xml\"/><Override PartName=\"/word/footer1.xml\" ContentType=\"{main}.footer+xml\"/></Types>");
    let root = format!("{HEAD}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/></Relationships>");
    let mut z = zip::ZipWriter::new(Cursor::new(vec![])); let opt = zip::write::SimpleFileOptions::default(); let bad = |e: String| Error::Render(e);
    let mut put = |name: &str, b: &[u8]| -> Result<()> { z.start_file(name, opt).map_err(|e| bad(e.to_string()))?; z.write_all(b).map_err(|e| bad(e.to_string())) };
    put("[Content_Types].xml", types.as_bytes())?; put("_rels/.rels", root.as_bytes())?; put("word/document.xml", document.as_bytes())?; put("word/_rels/document.xml.rels", rels.as_bytes())?; put("word/styles.xml", styles.as_bytes())?; put("word/numbering.xml", numbering.as_bytes())?; put("word/footer1.xml", footer.as_bytes())?;
    for (i, m) in w.media.iter().enumerate() { put(&format!("word/media/p{i}.{}", m.0), &m.1)?; }
    Ok(z.finish().map_err(|e| bad(e.to_string()))?.into_inner())
}
