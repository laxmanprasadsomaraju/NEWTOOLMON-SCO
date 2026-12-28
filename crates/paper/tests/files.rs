mod common;
use common::*;
use keystead_paper::*;

fn text(page: u32, x: f64, y: f64, t: &str) -> Mark { Mark { page, x, y, w: 0.3, h: 0.03, ink: Ink::Text(t.into()), language: None } }
fn signature() -> Ink { Ink::Signature(Signature { mark: SignatureMark::Typed("Zoë Łukasiewicz".into()), name: "Zoë Łukasiewicz".into(), at: "2026-12-23 14:05 CET".into(), meaning: "approved".into() }) }

#[test]
fn marks_land_where_people_see_them() {
    let pages = [("", HELLO), ("/Rotate 90", HELLO), ("/Rotate 180", HELLO), ("/Rotate -90", HELLO), ("/CropBox[100 200 500 700]", HELLO), ("/CropBox[100 200 500 700]/Rotate 270", HELLO),
        // Leaves the drawing moved, scaled and with one save too many; then one restore too many.
        ("", "q 0.1 0 0 0.1 300 300 cm (Q Q) pop"), ("", "Q Q 0.1 0 0 0.1 300 300 cm q")];
    let pdf = plain_pdf(&pages);
    let info = inspect(&pdf).unwrap();
    assert_eq!(info.pages.iter().map(|p| (p.w, p.h, p.rotation)).collect::<Vec<_>>(), [(595.0, 842.0, 0), (842.0, 595.0, 90), (595.0, 842.0, 180), (842.0, 595.0, 270), (400.0, 500.0, 0), (500.0, 400.0, 270), (595.0, 842.0, 0), (595.0, 842.0, 0)]);
    let mut marks = vec![];
    for p in 1..=8 { marks.push(text(p, 0.6, 0.25, "Stamped")); marks.push(Mark { page: p, x: 0.1, y: 0.7, w: 0.35, h: 0.1, ink: signature(), language: Some("de".into()) }); marks.push(Mark { page: p, x: 0.6, y: 0.7, w: 0.05, h: 0.05, ink: Ink::Check(true), language: None }); marks.push(Mark { page: p, x: 0.75, y: 0.7, w: 0.2, h: 0.1, ink: Ink::Image(png(60, 30)), language: None }); }
    let out = overlay(&pdf, &marks).unwrap();
    save("marks.pdf", &out);
    assert!(out.starts_with(&pdf), "what was there is untouched");
    for p in 1..=8 {
        let (x, y) = word_at(&out, p, "Stamped").unwrap_or_else(|| panic!("page {p}"));
        assert!((x - 0.6).abs() < 0.01 && (0.24..0.28).contains(&y), "page {p}: {x} {y}");
        assert!(text_of(&out).contains("Freigegeben"));
    }
    assert!(text_of(&out).contains("Original words"));
    let again = overlay(&out, &[text(1, 0.1, 0.5, "Twice")]).unwrap();
    assert!(word_at(&again, 1, "Twice").is_some() && word_at(&again, 1, "Stamped").is_some());
    assert!(matches!(overlay(&pdf, &[text(9, 0.0, 0.0, "x")]), Err(Error::Input(_))));
    assert!(matches!(overlay(&pdf, &[text(1, 0.9, f64::NAN, "x")]), Err(Error::Input(_))));
    assert_eq!(overlay(&pdf, &[]).unwrap(), pdf);
    assert_eq!(inspect(&[b"\r\nX: y\r\n\r\n", &pdf[..]].concat()).unwrap(), info);
}

#[test]
fn names_on_uploaded_files_print_in_every_script() {
    let names = [("山田太郎", "ja"), ("김민준", "ko"), ("王小明", "zh"), ("आदित्य", "hi"), ("محمد", "ar"), ("Дмитрий", "ru")];
    let marks: Vec<Mark> = names.iter().enumerate().map(|(i, (n, l))| Mark { page: 1, x: 0.1, y: 0.1 + i as f64 * 0.12, w: 0.35, h: 0.1, language: Some(l.to_string()), ink: Ink::Signature(Signature { mark: SignatureMark::Typed(n.to_string()), name: n.to_string(), at: "2026-12-23 14:05 UTC".into(), meaning: "signed".into() }) }).collect();
    let out = overlay(&plain_pdf(&[("", HELLO)]), &marks).unwrap();
    save("names.pdf", &out);
    let t = text_of(&out);
    for n in ["山田太郎", "김민준", "王小明", "Дмитрий", "署名"] { assert!(t.contains(n), "{n}\n{t}"); }
}

