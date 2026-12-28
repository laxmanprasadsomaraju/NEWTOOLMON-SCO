// Permanent identifiers for everything people and agents can click or fill in.
//   node tools/ui-ids.mjs write   gives new controls an id and rewrites the map
//   node tools/ui-ids.mjs check   fails when a control has none, an id is used twice, what it does is unclear, or the map is out of date
// An id is written into the source once and never derived again, so changing a label, a language or a file name leaves it alone.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { reader } from './ui-calls.mjs'
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..'), web = join(root, 'apps/web'), src = join(web, 'src'), ts = createRequire(join(web, 'package.json'))('typescript'), K = ts.SyntaxKind
const MAP = join(root, 'crates/server/src/ui-map.json'), mode = process.argv[2] ?? 'check'
const CONTROLS = { button: 'button', a: 'link', input: 'field', select: 'choice', textarea: 'field', summary: 'button', 'Command.Input': 'field', 'Command.Item': 'option', Button: 'button', Tool: 'button', IconButton: 'button', Link: 'link', Select: 'choice', SegmentPick: 'choice', ListPick: 'choice', OptionList: 'choice', FieldPick: 'choice', NumberInput: 'field', Palettes: 'choice', MultiSelect: 'choice', RefMulti: 'choice', Input: 'field', Textarea: 'field', SearchInput: 'field', Switch: 'switch', Checkbox: 'switch', RefPicker: 'choice', FindRecord: 'choice', SaveInput: 'field', MoneyCell: 'field', PasswordInput: 'field', TextLink: 'link', Tabs: 'tabs', Dialog: 'dialog', Confirm: 'dialog', Drawer: 'dialog' }
const SKIP = /(\.test\.tsx?|components\/ui\/index\.tsx)$|\/\(payload\)\// // the kit passes on what it is given; the content admin is Payload's own
const walk = (d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(d, e.name)) : /\.tsx?$/.test(e.name) ? [join(d, e.name)] : []))
const slug = (s) => s.replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase().replace(/[’']/g, '').replace(/&/g, ' and ').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').split('-').slice(0, 6).join('-')
const tagOf = (n) => n.tagName.getText(), attrs = (n) => n.attributes.properties, attr = (n, k) => attrs(n).find((a) => a.kind === K.JsxAttribute && a.name.getText() === k)
/** The fixed words of an expression: strings, the still parts of templates, and either side of a condition. */
function words(e) {
  if (!e) return ''
  switch (e.kind) {
    case K.StringLiteral: case K.NoSubstitutionTemplateLiteral: return e.text
    case K.JsxText: return e.text.trim()
    case K.JsxExpression: case K.ParenthesizedExpression: return words(e.expression)
    case K.TemplateExpression: return [e.head.text, ...e.templateSpans.map((s) => s.literal.text)].join(' ').trim()
    case K.ConditionalExpression: return words(e.whenTrue) || words(e.whenFalse)
    case K.BinaryExpression: return [K.AmpersandAmpersandToken, K.BarBarToken, K.QuestionQuestionToken].includes(e.operatorToken.kind) ? words(e.right) || words(e.left) : [words(e.left), words(e.right)].join(' ').trim()
    case K.JsxElement: return [...e.children].map(words).filter(Boolean).join(' ')
    case K.JsxFragment: return [...e.children].map(words).filter(Boolean).join(' ')
    default: return ''
  }
}
/** Plain elements that react to a click, or say they are a control, count too. */
const ROLES = { button: 'button', tab: 'tabs', option: 'option', menuitem: 'option', radio: 'choice', checkbox: 'switch', switch: 'switch', link: 'link', slider: 'field', textbox: 'field', combobox: 'choice' }
function kindOf(n) {
  const t = tagOf(n); if (CONTROLS[t]) return CONTROLS[t]; if (!/^[a-z]/.test(t)) return
  if (attr(n, 'data-action') && ['gridcell', 'listitem'].includes(words(attr(n, 'role')?.initializer))) return 'cell' // it edits or opens on click
  if (attr(n, 'data-action') && !attr(n, 'role') && !attr(n, 'onClick')) return 'button' // it says so itself
  const role = words(attr(n, 'role')?.initializer), click = attr(n, 'onClick')?.initializer?.getText(); return ROLES[role] ?? (click && !/^\{\s*\(?e\)?\s*=>\s*e\.(stopPropagation|preventDefault)\(\)\s*\}$/.test(click) ? 'button' : undefined)
}
/** What an unlabelled control is about: a property it shows, the function it calls, its icon. */
function hint(open, el) {
  const icon = attr(open, 'icon')?.initializer?.getText().replace(/[{}]/g, ''); if (icon && /^[A-Z]\w+$/.test(icon)) return icon
  const kids = el.kind === K.JsxElement ? el.children.map((c) => c.getText()).join(' ') : ''; const prop = kids.match(/\.(name|title|label|number|subject|key)\b/); const h = attr(open, 'href')?.initializer?.getText().match(/\/([a-z][a-z-]+)/)?.[1]
  if (h) return `open ${h}`; if (prop) return `open ${prop[1]}`
  // What it changes: set({ due_date: v }), setName(v), or the value it shows.
  const all = ['onChange', 'onClick', 'onSave', 'onCheckedChange', 'onBlur', 'onSubmit'].map((k) => attr(open, k)?.initializer?.getText() ?? '').join(' '); const key = all.match(/\(\{\s*(?:\.\.\.[\w.]+,\s*)?([a-z_]\w*)\s*[:,}]/)?.[1] ?? all.match(/\bset([A-Z]\w+)\(/)?.[1]
  const val = attr(open, 'value')?.initializer?.getText().match(/\.([a-z_]\w+)(?:\s*\?\?[^}]*)?\}$/)?.[1] ?? attr(open, 'checked')?.initializer?.getText().match(/([a-z_]\w+)\}$/)?.[1]
  if (key && !/^(id|v|x|value|key|type)$/i.test(key)) return key; if (val && !/^(value|id|size|length)$/.test(val)) return val
  const on = ['onClick', 'onChange', 'onSubmit'].map((k) => attr(open, k)?.initializer?.getText()).find(Boolean)?.match(/=>\s*(?:void\s+)?\(?([a-zA-Z.]+)\(|^\{([a-zA-Z]+)\}/); const f = on?.[1] ?? on?.[2]; if (f) return f.replace(/\.(mutate|current|click)$/g, '').split('.').pop()
  return kids.match(/<([A-Z]\w+) className/)?.[1] ?? attr(open, 'type')?.initializer?.getText().replace(/['"]/g, '') ?? tagOf(open)
}
const up = (n, f) => { for (let p = n.parent; p; p = p.parent) { const r = f(p); if (r) return r } }
const inside = (n) => up(n, (p) => (p.kind === K.FunctionDeclaration && p.name?.text) || (p.kind === K.VariableDeclaration && p.initializer && [K.ArrowFunction, K.FunctionExpression, K.CallExpression].includes(p.initializer.kind) && /^[A-Z]/.test(p.name.getText()) && p.name.getText())) || ''
const area = (f) => { const p = relative(src, f).replace(/\.tsx?$/, '').split('/').filter((x) => !/^(components|app|index|page|layout|\(.*\)|\[.*\])$/.test(x)); return [...new Set(p.map(slug))].slice(-2).join('.') || 'app' }

const isPage = (f) => f.startsWith(join(src, 'app') + '/') && f.endsWith('/page.tsx')
/** Names that say nothing become the name of what the control is for. */
const plain = (kind, h) => (!h || /^(on-|set$|a$|link$|open$|button$|type$|option$|dialog$|input$|text-link$|true$|stop-)/.test(h) || kind === 'tabs' ? { field: 'value', choice: 'value', switch: 'on', link: 'link', tabs: 'tabs', dialog: 'dialog', button: h?.startsWith('on-') ? h.slice(3) : 'press' }[kind] ?? 'press' : h)
const found = [], missing = [], edits = new Map(), imports = new Map(), files = walk(src).filter((f) => !SKIP.test(f))
for (const file of files) {
  const text = readFileSync(file, 'utf8'), sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS), put = (at, s) => { const e = edits.get(file) ?? edits.set(file, []).get(file); if (!e.some((x) => x[0] === at)) e.push([at, s]) }
  const reach = []; const from = (s) => { const b = s.startsWith('@/') ? join(src, s.slice(2)) : s.startsWith('.') ? resolve(dirname(file), s) : null; const hit = b && [`${b}.tsx`, `${b}.ts`, `${b}/index.tsx`, `${b}/index.ts`].find((x) => files.includes(x)); if (hit) reach.push(hit) }
  const visit = (n) => {
    if ((n.kind === K.ImportDeclaration) && n.moduleSpecifier) from(n.moduleSpecifier.text)
    if (n.kind === K.CallExpression && n.expression.kind === K.ImportKeyword && n.arguments[0]?.text) from(n.arguments[0].text)
    if ((n.kind === K.JsxOpeningElement || n.kind === K.JsxSelfClosingElement) && kindOf(n) && !/hidden/.test(attr(n, 'type')?.initializer?.getText() ?? '')) {
      const el = n.kind === K.JsxOpeningElement ? n.parent : n, field = up(n, (p) => p.kind === K.JsxElement && tagOf(p.openingElement) === 'FormField' && p.openingElement)
      const label = words(attr(n, 'aria-label')?.initializer) || words(attr(n, 'label')?.initializer) || words(attr(n, 'title')?.initializer) || (field && words(attr(field, 'label')?.initializer)) || (el !== n && [...el.children].map(words).filter(Boolean).join(' ')) || words(attr(n, 'placeholder')?.initializer) || words(up(n, (p) => p.kind === K.JsxElement && tagOf(p.openingElement) === 'label' && p)) || words(attr(n, 'alt')?.initializer) || ''
      const have = attr(n, 'data-action')?.initializer, own = { file, kind: kindOf(n), label: label.replace(/\s+/g, ' ').slice(0, 80), component: inside(n), at: n.tagName.end }
      if (have) found.push({ ...own, id: have.kind === K.StringLiteral ? have.text : words(have).replace(/\s+/g, '*') || `(${have.getText()})`, fixed: have.kind === K.StringLiteral })
      else missing.push({ ...own, base: slug(label) || plain(kindOf(n), slug(hint(n, el))), write: (id) => put(n.tagName.end, ` data-action="${id}"`) })
      // The keyed element around it says which of many it belongs to.
      const row = attr(n, 'key') ? n : up(n, (p) => { const o = p.kind === K.JsxElement ? p.openingElement : p.kind === K.JsxSelfClosingElement ? p : null; return o && attr(o, 'key') && o }), key = row && attr(row, 'key')?.initializer
      if (key?.expression && (/^[a-z]/.test(tagOf(row)) || tagOf(row) === 'FormField' || CONTROLS[tagOf(row)]) && !attr(row, 'data-item') && !['i', 'key', 'index', 'n'].includes(key.expression.getText()) && !['StringLiteral'].includes(K[key.expression.kind])) { if (mode === 'write') put(key.end, ` data-item={${key.expression.getText()}}`) }
    }
    if (n.kind === K.ObjectLiteralExpression) {
      const prop = (k) => n.properties.find((p) => p.name?.getText() === k), l = prop('label'), a = prop('act')
      if (l && prop('onSelect') || l && prop('items') && up(n, (p) => p.kind === K.JsxAttribute && p.name.getText() === 'items')) {
        const label = words(l.initializer), own = { file, kind: 'option', label: label.slice(0, 80), component: inside(n), at: n.getStart() }
        if (a) found.push({ ...own, id: a.initializer.text ?? `(${a.initializer.getText()})`, fixed: a.initializer.kind === K.StringLiteral })
        else missing.push({ ...own, base: slug(label) || 'option', write: (id) => put(l.getStart(), `act: '${id}', `) })
      }
    }
    ts.forEachChild(n, visit)
  }
  visit(sf); imports.set(file, reach)
}
const used = new Map(); for (const f of found) if (f.fixed) used.set(f.id, (used.get(f.id) ?? 0) + 1)
if (mode === 'write') {
  for (const m of missing) {
    const a = area(m.file), c = slug(m.component).split('-').filter((x) => !a.split(/[.-]/).includes(x)).join('-'); let id = `${a}.${m.base}`; if (used.has(id) && c) id = `${a}.${c}.${m.base}`; for (let i = 2, b = id; used.has(id); i++) id = `${b}-${i}`
    used.set(id, 1); m.write(id); found.push({ ...m, id, fixed: true })
  }
  for (const [f, e] of edits) { let s = readFileSync(f, 'utf8'); for (const [at, t] of e.sort((a, b) => b[0] - a[0])) s = s.slice(0, at) + t + s.slice(at); writeFileSync(f, s) }
}
// Which pages a control can appear on, from what each page imports. The list of pages behind the tabs opens every page, so it says nothing about one of them.
const pages = new Map(); for (const p of files.filter((f) => isPage(f))) { const path = '/' + relative(join(src, 'app'), dirname(p)).split('/').filter((x) => x && !/^\(.*\)$/.test(x)).join('/'), seen = new Set(), go = (f) => { if (seen.has(f) || f.endsWith('components/shell/routes.tsx')) return; seen.add(f); (imports.get(f) ?? []).forEach(go) }; go(p); for (const f of seen) (pages.get(f) ?? pages.set(f, new Set()).get(f)).add(path) }
const total = files.filter(isPage).length

// What each control does, from the code behind it. `why` holds, in tools/ui-reasons.json, the few the code can't tell.
const WHY = join(root, 'tools/ui-reasons.json'), reasons = JSON.parse(readFileSync(WHY, 'utf8')), R = reader(ts, web, src, files), ids = new Map(), at = new Map(), known = new Set(found.filter((f) => f.fixed).map((f) => f.id))
for (const f of files) { const go = (n) => {
  if (n.kind === K.JsxOpeningElement || n.kind === K.JsxSelfClosingElement) { const v = attr(n, 'data-action')?.initializer; if (v?.kind === K.StringLiteral) { if (known.has(v.text)) ids.set(n, v.text), at.set(v.text, n) } }
  if (n.kind === K.ObjectLiteralExpression) { const prop = (k) => n.properties.find((p) => p.name?.getText() === k), a = prop('act')?.initializer; if (a?.kind === K.StringLiteral && prop('label')) { if (known.has(a.text)) ids.set(n, a.text), at.set(a.text, n) } }
  ts.forEachChild(n, go) }; const sf = R.source(f); if (sf) go(sf) }
const told = new Map([...at].map(([id, n]) => [id, R.about(n, ids)])), writes = (c) => !c.startsWith('GET '), CAP = 12
// A field that only fills in goes with the button of its form, dialog or component that saves.
const savers = (n) => { for (let c = R.component(n), i = 0; c && i < 3; c = R.component(c), i++) { const s = R.holds(c, ids, 0).filter((id) => told.get(id).calls.some(writes)); if (s.length) return s } return [] }
const tagOf2 = (n) => (n?.tagName ? tagOf(n) : '')
const facts = (id, kind) => {
  const n = at.get(id), t = told.get(id); if (!n) return {}; const calls = t.calls.filter((c) => !/ \?| \{|\{path\}/.test(c)), out = {}
  if (calls.length) out.calls = calls.slice(0, CAP); if (t.goes.length) out.goes = [...new Set(t.goes.map((g) => (g === '*' ? 'the page of the record' : g.replace(/\{\w+\}/g, '{id}'))))]
  const opened = t.opens.filter((x) => x !== id).slice(0, 40); if (opened.length) out.opens = opened; if (t.options?.length) out.options = t.options
  if (kind === 'dialog') { const el = n.kind === K.JsxOpeningElement ? n.parent : n; const inn = R.holds(el, ids).filter((x) => x !== id); if (inn.length) out.opens = inn.slice(0, 60) }
  if (['field', 'choice', 'switch', 'cell', 'option'].includes(kind) && !calls.some(writes) && !out.opens && !out.goes) { const s = savers(n).filter((x) => x !== id); if (s.length) out.saved_by = s.slice(0, 4) }
  const said = reasons[id]; if (typeof said === 'string') out.why = said; else if (said) Object.assign(out, said)
  // Known to change nothing but the screen: the code was followed to its end and no call was met.
  if (tagOf2(n) === 'summary' && !out.opens) out.screen_only = true // it folds a part of the page
  if (!out.screen_only && !out.calls && !out.goes && !out.opens && !out.saved_by && !out.why && kind !== 'dialog') { if (t.unknown.length || t.calls.length || !(t.sets || t.local)) out.unclear = t.unknown.concat(t.calls); else out.screen_only = true }
  return out
}
const map = found.filter((f) => f.fixed).map((f) => { const p = [...(pages.get(f.file) ?? [])].sort(); return { id: f.id, kind: f.kind, label: f.label, pages: !p.length || p.length > total / 4 ? ['*'] : p, ...facts(f.id, f.kind) } }).sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)), out = `[\n${map.map((m) => JSON.stringify(m)).join(',\n')}\n]\n`
if (mode === 'write') { writeFileSync(MAP, out); console.log(`${missing.length} new ids, ${map.length} in the map`) } else {
  const unclear = map.filter((m) => m.unclear), stale = Object.keys(reasons).filter((id) => !at.has(id)), twice = [...used].filter(([, n]) => n > 1).map(([id]) => id), bad = [...missing.map((m) => `${relative(root, m.file)}: a ${m.kind} “${m.label || m.base}” has no id`), ...twice.map((t) => `${t} is used twice`), ...unclear.map((m) => `${m.id}: it isn't clear from the code what this does. Say so in tools/ui-reasons.json, or call the API in a way that can be followed`), ...stale.map((id) => `tools/ui-reasons.json names ${id}, which is gone`)]
  let old = ''; try { old = readFileSync(MAP, 'utf8') } catch { /* first run */ } if (!bad.length && old !== out) bad.push('The map is out of date')
  if (bad.length) { console.error(bad.slice(0, 40).join('\n') + `\n${bad.length} to fix. Run: node tools/ui-ids.mjs write`); process.exit(1) } console.log(`${map.length} controls, each with its own id`)
}
