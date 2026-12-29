// The only markup there is. Everything people wrote arrives as data in `sys.inputs`, so none of it is ever read as code.
#let d = sys.inputs.data
#let files = sys.inputs.files
#let words = d.words
#let accent = rgb(d.accent)
#let ink = rgb("#1c1f26")
#let muted = rgb("#5b6270")
#let line-color = rgb("#d5d9e0")
#let get(x, k, default: none) = x.at(k, default: default)

#set document(title: d.title, date: none)
#set text(font: d.families, size: 10.5pt, fill: ink, lang: d.lang, region: d.region)
#set par(leading: 0.72em, spacing: 1.05em)

#let eval-align = (left: left, center: center, right: right, justify: start, start: start)
#let picture(key, ..args) = image(files.at(key), ..args)
#let speak(x, body) = {
  if get(x, "lang") == none { body } else { text(lang: x.lang, region: get(x, "region"), dir: if x.rtl { rtl } else { ltr }, body) }
}

// --- Rich content -------------------------------------------------------------------------------------------------------
#let sizes = (signature: (190pt, 58pt), initials: (80pt, 40pt), stamp: (120pt, 70pt), image: (160pt, 90pt), checkbox: (12pt, 12pt), radio: (12pt, 12pt), date: (110pt, 18pt), number: (90pt, 18pt), phone: (130pt, 18pt), long_text: (100%, 60pt), multi_select: (100%, 36pt))
// An empty place. Its label sits under the line so a value put here later never covers it.
#let field(n) = {
  let (w, h) = sizes.at(n.kind, default: (170pt, 18pt))
  let small = n.kind in ("checkbox", "radio")
  box(width: w, baseline: if small { 1.5pt } else { 4pt }, layout(size => stack(spacing: 3pt,
    box(width: size.width, height: h, radius: 2pt, fill: accent.lighten(94%), stroke: if small { 0.7pt + muted } else { (bottom: 0.7pt + muted) },
      place(top + left, metadata((field: n.id, w: size.width, h: h)))),
    if not small and n.label != "" { box(width: size.width, text(size: 7pt, fill: muted, n.label)) },
  )))
  if small and n.label != "" { std.h(5pt); n.label }
}
#let run(n) = {
  let body = n.s
  if get(n, "code") != none { body = box(fill: luma(243), outset: (y: 2.5pt), inset: (x: 2.5pt), radius: 2pt, text(font: ("Noto Sans Mono", ..d.families), size: 0.9em, body)) }
  if get(n, "b") != none { body = strong(body) }
  if get(n, "i") != none { body = emph(body) }
  if get(n, "u") != none { body = underline(body) }
  if get(n, "x") != none { body = strike(body) }
  if get(n, "sub") != none { body = sub(body) }
  if get(n, "sup") != none { body = super(body) }
  if get(n, "hl") != none { body = highlight(fill: rgb(n.hl), body) }
  if get(n, "color") != none { body = text(fill: rgb(n.color), body) }
  if get(n, "href") != none { body = link(n.href, text(fill: accent, underline(body))) }
  body
}
#let pic(n) = {
  if n.key == none { text(fill: muted, style: "italic", n.alt) }
  else { layout(size => { let w = calc.min(n.w * 0.75pt, size.width); picture(n.key, width: w, alt: n.alt) }) }
}
#let inline(ns) = for n in ns {
  if n.t == "text" { run(n) }
  else if n.t == "br" { linebreak() }
  else if n.t == "field" { field(n) }
  else if n.t == "image" { box(pic(n)) }
}
#let check(on, size: 9pt) = box(width: size, height: size, radius: 1.5pt, stroke: 0.8pt + ink, baseline: 1pt,
  if on { place(center + horizon, curve(stroke: 1.3pt + ink, curve.move((0pt, size * .3)), curve.line((size * .25, size * .55)), curve.line((size * .65, 0pt)))) })
