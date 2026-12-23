mod common;
use common::*;
use keystead_paper::*;
use serde_json::json;

fn doc(content: serde_json::Value) -> Doc { Doc { title: "Website agreement".into(), language: "en".into(), content, ..Default::default() } }
fn p(t: &str) -> serde_json::Value { json!({"type":"paragraph","content":[{"type":"text","text":t}]}) }

#[test]
fn names_print_in_every_script() {
    let names = ["Zoë Łukasiewicz", "Nguyễn Thị Ánh", "山田太郎 さん", "髙﨑 葵", "김민준", "王小明", "陳俊傑", "आदित्य शर्मा", "محمد الأحمد", "דוד כהן", "สมชาย ใจดี", "সুমাইয়া", "தமிழரசன்", "Ελένη", "Дмитрий"];
    let d = doc(json!({"type":"doc","content": names.iter().map(|n| p(n)).collect::<Vec<_>>()}));
    let r = render(&d, &brand()).unwrap();
    save("scripts.pdf", &r.pdf);
    let t = text_of(&r.pdf);
    for n in ["Zoë Łukasiewicz", "Nguyễn Thị Ánh", "山田太郎", "髙﨑", "김민준", "王小明", "陳俊傑", "Ελένη", "Дмитрий"] { assert!(t.contains(n), "{n} is missing from\n{t}"); }
    assert_eq!(missing_glyphs(&names.concat()), Vec::<char>::new());
    assert_eq!(missing_glyphs("a\u{13000}"), ['\u{13000}']);
}

#[test]
fn a_whole_agreement() {
    let cell = |k: &str, t: &str| json!({"type":k,"content":[p(t)]});
    let d = Doc {
        subtitle: Some("Proposal · KS-0042".into()), watermark: Some("Draft".into()),
        quote: Some(Quote { currency: "EUR".into(), lines: vec![
            QuoteLine { section: Some("Build".into()), name: "Design".into(), description: Some("Wireframes and visual design".into()), quantity: Some("3".into()), unit: Some("days".into()), unit_price: Some("800.00".into()), tax: Some("21%".into()), amount: "2,400.00".into(), ..Default::default() },
            QuoteLine { section: Some("Build".into()), name: "Hosting".into(), amount: "300.00".into(), optional: true, ..Default::default() },
        ], subtotal: Some("2,400.00".into()), tax: Some("504.00".into()), total: "2,904.00".into(), notes: Some("Valid for 30 days".into()), ..Default::default() }),
        ..doc(json!({"type":"doc","content":[
            {"type":"heading","attrs":{"level":1},"content":[{"type":"text","text":"Scope"}]},
            {"type":"paragraph","content":[{"type":"text","text":"Bold","marks":[{"type":"bold"}]},{"type":"text","text":" and "},{"type":"text","text":"a link","marks":[{"type":"link","attrs":{"href":"https://example.com"}}]},{"type":"text","text":" with "},{"type":"text","text":"code()","marks":[{"type":"code"}]}, {"type":"mention","attrs":{"label":"Ada"}}]},
            {"type":"bulletList","content":[{"type":"listItem","content":[p("One"),{"type":"orderedList","attrs":{"start":3},"content":[{"type":"listItem","content":[p("Three")]}]}]},{"type":"listItem","content":[p("Two")]}]},
            {"type":"taskList","content":[{"type":"taskItem","attrs":{"checked":true},"content":[p("Done")]},{"type":"taskItem","content":[p("Open")]}]},
            {"type":"blockquote","content":[p("Quoted")]}, {"type":"callout","attrs":{"variant":"warning"},"content":[p("Careful")]},
            {"type":"codeBlock","content":[{"type":"text","text":"let x = 1;\nlet y = 2;"}]}, {"type":"horizontalRule"},
            {"type":"table","content":[{"type":"tableRow","content":[cell("tableHeader","Phase"),cell("tableHeader","Weeks")]},{"type":"tableRow","content":[{"type":"tableCell","attrs":{"colspan":3,"rowspan":7},"content":[p("Wide")]}]},{"type":"tableRow","content":[cell("tableCell","x")]}]},
            {"type":"quoteTable"}, {"type":"pageBreak"},
            {"type":"image","attrs":{"src":"https://a.test/x.png","alt":"Office"}},
            p("يوافق الطرفان على الشروط في هذه الصفحة."),
            {"type":"paragraph","content":[{"type":"text","text":"Signed by "},{"type":"field","attrs":{"id":"s1","kind":"signature","label":"Signature of the client"}},{"type":"text","text":" on "},{"type":"field","attrs":{"id":"d1","kind":"date","label":"Date"}}]},
            {"type":"field","attrs":{"id":"c1","kind":"checkbox","label":"Yes"}}, {"type":"field","attrs":{"id":"l1","kind":"long_text","label":"Remarks"}}
        ]}))
    };
    let r = render(&d, &brand()).unwrap();
    save("agreement.pdf", &r.pdf);
    let t = text_of(&r.pdf);
    for x in ["Website agreement", "KS-0042", "Scope", "@Ada", "Wireframes", "2,904.00 EUR", "Hosting (optional, not chosen)", "Page 2 of 2", "Office", "Remarks"] { assert!(t.contains(x), "{x} missing from\n{t}"); }
    assert_eq!(r.fields.iter().map(|f| (f.id.as_str(), f.page)).collect::<Vec<_>>(), [("s1", 2), ("d1", 2), ("c1", 2), ("l1", 2)]);
    for f in &r.fields { assert!(f.x > 0.0 && f.x + f.w <= 1.0 && f.y > 0.0 && f.y + f.h <= 1.0 && f.w > 0.01 && f.h > 0.01, "{f:?}"); }
    assert!(tool("pdfinfo", &["-"], &r.pdf).contains("Tagged:          yes"), "tagged for screen readers");
    assert_eq!(render(&d, &brand()).unwrap().pdf, r.pdf, "same input, same bytes");
}

