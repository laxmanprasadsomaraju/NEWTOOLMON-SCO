mod common;
use common::*;
use keystead_paper::*;
use serde_json::json;
use std::io::Read;

fn sample(layout: Layout) -> Bill {
    let col = |l: &str, end, wide| Column { label: l.into(), end, wide };
    let row = |c: &[&str], note: Option<&str>| TableRow { cells: c.iter().map(|x| x.to_string()).collect(), note: note.map(Into::into), ..Default::default() };
    let p = |t: &str| json!({"type":"paragraph","content":[{"type":"text","text":t,"marks":[{"type":"bold"}]}]});
    Bill {
        layout, language: "en".into(), size: 10.0, show_logo: true, heading: "Invoice INV-0012".into(), state: Some("Draft".into()),
        from: Party { label: "From".into(), name: "Northwind Advisory".into(), lines: vec!["Main Street 1".into(), "10115 Berlin".into()] },
        to: Party { label: "For".into(), name: "Harbour & Sons <Ltd>".into(), lines: vec!["Ada Example".into(), "Quay 4".into()] },
        facts: vec![("Date".into(), "1 Dec 2026".into()), ("Due".into(), "31 Dec 2026".into())], title: Some("Website relaunch".into()), intro: Some("Thank you.\nHere is November.".into()),
        before: json!({"type":"doc","content":[p("Before the lines"), {"type":"orderedList","content":[{"type":"listItem","content":[p("One"), {"type":"bulletList","content":[{"type":"listItem","content":[p("Inner")]}]}]}]}]}),
        after: json!({"type":"doc","content":[{"type":"table","content":[{"type":"tableRow","content":[{"type":"tableHeader","attrs":{"rowspan":2},"content":[p("A")]},{"type":"tableHeader","content":[p("B")]}]},{"type":"tableRow","content":[{"type":"tableCell","content":[p("C")]}]}]}]}),
        lines: Table { title: None, columns: vec![col("Description", false, true), col("Hours", true, false), col("Amount", true, false)], rows: vec![TableRow { section: true, cells: vec!["Design".into(), "".into(), "€1,200.00".into()], ..Default::default() }, row(&["Workshops", "10", "€1,000.00"], Some("1 to 12 November")), row(&["Travel", "", "€200.00"], None)] },
        sums: vec![Sum { label: "Subtotal".into(), value: "€1,200.00".into(), strong: false }, Sum { label: "Total".into(), value: "€1,200.00".into(), strong: true }],
        notes: vec![("Payment details".into(), "IBAN DE00\nBIC XX".into())], annexes: vec![Table { title: Some("Hours".into()), columns: vec![col("Date", false, false), col("Work", false, true), col("Hours", true, false)], rows: vec![row(&["3 Nov", "Kick-off", "2"], None)] }],
        ..Default::default()
    }
}
#[test]
fn every_layout_shows_everything() {
    for l in [Layout::Classic, Layout::Modern, Layout::Compact, Layout::Letter] {
        let pdf = bill(&sample(l), &brand()).unwrap(); save(&format!("bill-{l:?}.pdf"), &pdf); let t = text_of(&pdf);
        for w in ["Invoice INV-0012", "Draft", "Northwind Advisory", "Harbour & Sons <Ltd>", "31 Dec 2026", "Website relaunch", "Before the lines", "Inner", "Workshops", "1 to 12 November", "€1,200.00", "IBAN DE00", "Kick-off"] { assert!(t.contains(w), "{w} is missing from {l:?}: {t}"); }
        assert_eq!(bill(&sample(l), &brand()).unwrap(), pdf);
    }
}
#[test]
fn word_and_web_say_the_same_and_escape() {
    let b = sample(Layout::Modern); let html = bill_html(&b, &brand()).unwrap(); save("bill.html", html.as_bytes());
    assert!(html.contains("Harbour &amp; Sons &lt;Ltd&gt;") && !html.contains("<Ltd>") && !html.contains("<script"));
    let word = bill_word(&b, &brand()).unwrap(); save("bill.docx", &word);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(word)).unwrap(); let mut xml = String::new(); z.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    for w in ["Invoice INV-0012", "Harbour &amp; Sons &lt;Ltd&gt;", "Workshops", "€1,200.00", "IBAN DE00", "Kick-off"] { assert!(xml.contains(w), "{w}"); assert!(html.contains(w), "{w}"); }
}
#[test]
fn right_to_left_and_uneven_rows() {
    let mut b = sample(Layout::Classic); b.language = "ar".into(); assert!(bill(&b, &brand()).is_ok() && bill_html(&b, &brand()).unwrap().contains("dir=\"rtl\""));
    b.lines.rows[1].cells.pop(); assert!(matches!(bill(&b, &brand()), Err(Error::Render(_))));
}

#[test]
fn a_code_to_scan_stands_in_every_file() {
    let mut b = sample(Layout::Classic); let plain = bill(&b, &brand()).unwrap().len(); let png = code_png("BCD\n002\n1\nSCT\n\nHarbour\nBE68539007547034\nEUR1.00\n\n\nINV-1").unwrap(); save("code.png", &png); assert!(code_png(&"x".repeat(400)).is_err()); b.code = Some(("Scan <to> pay".into(), png));
    let pdf = bill(&b, &brand()).unwrap(); save("bill-code.pdf", &pdf); assert!(text_of(&pdf).contains("Scan <to> pay") && pdf.len() > plain);
    let html = bill_html(&b, &brand()).unwrap(); assert!(html.contains("data:image/png;base64,") && html.contains("Scan &lt;to&gt; pay") && !html.contains("<to>"));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bill_word(&b, &brand()).unwrap())).unwrap(); assert!(z.file_names().any(|n| n.is_ok_and(|n| n.starts_with("word/media/")))); let mut xml = String::new(); z.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap(); assert!(xml.contains("Scan &lt;to&gt; pay") && xml.contains("<w:drawing"));
}