#let quote-table(q) = {
  let has(k) = q.lines.any(l => get(l, k) != none and l.at(k) != "")
  let cols = (("item", left),)
  if has("quantity") { cols.push(("quantity", right)) }
  if has("unit_price") { cols.push(("unit_price", right)) }
  if has("discount") { cols.push(("discount", right)) }
  if has("tax") { cols.push(("tax", right)) }
  cols.push(("amount", right))
  let cells = ()
  let section = none
  for l in q.lines {
    if get(l, "section") != none and l.section != section { section = l.section; cells.push(table.cell(colspan: cols.len(), inset: (x: 6pt, top: 10pt, bottom: 5pt), strong(section))) }
    let off = l.optional and not l.selected
    let tone = if off { muted } else { ink }
    for (k, _) in cols {
      cells.push(text(fill: tone, if k == "item" {
        strong(l.name)
        if l.optional { text(size: 8pt, fill: muted, " (" + words.optional + ", " + (if l.selected { words.chosen } else { words.not_chosen }) + ")") }
        if get(l, "description") != none { linebreak(); text(size: 9pt, fill: muted, l.description) }
      } else if k == "quantity" { (get(l, "quantity", default: ""), get(l, "unit")).filter(x => x != none).join(" ") }
      else { let v = get(l, k); if v == none { "" } else { v } }))
    }
  }
  block(width: 100%, above: 1.2em, below: 1.2em, {
    table(columns: (1fr,) + (auto,) * (cols.len() - 1), align: (x, _) => { if x == 0 { start } else { end } }, stroke: (_, y) => (bottom: if y == 0 { 0.9pt + accent } else { 0.5pt + line-color }), inset: (x: 6pt, y: 7pt),
      table.header(..cols.map(((k, _)) => text(size: 8.5pt, fill: muted, weight: "bold", words.at(k)))), ..cells)
    let sums = ("subtotal", "discount", "tax").filter(k => get(q, k) != none).map(k => (text(fill: muted, words.at(k)), q.at(k)))
    align(end, block(breakable: false, grid(columns: (auto, auto), align: (start, end), column-gutter: 28pt, row-gutter: 8pt, inset: (right: 6pt),
      ..sums.flatten(), text(size: 12pt, weight: "bold", words.total), text(size: 12pt, weight: "bold", fill: accent, q.total + " " + q.currency))))
    if get(q, "notes") != none { text(size: 9pt, fill: muted, q.notes) }
  })
}
// Two columns rather than a left border, so it moves to the right side in Arabic and Hebrew.
#let bar(color, fill, body) = block(width: 100%, grid(columns: (3pt, 1fr), grid.cell(fill: color, []), grid.cell(fill: fill, inset: 9pt, body)))
#let tones = (info: rgb("#2563eb"), success: rgb("#15803d"), warning: rgb("#b45309"), danger: rgb("#b91c1c"))
#let blocks(ns) = for n in ns {
  let t = n.t
  if t in ("text", "br") { inline((n,)) }
  else if t == "field" { block(field(n)) }
  else if t == "p" {
    let body = if n.c.len() == 0 { sym.zws } else { inline(n.c) }
    let body = if get(n, "align") != none { align(eval-align.at(n.align), body) } else { body }
    speak(n, par(body))
  }
  else if t == "h" { speak(n, heading(level: n.level, inline(n.c))) }
  else if t == "ul" { list(..n.c.map(i => blocks(i.c))) }
  else if t == "ol" { enum(start: n.start, ..n.c.map(i => blocks(i.c))) }
  else if t == "todo" { for i in n.c { block(above: .6em, below: .6em, grid(columns: (auto, 1fr), column-gutter: 7pt, check(i.on), blocks(i.c))) } }
  else if t == "quote" { bar(line-color, none, blocks(n.c)) }
  else if t == "note" { let c = tones.at(n.tone, default: accent); bar(c, c.lighten(92%), blocks(n.c)) }
  else if t == "code" { block(width: 100%, radius: 4pt, inset: 10pt, fill: luma(245), text(font: ("Noto Sans Mono", ..d.families), size: 9pt, dir: ltr, n.s.split("\n").join(linebreak()))) }
  else if t == "hr" { line(length: 100%, stroke: 0.7pt + line-color) }
  else if t == "image" { align(eval-align.at(n.align), pic(n)) }
  else if t == "break" { pagebreak(weak: true) }
  else if t == "table" {
    let cell(c) = table.cell(colspan: c.cols, rowspan: c.rows, fill: if c.head { accent.lighten(92%) }, { if c.head { strong(blocks(c.c)) } else { blocks(c.c) } })
    let args = (columns: n.widths.map(w => if w == 0 { 1fr } else { w * 1fr }), stroke: 0.5pt + line-color, inset: 6pt)
    if n.head { table(..args, table.header(..n.rows.at(0).map(cell)), ..n.rows.slice(1).flatten().map(cell)) } else { table(..args, ..n.rows.flatten().map(cell)) }
  }
  else if t == "quoteTable" { quote-table(d.quote) }
}