#[test]
fn text_is_never_code() {
    let evil = r##"#read("/etc/passwd") #import "@preview/x:1.0.0" $x$ *b* _i_ `c` #{panic()} "] ) #sys.version \u{41} <l> @r = H"##;
    let mut d = doc(json!({"type":"doc","content":[p(evil),{"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":evil}]},{"type":"codeBlock","content":[{"type":"text","text":evil}]},
        {"type":"field","attrs":{"id":evil,"kind":evil,"label":evil}},{"type":"image","attrs":{"src":"/etc/passwd","alt":evil}},
        {"type":"paragraph","content":[{"type":"text","text":"c","marks":[{"type":"textStyle","attrs":{"color":evil}},{"type":"link","attrs":{"href":"javascript:alert(1)"}}]}]}]}));
    d.title = evil.into(); d.language = evil.into(); d.footer = Some(evil.into());
    let r = render(&d, &Brand { name: evil.into(), color: Some(evil.into()), logo: None }).unwrap();
    let t = text_of(&r.pdf);
    assert!(t.contains("#read(\"/etc/passwd\")") && !t.contains("root:"), "{t}");
    assert!(!String::from_utf8_lossy(&r.pdf).contains("javascript"));
}

#[test]
fn extremes_are_refused_or_survive() {
    let mut deep = p("x"); for _ in 0..22 { deep = json!({"type":"bulletList","content":[{"type":"listItem","content":[deep]}]}); }
    assert!(matches!(render(&doc(json!({"type":"doc","content":[deep]})), &brand()), Err(Error::Input(_))));
    let mut nested = p("inside"); for _ in 0..5 { nested = json!({"type":"bulletList","content":[{"type":"listItem","content":[nested]}]}); }
    assert!(text_of(&render(&doc(json!({"type":"doc","content":[nested]})), &brand()).unwrap().pdf).contains("inside"));
    let mut quotes = p("inside"); for _ in 0..9 { quotes = json!({"type":"blockquote","content":[quotes]}); }
    render(&doc(json!({"type":"doc","content":[quotes]})), &brand()).unwrap();
    assert!(matches!(render(&doc(json!({"type":"doc","content":[{"type":"iframe"}]})), &brand()), Err(Error::Input(_))));
    render(&doc(json!(null)), &Brand::default()).unwrap();
    assert!(image_info(b"\x89PNG\r\n\x1a\nnope").is_err());
    assert_eq!(image_info(&png(8, 4)).unwrap(), (8, 4));
    assert!(image_info(&png(8, 4)[..40]).is_err());
}

#[test]
fn certificates_in_other_languages() {
    let at = chrono::DateTime::from_timestamp(1_798_000_000, 0).unwrap();
    for (lang, word) in [("en", "Record of signing"), ("ja", "署名記録"), ("ar", ""), ("de-AT", "Signaturprotokoll"), ("hi", ""), ("xx", "Record of signing")] {
        let c = Certificate { language: lang.into(), title: "Website agreement".into(), number: "KS-0042".into(), agreement_id: "0192f0c1-7a".into(), completed_at: Some(at), content_hash: "ab".repeat(32), evidence_hash: "cd".repeat(32), level: "simple".into(),
            people: vec![Person { name: "山田太郎".into(), email: Some("taro@example.com".into()), role: "signer".into(), meaning: Some("approved".into()), auth: "email_code".into(), signed_at: Some(at), mark: Some(SignatureMark::Typed("Taro Yamada".into())), ..Default::default() },
                Person { name: "محمد الأحمد".into(), role: "viewer".into(), auth: "link".into(), mark: Some(SignatureMark::Image(png(80, 30))), ..Default::default() }],
            events: (0..60).map(|i| keystead_paper::Event { at, text: format!("Event {i}"), hash: "ef".repeat(32) }).collect(), notes: vec!["Checked".into()], ..Default::default() };
        let pdf = certificate(&c, &brand()).unwrap();
        save(&format!("certificate-{lang}.pdf"), &pdf);
        let t = text_of(&pdf);
        assert!(t.contains(word) && t.contains("KS-0042") && t.contains("山田太郎") && t.contains("Event 59"), "{lang}\n{t}");
        assert!(matches!(certificate(&Certificate { level: "qualified".into(), ..c }, &brand()), Err(Error::Input(_))), "no level without a provider");
    }
    let labels: serde_json::Value = serde_json::from_str(include_str!("../data/labels.json")).unwrap();
    for (k, v) in labels.as_object().unwrap() { for l in ["en","de","fr","es","it","nl","pl","pt","hi","ja","ko","zh","id","ar"] { let t = v[l].as_str().unwrap(); assert!(!t.is_empty() && missing_glyphs(t).is_empty(), "{k} {l}"); for x in ["{n}", "{m}", "{provider}"] { assert_eq!(t.contains(x), v["en"].as_str().unwrap().contains(x), "{k} {l}"); } } }
}