#[test]
fn fields_of_a_rendered_agreement_take_values() {
    let content = serde_json::json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Signed "},{"type":"field","attrs":{"id":"s","kind":"signature","label":"Client"}}]},{"type":"field","attrs":{"id":"t","kind":"text","label":"City"}},{"type":"field","attrs":{"id":"c","kind":"checkbox","label":"I agree"}}]});
    let r = render(&Doc { title: "Deal".into(), language: "en".into(), content, ..Default::default() }, &brand()).unwrap();
    let ink = |id: &str| match id { "s" => signature(), "t" => Ink::Text("Rotterdam".into()), _ => Ink::Check(true) };
    let marks: Vec<Mark> = r.fields.iter().map(|f| Mark { page: f.page, x: f.x, y: f.y, w: f.w, h: f.h, ink: ink(&f.id), language: None }).collect();
    let out = overlay(&r.pdf, &marks).unwrap();
    save("filled.pdf", &out);
    let city = r.fields.iter().find(|f| f.id == "t").unwrap();
    let (x, y) = word_at(&out, 1, "Rotterdam").unwrap();
    assert!((x - city.x).abs() < 0.01 && y > city.y - 0.01 && y < city.y + city.h, "{x} {y} {city:?}");
    assert!(out.starts_with(&r.pdf) && tool("pdfinfo", &["-"], &out).contains("Tagged:          yes"));
}

#[test]
fn merging_keeps_every_page() {
    let a = plain_pdf(&[("", HELLO)]);
    let b = render(&Doc { title: "Second".into(), language: "en".into(), ..Default::default() }, &brand()).unwrap().pdf;
    let c = plain_pdf(&[("/Rotate 90", HELLO), ("", HELLO)]);
    for parts in [[&a[..], &b, &c], [&b, &a, &c]] {
        let m = merge(&parts).unwrap();
        save("merged.pdf", &m);
        assert_eq!(inspect(&m).unwrap().pages.iter().map(|p| p.rotation).collect::<Vec<_>>(), [0, 0, 90, 0]);
        let t = text_of(&m);
        assert!(t.contains("Second") && t.matches("Original words").count() == 3, "{t}");
        assert!(tool("pdfinfo", &["-"], &m).contains("Pages:           4"));
        overlay(&m, &[text(3, 0.1, 0.1, "Late")]).unwrap();
    }
    assert!(merge(&[]).is_err());
}

#[test]
fn form_fields_are_found() {
    let form = "<</Type/Catalog/Pages 2 0 R/OpenAction<</S/JavaScript/JS(app.alert(1))>>/AcroForm<</Fields[<</T(person)/Kids[7 0 R]>> 8 0 R]>>>>";
    let mut pdf = plain_pdf(&[("/Annots[7 0 R 8 0 R]/Rotate 90", HELLO)]);
    let s = String::from_utf8(pdf.clone()).unwrap();
    pdf = s.replace("<</Type/Catalog/Pages 2 0 R>>", form).replace("xref\n0 6", "7 0 obj\n<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/V(\\376\\377\\0Z\\0o\\0\\353)/Ff 2/Rect[0 0 59.5 84.2]>>\nendobj\n8 0 obj\n<</Subtype/Widget/FT/Btn/T(ok)/V/Yes/Rect[10 10 20 20]>>\nendobj\nxref\n0 6").into_bytes();
    let i = inspect(&pdf).unwrap();
    assert!(i.active && !i.signed && !i.encrypted);
    assert_eq!(i.fields.iter().map(|f| (f.name.as_str(), f.kind.as_str(), f.value.as_deref(), f.required, f.page)).collect::<Vec<_>>(), [("person.name", "text", Some("Zoë"), true, 1), ("ok", "checkbox", Some("Yes"), false, 1)]);
    let f = &i.fields[0];
    // Bottom left of the paper is top left once turned a quarter clockwise.
    for (a, b) in [(f.x, 0.0), (f.y, 0.0), (f.w, 0.1), (f.h, 0.1)] { assert!((a - b).abs() < 1e-6, "{f:?}"); }
}