// --- What people signed -------------------------------------------------------------------------------------------------
// The largest size that fits, so a long name is never cut off.
#let fit(body, w, h, from, to: 4pt, wrap: false) = context {
  let size = from
  let room(s) = { let m = if wrap { measure(width: w, text(size: s, body)) } else { measure(text(size: s, body)) }; m.width <= w and m.height <= h }
  while size > to and not room(size) { size -= 0.5pt }
  text(size: size, body)
}
#let sign-mark(m, w, h) = {
  if m.kind == "image" { picture(m.key, width: w, height: h, fit: "contain", alt: m.alt) }
  else { set text(font: ("Caveat", ..d.families), fill: rgb("#14213d"), top-edge: "ascender", bottom-edge: "descender"); fit(m.text, w, h, 34pt) }
}
#let put(m) = {
  let (w, h) = (m.w * 1pt, m.h * 1pt)
  let body = if m.kind == "text" {
    set par(leading: 0.45em)
    // One line if that stays readable, otherwise wrapped and smaller.
    set text(top-edge: "ascender", bottom-edge: "descender")
    align(start + if m.tall { top } else { horizon }, context {
      let one = measure(text(size: 7pt, m.text))
      if one.width <= w - 2pt and one.height <= h { fit(m.text, w - 2pt, h, 11pt, to: 7pt) } else { fit(m.text, w - 2pt, h, 11pt, wrap: true) }
    })
  } else if m.kind == "check" { if m.on { let s = calc.min(w, h); align(center + horizon, box(width: s * .7, height: s * .6, curve(stroke: s * .11 + ink, curve.move((0pt, s * .3)), curve.line((s * .25, s * .55)), curve.line((s * .7, 0pt))))) } }
  else if m.kind == "image" { picture(m.key, width: w, height: h, fit: "contain") }
  else if m.kind == "signature" {
    set par(leading: 0.35em, spacing: 0.35em)
    set text(top-edge: "ascender", bottom-edge: "descender")
    let foot = calc.max(9pt, calc.min(h * 0.42, 22pt))
    stack(
      align(start + bottom, box(width: w, height: h - foot, sign-mark(m.mark, w, h - foot))),
      box(width: w, height: foot, stroke: (top: 0.5pt + muted), inset: (top: 1pt), fit([#strong(m.name) #linebreak() #text(fill: muted, m.meaning + " · " + m.at)], w, foot - 1pt, 7.5pt, to: 3pt)),
    )
  }
  let body = speak(m, body)
  place(top + left, dx: m.x * 1pt, dy: m.y * 1pt, box(width: w, height: h, body))
}

// --- Pages --------------------------------------------------------------------------------------------------------------
#let logo(h) = if d.logo != none { picture("logo", height: h, alt: d.brand) }
#let sheet(body) = {
  set page(paper: d.paper, margin: (x: 22mm, top: 20mm, bottom: 22mm),
    background: if d.watermark != none { rotate(-35deg, text(size: 70pt, weight: "bold", fill: luma(120).transparentize(82%), d.watermark)) },
    footer: context { set text(size: 8pt, fill: muted); grid(columns: (1fr, auto), column-gutter: 12pt, d.footer, words.page.replace("{n}", str(counter(page).get().first())).replace("{m}", str(counter(page).final().first()))) })
  show heading: set text(weight: "bold")
  show heading.where(level: 1): it => block(above: 1.5em, below: .7em, text(size: 16pt, it.body))
  show heading.where(level: 2): it => block(above: 1.4em, below: .65em, text(size: 13pt, it.body))
  show heading.where(level: 3): it => block(above: 1.3em, below: .6em, text(size: 11.5pt, it.body))
  body
}
#let letterhead() = {
  grid(columns: (1fr, auto), align: horizon, text(size: 11pt, weight: "bold", fill: accent, d.brand), logo(34pt))
  v(4pt); line(length: 100%, stroke: 1.2pt + accent); v(14pt)
}
#let agreement() = sheet({
  letterhead()
  if d.subtitle != none { block(below: 11pt, text(size: 9.5pt, fill: muted, d.subtitle)) }
  block(below: 18pt, title(text(size: 22pt, weight: "bold", d.title)))
  blocks(d.content)
})
#let mono(s) = text(font: ("Noto Sans Mono", ..d.families), size: 7.5pt, s.clusters().join(sym.zws))
#let facts(rows) = grid(columns: (auto, 1fr), column-gutter: 14pt, row-gutter: 7pt, ..rows.map(r => (text(size: 8.5pt, fill: muted, r.at(0)), if r.at(2) { mono(r.at(1)) } else { text(size: 9.5pt, r.at(1)) })).flatten())
#let evidence() = sheet({
  letterhead()
  block(below: 13pt, title(text(size: 20pt, weight: "bold", words.certificate)))
  block(below: 16pt, text(fill: muted, words.intro))
  facts(d.facts)
  heading(level: 1, words.people)
  for p in d.people { block(width: 100%, breakable: false, above: 8pt, below: 8pt, inset: 11pt, radius: 4pt, stroke: 0.6pt + line-color, {
    grid(columns: (1fr, auto), column-gutter: 10pt, text(size: 11.5pt, weight: "bold", p.name), if p.mark != none { sign-mark(p.mark, 120pt, 34pt) })
    v(5pt)
    facts(p.facts)
    if p.proves != none { v(4pt); text(size: 8.5pt, fill: muted, p.proves) }
  }) }
  heading(level: 1, words.events)
  table(columns: (auto, 1fr, auto), stroke: (_, _) => (bottom: 0.4pt + line-color), inset: (x: 4pt, y: 5pt), ..d.events.map(e => (text(size: 8.5pt, fill: muted, e.at), text(size: 9pt, e.text), mono(e.hash))).flatten())
  if d.notes.len() > 0 { heading(level: 1, words.notes); list(..d.notes) }
  v(8pt)
  text(size: 8.5pt, fill: muted, words.limits)
})
#let overlay() = for p in d.pages {
  page(width: p.w * 1pt, height: p.h * 1pt, margin: 0pt, fill: none, { for m in p.marks { put(m) } })
}

// --- Invoices and quotes ------------------------------------------------------------------------------------------------
#let plain-lines(s) = s.split("\n").join(linebreak())
#let party(p, tone: muted) = {
  if p.label != "" { text(size: .85em, fill: muted, p.label); linebreak() }
  text(size: 1.08em, weight: "bold", p.name)
  for l in p.lines { linebreak(); text(fill: tone, l) }
}
#let bill-table(t, look) = {
  let n = t.columns.len()
  let cells = ()
  for r in t.rows {
    let tone = if r.muted { muted } else { ink }
    if r.section {
      let pad = (x: 6pt, top: 10pt, bottom: 5pt)
      cells.push(table.cell(colspan: n - 1, inset: pad, strong(r.cells.first())))
      cells.push(table.cell(inset: pad, strong(r.cells.last())))
    } else {
      for (i, c) in r.cells.enumerate() { cells.push(text(fill: tone, { if i == 0 and r.note != none { strong(plain-lines(c)) } else { plain-lines(c) }; if i == 0 and r.note != none { linebreak(); text(size: .88em, fill: muted, plain-lines(r.note)) } })) }
    }
  }
  let filled = look == "modern"
  table(
    columns: t.columns.map(c => if c.wide { 1fr } else { auto }),
    align: (x, _) => if t.columns.at(x).end { end } else { start },
    inset: if look == "compact" { (x: 5pt, y: 4pt) } else { (x: 6pt, y: 7pt) },
    fill: (_, y) => if filled and y == 0 { accent } else if look == "compact" and y > 0 and calc.even(y) { luma(247) },
    stroke: (_, y) => if look == "compact" { if y == 0 { (bottom: 0.7pt + ink) } } else { (bottom: if y == 0 { (if look == "letter" { 0.7pt } else { 1.1pt }) + (if look == "letter" { ink } else { accent }) } else { 0.5pt + line-color }) },
    table.header(..t.columns.map(c => text(size: .88em, weight: "bold", fill: if filled { white } else { muted }, c.label))),
    ..cells)
}
#let bill() = {
  let b = d.bill
  let look = b.layout
  set text(size: b.size * 1pt)
  let title-tone = if look == "letter" { ink } else { accent }
  let mark = if b.show_logo { logo(if look == "compact" { 26pt } else { 40pt }) }
  let facts = grid(columns: (auto, auto), align: (start, end), column-gutter: 14pt, row-gutter: 6pt, ..b.facts.map(f => (text(fill: muted, f.at(0)), f.at(1))).flatten())
  let state = if b.state != none { text(weight: "bold", fill: rgb("#8a6a00"), b.state) }
  sheet({
    if look == "modern" {
      block(width: 100%, fill: accent, radius: 4pt, inset: 16pt, grid(columns: (1fr, auto), align: (start + horizon, end + horizon), column-gutter: 16pt,
        { set text(fill: white); title(text(size: 1.7em, weight: "bold", b.heading)); if b.state != none { v(4pt); b.state } },
        if mark != none { box(fill: white, radius: 3pt, inset: 6pt, mark) } else { text(fill: white, weight: "bold", size: 1.2em, d.brand) }))
      v(12pt)
      grid(columns: (1fr, 1fr, auto), column-gutter: 18pt, party(b.to), party(b.from), block(fill: accent.lighten(93%), radius: 4pt, inset: 10pt, facts))
    } else if look == "letter" {
      grid(columns: (1fr, auto), align: (start + bottom, end), column-gutter: 16pt, text(size: .8em, fill: muted, ((b.from.name,) + b.from.lines).join(" · ")), mark)
      v(16pt)
      // Tall enough that the address shows through the window of an envelope and what follows never moves.
      grid(columns: (1fr, auto), column-gutter: 16pt, block(height: auto, party((label: "", name: b.to.name, lines: b.to.lines), tone: ink)), facts)
      v(26pt)
      title(text(size: 1.5em, weight: "bold", b.heading)); state
    } else {
      let small = look == "compact"
      grid(columns: (1fr, auto), align: (start, end), column-gutter: 16pt,
        { if mark != none { mark; v(4pt) }; party(b.from) },
        { title(text(size: if small { 1.5em } else { 2.1em }, weight: "bold", fill: title-tone, b.heading)); if state != none { v(3pt); state }; v(6pt); facts })
      v(if small { 8pt } else { 20pt })
      party(b.to)
    }
    v(if look == "compact" { 6pt } else { 12pt })
    if b.title != none { block(below: .7em, text(size: 1.3em, weight: "bold", b.title)) }
    if b.intro != none { par(plain-lines(b.intro)) }
    blocks(b.before)
    block(width: 100%, above: 1.2em, below: 1em, bill-table(b.lines, look))
    align(end, block(breakable: false, width: 48%, grid(columns: (1fr, auto), align: (start, end), column-gutter: 0pt, inset: (x, _) => (left: if x == 0 { 6pt } else { 14pt }, right: 6pt, y: 4pt),
      stroke: (_, y) => if b.sums.at(y).strong { (top: 1pt + title-tone) },
      ..b.sums.map(s => if s.strong { (text(size: 1.15em, weight: "bold", s.label), text(size: 1.15em, weight: "bold", fill: title-tone, s.value)) } else { (text(fill: muted, s.label), s.value) }).flatten())))
    blocks(b.after)
    if b.code != none { block(above: 1.4em, below: 0pt, breakable: false, grid(columns: (auto, 1fr), column-gutter: 8pt, align: horizon, picture(b.code.key, width: 30mm, alt: b.code.text), text(fill: muted, b.code.text))) }
    for n in b.notes { block(above: 1.4em, below: 0pt, breakable: false, { strong(n.at(0)); linebreak(); text(fill: muted, plain-lines(n.at(1))) }) }
    for a in b.annexes { pagebreak(weak: true); if a.title != none { heading(level: 1, a.title) }; bill-table(a, look) }
  })
}