#[test]
fn hostile_files_never_panic() {
    let small = plain_pdf(&[("/Rotate 90", HELLO)]);
    let real = render(&Doc { title: "Second".into(), language: "en".into(), ..Default::default() }, &Brand::default()).unwrap().pdf;
    for f in [&b""[..], b"%PDF-", b"hello", b"%PDF-1.7\nstartxref\n99999999999999999999\n", b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 1 0 R/Kids[1 0 R]>>endobj trailer<</Root 1 0 R>>"] { assert!(inspect(f).is_err() || !f.is_empty()); let _ = overlay(f, &[text(1, 0.1, 0.1, "x")]); }
    let deep = [b"%PDF-1.7\n1 0 obj".to_vec(), b"[".repeat(1_000_000)].concat();
    assert!(inspect(&deep).is_err());
    let loops = String::from_utf8(small.clone()).unwrap().replace("/Parent 2 0 R", "/Kids  [2 0 R]");
    assert!(inspect(loops.as_bytes()).is_err());
    let mut seed = 7u64; let mut rnd = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed as usize % n };
    for src in [&small, &real] {
        for i in 0..400 {
            let mut m = src.clone();
            if i % 3 == 0 { m.truncate(rnd(src.len())); } else { for _ in 0..1 + i % 9 { let at = rnd(m.len()); m[at] = rnd(256) as u8; } }
            let _ = inspect(&m); let _ = merge(&[&m, &small]);
            if i % 40 == 0 { let _ = overlay(&m, &[text(1, 0.1, 0.1, "x")]); }
        }
    }
    // A megabyte of zeros packed a thousandfold, claimed to be the index.
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
    for _ in 0..300 { z.write_all(&vec![0u8; 1 << 20]).unwrap(); }
    let z = z.finish().unwrap();
    let mut bomb = format!("%PDF-1.7\n1 0 obj\n<</Type/XRef/Root 1 0 R/W[1 2 1]/Filter/FlateDecode/Length {}>>\nstream\n", z.len()).into_bytes();
    bomb.extend(z); bomb.extend(b"\nendstream\nendobj\nstartxref\n9\n%%EOF");
    assert!(matches!(inspect(&bomb), Err(Error::TooLarge(_))));
}

#[test]
fn encrypted_files_are_named_as_such() {
    let s = String::from_utf8(plain_pdf(&[("", HELLO)])).unwrap().replace("/Root 1 0 R>>", "/Root 1 0 R/Encrypt<</Filter/Standard>>>>");
    assert!(inspect(s.as_bytes()).unwrap().encrypted);
    assert_eq!(overlay(s.as_bytes(), &[]), Err(Error::Encrypted));
    assert_eq!(merge(&[s.as_bytes()]), Err(Error::Encrypted));
}

#[test]
fn files_that_do_something_are_named_as_such() {
    let with = |root: &str, page: &str, more: &str| { let s = String::from_utf8(plain_pdf(&[(page, HELLO)])).unwrap(); s.replace("<</Type/Catalog/Pages 2 0 R>>", &format!("<</Type/Catalog/Pages 2 0 R{root}>>")).replace("xref\n0 6", &format!("{more}\nxref\n0 6")).into_bytes() };
    let link = |a: &str| with("", &format!("/Annots[<</Subtype/Link/Rect[0 0 9 9]/A {a}>>]"), "");
    let js = "<</S/JavaScript/JS(app.alert(1))>>";
    let bad = [link(js), link("<</S/Launch/F(calc.exe)>>"), link("<</S/SubmitForm/F(https://example.com)>>"), link("<</S/URI/URI(https://example.com)/Next[<</S/GoTo/D[0]>> <</S/JavaScript/JS(1)>>]>>"), link("<</S/URI/URI( java\\nscript:alert\\(1\\))>>"), link("<</S/URI/URI(file:///etc/passwd)>>"),
        with("", "/Annots[<</Subtype/Widget/FT/Tx/T(a)/Rect[0 0 9 9]/AA<</K<</S/JavaScript/JS(1)>>>>>>]", ""), with("", "/Annots[<</Subtype/RichMedia/Rect[0 0 9 9]>>]", ""),
        with("/AcroForm<</XFA(x)/Fields[]>>", "", ""), with(&format!("/AcroForm<</Fields[<</T(a)/FT/Tx/AA<</F{js}>>>>]>>"), "", ""), with("/Outlines<</First 8 0 R>>", "", &format!("8 0 obj\n<</Title(a)/Next 9 0 R>>\nendobj\n9 0 obj\n<</Title(b)/A{js}>>\nendobj")), with("/Names<</JavaScript<<>>>>", "", ""), with("/OpenAction 8 0 R", "", &format!("8 0 obj\n{js}\nendobj"))];
    for (i, b) in bad.iter().enumerate() { assert!(inspect(b).unwrap_or_else(|e| panic!("{i}: {e}")).active, "{i} went unnoticed"); }
    // An action that isn't there, an address, a jump, bookmarks in a circle, and a file attached to it: fine.
    let good = [link("7 0 R"), link("<</S/URI/URI(https://example.com/a?b=c)>>"), link("<</S/URI/URI(mailto:a@example.com)>>"), link("<</S/GoTo/D[4 0 R/Fit]>>"), with("/OpenAction[4 0 R/Fit]", "", ""), with("/Outlines<</First 8 0 R>>", "", "8 0 obj\n<</Title(a)/Next 8 0 R/First 8 0 R>>\nendobj"), with("/Names<</EmbeddedFiles<<>>>>", "", "")];
    for (i, b) in good.iter().enumerate() { assert!(!inspect(b).unwrap_or_else(|e| panic!("{i}: {e}")).active, "{i} is fine"); }
    assert!(!inspect(&render(&Doc { title: "Ours".into(), language: "en".into(), ..Default::default() }, &brand()).unwrap().pdf).unwrap().active);
}