// A dashboard or report: rows of cards that never break, and tables that may.
#let data-table(t, size) = table(
  columns: t.columns.map(c => if c.wide { 1fr } else { auto }), align: (x, _) => (if t.columns.at(x).end { end } else { start }) + horizon,
  inset: (x: size * .55, y: size * .48), stroke: (_, y) => (bottom: if y == 0 { 0.8pt + rgb("#9a9fa8") } else { 0.4pt + line-color }),
  table.header(..t.columns.map(c => text(size: size * .92, fill: muted, weight: "bold", c.label))),
  ..t.rows.enumerate().map(((i, r)) => { let k = t.kinds.at(i); r.enumerate().map(((x, c)) => {
    let body = text(size: size, weight: if k == 1 { "bold" } else { "regular" }, c.s)
    table.cell(fill: if c.fill != none { rgb(c.fill) } else if k == 1 { luma(246) }, if c.fill != none { text(fill: rgb(c.ink), body) } else if k == 2 and x == 0 { pad(left: size, text(fill: muted, body)) } else { body }) }) }).flatten(),
  ..if t.foot != none { t.foot.map(c => table.cell(stroke: (top: 0.8pt + rgb("#9a9fa8"), bottom: none), text(size: size, weight: "bold", c))) })
#let said(notes, size: 7pt) = for n in notes { block(above: 3pt, below: 0pt, text(size: size, fill: muted, n)) }
#let titled(c, size: 9.5pt) = {
  if c.title != "" { block(above: 0pt, below: if c.subtitle != "" { 3pt } else { 6pt }, align(if c.center { center } else { start }, text(size: size, weight: "bold", c.title))) }
  if c.subtitle != "" { block(above: 0pt, below: 6pt, align(if c.center { center } else { start }, text(size: 8pt, fill: muted, c.subtitle))) }
}
#let card(c) = block(width: 100%, height: 100%, radius: if c.frame { 4pt } else { 0pt }, stroke: if c.frame { 0.6pt + line-color }, inset: 8pt, clip: true, {
  titled(c)
  if c.svg != none { image(files.at(c.svg), width: c.w * 1pt - 16pt, format: "svg", alt: c.alt) }
  if c.words != none { set text(size: 9pt); blocks(c.words) }
  if c.table != none { data-table(c.table, c.table.size * 1pt) }
  if c.big != "" { v(1fr); text(size: 22pt, weight: "bold", c.big); v(2fr) }
  said(c.said)
})
#let dashboard() = {
  let r = d.report
  set page(paper: d.paper, flipped: r.landscape, margin: (x: 36pt, top: 34pt, bottom: 40pt), footer: context text(size: 7.5pt, fill: muted, grid(columns: (1fr, auto), d.footer, str(counter(page).get().first()) + " / " + str(counter(page).final().first()))))
  set par(spacing: .8em)
  grid(columns: (1fr, auto), column-gutter: 16pt, align: (start, end), {
      show heading: x => block(below: 10pt, text(size: 17pt, weight: "bold", x.body)); heading(level: 1, d.title)
      if r.subtitle != "" { block(above: 0pt, below: 5pt, text(size: 9pt, fill: muted, r.subtitle)) }
      text(size: 8.5pt, fill: muted, r.facts.join("  ·  ")) },
    if d.logo != none { picture("logo", height: 24pt) } else { text(size: 9pt, fill: muted, weight: "bold", d.brand) })
  block(above: 7pt, below: 10pt, line(length: 100%, stroke: 0.6pt + line-color))
  for b in r.blocks {
    if b.t == "row" { block(breakable: false, width: 100%, height: b.h * 1pt, below: 9pt, above: 0pt, for c in b.cards { place(top + left, dx: c.x * 1pt, dy: c.y * 1pt, box(width: c.w * 1pt, height: c.h * 1pt, card(c))) }) }
    else if b.t == "table" { block(width: 100%, above: 4pt, below: 14pt, { block(sticky: true, below: 4pt, titled(b)); data-table(b.table, b.table.size * 1pt); said(b.said, size: 7.5pt) }) }
    else { block(width: 100%, below: 12pt, { titled(b); set text(size: 9.5pt); blocks(b.words) }) }
  }
}

#if d.mode == "report" { dashboard() } else if d.mode == "bill" { bill() } else if d.mode == "agreement" { agreement() } else if d.mode == "certificate" { evidence() } else { overlay() }
