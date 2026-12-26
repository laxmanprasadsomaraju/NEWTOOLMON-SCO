// What a control does, read from the code behind it: the API calls it makes, what it opens, where it leads, what can be chosen.
// It follows a handler through functions, hooks, props and contexts with the TypeScript checker. Used by tools/ui-ids.mjs.
import { join, resolve } from 'node:path'

const METHOD = { get: 'GET', post: 'POST', patch: 'PATCH', put: 'PUT', del: 'DELETE' }
// Browser and framework things that change nothing on the server.
const LOCAL = /^(set[A-Z]\w*|preventDefault|stopPropagation|focus|blur|select|scrollIntoView|scrollTo|scrollBy|click|print|writeText|copy|back|refresh|requestAnimationFrame|setTimeout|clearTimeout|toast|success|error|dismiss|reset|invalidateQueries|setQueryData|refetch|requestFullscreen|exitFullscreen|open|close|showPicker|chain|run|toggle\w*)$/

const BUILTIN = new Set([Array, String, Object, Map, Set, Promise, Number, Date, RegExp].flatMap((c) => [...Object.getOwnPropertyNames(c), ...Object.getOwnPropertyNames(c.prototype)]).concat('import', 'updateAttributes'))

export function reader(ts, web, src, files) {
  const K = ts.SyntaxKind, { config } = ts.readConfigFile(join(web, 'tsconfig.json'), ts.sys.readFile), { options } = ts.parseJsonConfigFileContent({ ...config, include: [], files: [] }, ts.sys, web)
  const program = ts.createProgram(files, { ...options, noEmit: true, incremental: false, plugins: [] }), checker = program.getTypeChecker(), own = (f) => f.startsWith(src) && !f.endsWith('components/ui/index.tsx')
  const each = (n, f) => ts.forEachChild(n, (c) => { f(c) })
  const real = (s) => { try { return s && s.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(s) : s } catch { return s } }
  const attrName = (a) => a.name.getText(), tag = (o) => o.tagName.getText()

  // Which values a declared property is given anywhere: props of components, values of contexts, fields of options.
  const given = new Map(), give = (decl, node) => { if (!decl || !node) return; const l = given.get(decl) ?? given.set(decl, []).get(decl); if (!l.includes(node)) l.push(node) }
  const propOf = (type, name) => { const p = type && checker.getPropertyOfType(type.isUnion?.() ? checker.getNonNullableType(type) : type, name); return p?.declarations?.[0] }
  const sources = files.map((f) => program.getSourceFile(f)).filter(Boolean), byComponent = new Map()
  for (const sf of sources) { if (!own(sf.fileName)) continue; const go = (n) => {
    if (n.kind === K.JsxOpeningElement || n.kind === K.JsxSelfClosingElement) { const ty = checker.getContextualType(n.attributes); if (/^[A-Z]/.test(tag(n))) for (const a of n.attributes.properties) if (a.kind === K.JsxAttribute) give(propOf(ty, attrName(a)), a.initializer?.kind === K.JsxExpression ? a.initializer.expression : a.initializer) }
    if (n.kind === K.ObjectLiteralExpression) { const ty = checker.getContextualType(n); if (ty) for (const p of n.properties) if (p.name && (p.kind === K.PropertyAssignment || p.kind === K.ShorthandPropertyAssignment || p.kind === K.MethodDeclaration)) { const d = propOf(ty, p.name.getText()); if (d && d !== p) give(d, p.kind === K.PropertyAssignment ? p.initializer : p.kind === K.MethodDeclaration ? p : p.name) } }
    each(n, go) }; go(sf) }

  /** The address of a call with everything that varies as `{…}`. */
  function path(e) {
    if (!e) return null
    if (e.kind === K.StringLiteral || e.kind === K.NoSubstitutionTemplateLiteral) return e.text
    if (e.kind === K.TemplateExpression) { let s = e.head.text; for (const x of e.templateSpans) { const inner = x.expression, lit = words(inner) ?? (inner.kind === K.Identifier ? path(inner) : null); s += (lit !== null && lit !== undefined ? lit : `{${last(inner)}}`) + x.literal.text } return s }
    if (e.kind === K.BinaryExpression && e.operatorToken.kind === K.PlusToken) { const a = path(e.left), b = path(e.right); return a === null ? null : a + (b ?? '{x}') }
    if (e.kind === K.ConditionalExpression) return null
    if (e.kind === K.Identifier) { const t = checker.getTypeAtLocation(e); if (t.isStringLiteral?.()) return t.value; const d = real(checker.getSymbolAtLocation(e))?.valueDeclaration; if (d?.kind === K.VariableDeclaration && d.initializer) return path(d.initializer) }
    return null
  }
  const words = (e) => { if (e.kind === K.StringLiteral || e.kind === K.NoSubstitutionTemplateLiteral) return e.text; if (e.kind === K.CallExpression && e.expression.getText() === 'qs') return ''; const t = checker.getTypeAtLocation(e); if (t.isStringLiteral?.()) return t.value
    if (e.kind === K.ConditionalExpression && /^[`'"]\?|^[`'"]{2}/.test(e.whenTrue.getText()) ) return '' }
  const last = (e) => { const t = e.getText().match(/(\w+)\W*$/)?.[1] ?? 'id'; return /^(id|\w*Id)$/.test(t) ? 'id' : t }
  function calls(e) { // the calls of api.x(first)
    const m = METHOD[e.expression.name.getText()], a = e.arguments[0]; const all = a.kind === K.ConditionalExpression ? [a.whenTrue, a.whenFalse] : [a]
    return all.map((x) => path(x)).map((p) => p === null ? `${m} ?` : `${m} ${p.split('?')[0].replace(/\/+$/, '') || '/'}`)
  }

  const cache = new Map()
  /** Everything a piece of code sets in motion: {calls, sets, goes, unknown}. */
  function does(node, depth = 0, seen = new Set()) {
    if (!node || seen.has(node) || depth > 9) return { calls: new Set(), sets: new Set(), goes: new Set(), unknown: new Set() }
    if (!depth && cache.has(node)) return cache.get(node); seen.add(node)
    const out = { calls: new Set(), sets: new Set(), goes: new Set(), unknown: new Set() }, add = (o) => { for (const k of Object.keys(out)) for (const x of o[k]) out[k].add(x) }, into = (n) => add(does(n, depth + 1, seen))
    const follow = (id) => { // an identifier or the name after a dot
      let s = real(checker.getSymbolAtLocation(id)); if (id.parent?.kind === K.ShorthandPropertyAssignment) s = real(checker.getShorthandAssignmentValueSymbol(id.parent)); const d = s?.valueDeclaration ?? s?.declarations?.[0]; if (!d) return false; const f = d.getSourceFile().fileName
      if (!own(f)) return 'lib'
      if (d.kind === K.VariableDeclaration) { if (d.initializer) into(d.initializer); return true }
      if ([K.FunctionDeclaration, K.MethodDeclaration].includes(d.kind)) { if (d.body) into(d.body); return true }
      if (d.kind === K.PropertyAssignment) { into(d.initializer); return true }
      if (d.kind === K.ShorthandPropertyAssignment) { follow(d.name); return true }
      if (d.kind === K.BindingElement) {
        const v = d.parent.parent; if (v.kind === K.VariableDeclaration && v.initializer) {
          if (d.parent.kind === K.ArrayBindingPattern) { if (d.parent.elements[1] === d) out.sets.add(d); else if (!/useState|useReducer/.test(v.initializer.getText().slice(0, 30))) into(v.initializer); return true }
          const p = propOf(checker.getTypeAtLocation(v.initializer), (d.propertyName ?? d.name).getText()); if (p && own(p.getSourceFile().fileName)) return property(p); into(v.initializer); return true }
        if (v.kind === K.Parameter) { const p = propOf(checker.getTypeAtLocation(v), (d.propertyName ?? d.name).getText()); return p ? property(p) : false }
        return false
      }
      if (d.kind === K.PropertySignature || d.kind === K.MethodSignature) return property(d)
      return d.kind === K.Parameter || d.kind === K.EnumMember || d.kind === K.ImportClause ? 'local' : 'local'
    }
    const property = (p) => { if (p.kind === K.PropertyAssignment) { into(p.initializer); return true } if (p.kind === K.ShorthandPropertyAssignment) { follow(p.name); return true } if (p.kind === K.MethodDeclaration) { into(p.body); return true } const g = given.get(p); if (!g?.length) return false; for (const x of g) into(x); return true }
    const visit = (n) => {
      if (n.kind === K.JsxElement || n.kind === K.JsxSelfClosingElement || n.kind === K.JsxFragment || ts.isTypeNode(n)) return
      if (n.kind === K.CallExpression) {
        const f = n.expression, name = f.kind === K.PropertyAccessExpression ? f.name.getText() : f.getText()
        if (f.kind === K.PropertyAccessExpression && f.expression.getText() === 'api' && METHOD[name]) { for (const c of calls(n)) out.calls.add(c); n.arguments.slice(1).forEach(visit); return }
        if (name === 'useSave' || name === 'useRemove') { const r = path(n.arguments[0]) ?? '{resource}'; for (const c of name === 'useSave' ? [`POST /r/${r}`, `PATCH /r/${r}/{id}`] : [`DELETE /r/${r}/{id}`]) out.calls.add(c); return }
        if (name === 'fetch') { const p = path(n.arguments[0]); const m = n.arguments[1]?.getText().match(/method:\s*'(\w+)'/)?.[1] ?? 'GET'; if (p?.startsWith('/api/v1')) out.calls.add(`${m} ${p.slice(7).split('?')[0]}`) }
        if ((name === 'push' || name === 'replace' || name === 'open' || name === 'assign') && f.kind === K.PropertyAccessExpression && /router|window|location/i.test(f.expression.getText())) { const p = path(n.arguments[0]); if (p?.startsWith('/')) (p.startsWith('/api/v1') ? out.calls : out.goes).add(p.startsWith('/api/v1') ? `GET ${p.slice(7).split('?')[0]}` : p.split('?')[0]) }
        const known = follow(f.kind === K.PropertyAccessExpression ? f.name : f.kind === K.Identifier ? f : f)
        if (f.kind === K.PropertyAccessExpression && known !== true) visit(f.expression)
        if (known === false && /^[a-zA-Z_$]\w*$/.test(name) && !LOCAL.test(name) && !BUILTIN.has(name)) out.unknown.add(name)
        n.arguments.forEach(visit); return
      }
      if (n.kind === K.PropertyAccessExpression) { const k = follow(n.name); if (k !== true) visit(n.expression); return }
      if (n.kind === K.Identifier) { follow(n); return }
      if (n.kind === K.VariableDeclaration || n.kind === K.PropertyAssignment) { if (n.initializer) visit(n.initializer); return }
      if (n.kind === K.BinaryExpression && n.operatorToken.kind === K.EqualsToken && /location(\.href)?$/.test(n.left.getText())) { const p = path(n.right); if (p) (p.startsWith('/api/v1') ? out.calls : out.goes).add(p.startsWith('/api/v1') ? `GET ${p.slice(7).split('?')[0]}` : p.split('?')[0]) }
      each(n, visit)
    }
    visit(node); if (!depth) cache.set(node, out); return out
  }
  // ── what is around a control ──
  const isJsx = (n) => n.kind === K.JsxElement || n.kind === K.JsxSelfClosingElement, open = (n) => (n.kind === K.JsxElement ? n.openingElement : n), up = (n, f) => { for (let p = n.parent; p; p = p.parent) { const r = f(p); if (r) return r } }
  const isFn = (n) => [K.FunctionDeclaration, K.ArrowFunction, K.FunctionExpression].includes(n.kind), jsxAttr = (o, k) => o.attributes.properties.find((a) => a.kind === K.JsxAttribute && attrName(a) === k), value = (a) => (a?.initializer?.kind === K.JsxExpression ? a.initializer.expression : a?.initializer)
  /** The function that is the component `n` stands in: the outermost with a capital name. */
  const component = (n) => up(n, (p) => isFn(p) && (/^[A-Z]/.test(p.name?.getText() ?? '') || up(p, (q) => (q.kind === K.VariableDeclaration && /^[A-Z]/.test(q.name.getText()) ? q : isFn(q) || q.kind === K.SourceFile ? {} : null))?.kind === K.VariableDeclaration) && p)
  const declared = (o) => { const d = real(checker.getSymbolAtLocation(o.tagName))?.declarations?.[0]; if (!d || !own(d.getSourceFile().fileName)) return null; if (isFn(d)) return d; let r = null; const go = (n) => { if (!r) { if (isFn(n)) r = n; else each(n, go) } }; if (d.initializer) go(d.initializer); return r }
  /** Ids standing in a piece of code, and in the components it shows, but not in what those open in turn. */
  function holds(node, ids, depth = 2, seen = new Set()) {
    const out = new Set(); const go = (n) => { const id = ids.get(n); if (id) out.add(id); if (isJsx(n) && depth) { const c = declared(open(n)); if (c && !seen.has(c)) { seen.add(c); for (const x of holds(c, ids, depth - 1, seen)) out.add(x) } } each(n, go) }; go(node); return [...out]
  }
  /** What appears when a state is set: elements told to be `open` by it, or only there while it holds. */
  function shownBy(setter) {
    const state = setter.parent.elements?.[0]?.name; const sym = state && checker.getSymbolAtLocation(state), fn = sym && up(setter, isFnOrFile); if (!sym) return []
    const out = [], names = (n) => { let hit = false; const go = (x) => { if (hit) return; if (x.kind === K.Identifier && x.getText() === state.getText() && real(checker.getSymbolAtLocation(x)) === sym) hit = true; else each(x, go) }; go(n); return hit }
    const go = (n) => {
      if (isJsx(n)) { const a = jsxAttr(open(n), 'open') ?? jsxAttr(open(n), 'at'); const v = value(a); if (v && names(v)) { out.push(n); return } }
      if (n.kind === K.BinaryExpression && n.operatorToken.kind === K.AmpersandAmpersandToken && holdsJsx(n.right) && names(n.left)) { out.push(n.right); return }
      if (n.kind === K.ConditionalExpression && names(n.condition) && holdsJsx(n.whenTrue)) { out.push(n.whenTrue); return }
      each(n, go) }
    go(fn); return out
  }
  const isFnOrFile = (p) => (isFn(p) && p.body?.kind === K.Block && p) || (p.kind === K.SourceFile && p), holdsJsx = (n) => { let y = false; const go = (x) => { if (isJsx(x) || x.kind === K.JsxFragment) y = true; else if (!y) each(x, go) }; go(n); return y }
  /** The choices of a list written down in the code. Those that come from data are looked up when they are needed. */
  function choices(e, depth = 0) {
    if (!e || depth > 4) return null; if (e.kind === K.ParenthesizedExpression || e.kind === K.AsExpression || e.kind === K.SatisfiesExpression) return choices(e.expression, depth)
    if (e.kind === K.Identifier) { const d = real(checker.getSymbolAtLocation(e))?.valueDeclaration; return d?.kind === K.VariableDeclaration ? choices(d.initializer, depth + 1) : null }
    if (e.kind !== K.ArrayLiteralExpression) {
      if (e.kind === K.CallExpression && e.expression.kind === K.PropertyAccessExpression && e.expression.name.getText() === 'map') { const el = checker.getTypeAtLocation(e.expression.expression).getNumberIndexType?.(); const l = el?.isUnion?.() ? el.types : el ? [el] : []; if (l.length && l.every((t) => t.isStringLiteral())) return l.map((t) => t.value) }
      return null }
    const out = []; for (const x of e.elements) { if (x.kind === K.ObjectLiteralExpression) { const v = x.properties.find((p) => p.name?.getText() === 'value')?.initializer; const t = v && path(v); if (t === null || t === undefined) return null; out.push(t) } else if (x.kind === K.StringLiteral) out.push(x.text); else return null } return out
  }
  /** The entries of a menu that is put together elsewhere: `items={menuOf(row)}`. */
  function listed(e, depth = 0, seen = new Set()) {
    const out = new Set(); if (!e || depth > 4) return out; for (const x of holds(e, ids0, 0)) out.add(x)
    const go = (n) => { if (n.kind === K.Identifier) { const d = real(checker.getSymbolAtLocation(n))?.valueDeclaration; if (d && !seen.has(d) && own(d.getSourceFile().fileName) && (d.kind === K.VariableDeclaration && d.initializer || d.kind === K.FunctionDeclaration)) { seen.add(d); for (const x of listed(d.initializer ?? d.body, depth + 1, seen)) out.add(x) } } if (!isJsx(n)) each(n, go) }; go(e); return out
  }
  let ids0 = new Map()
  /** One control: `n` is its opening tag, or the entry of a menu. */
  function about(n, ids) {
    ids0 = ids
    const out = { calls: new Set(), sets: new Set(), goes: new Set(), unknown: new Set() }, add = (o) => { for (const k of Object.keys(out)) for (const x of o[k]) out[k].add(x) }, opens = new Set(); let options = null, any = false
    const entry = n.kind === K.ObjectLiteralExpression
    if (entry) { for (const p of n.properties) if (/^on[A-Z]/.test(p.name?.getText() ?? '')) { any = true; add(does(p.initializer ?? p.body)) } const sub = n.properties.find((p) => p.name?.getText() === 'items'); if (sub) for (const x of holds(sub, ids)) opens.add(x) } else {
      for (const a of n.attributes.properties) { if (a.kind !== K.JsxAttribute) continue; if (/^on[A-Z]/.test(attrName(a)) && !/^on(KeyDown|KeyUp|Focus|MouseEnter|MouseLeave|PointerEnter|PointerLeave)$/.test(attrName(a))) { any = true; add(does(value(a))) } if (/^(href|to)$/.test(attrName(a))) { const v = value(a), p = v && (path(v) ?? null); if (p?.startsWith('/')) out.goes.add(p.split('?')[0]); else if (v) out.goes.add(p ?? '*') } }
      const t = jsxAttr(n, 'type'), el = n.kind === K.JsxOpeningElement ? n.parent : n
      if (!jsxAttr(n, 'onClick') && (words(value(t) ?? t ?? n) === 'submit' || /^button$|^Button$/.test(tag(n)) && !t)) { const form = up(n, (p) => isJsx(p) && tag(open(p)) === 'form' && open(p)); if (form) any = true, add(does(value(jsxAttr(form, 'onSubmit')))) }
      // Dragged by it: what happens is where it is dropped.
      if (n.attributes.properties.some((a) => a.kind === K.JsxSpreadAttribute && /listeners/.test(a.getText()))) { const go = (x) => { if ((x.kind === K.JsxOpeningElement || x.kind === K.JsxSelfClosingElement) && tag(x) === 'DndContext') { any = true; add(does(value(jsxAttr(x, 'onDragEnd')))) } each(x, go) }; go(n.getSourceFile()) }
      // The trigger of a menu or popover opens what stands beside it.
      const host = up(el, (p) => (p.kind === K.JsxAttribute && attrName(p) === 'trigger' ? p.parent.parent : isJsx(p) ? {} : null))
      if (host?.kind) { const whole = host.kind === K.JsxOpeningElement ? host.parent : host, mine = new Set(holds(el, ids)); for (const x of holds(whole, ids)) if (!mine.has(x)) opens.add(x)
        const items = value(jsxAttr(whole.kind === K.JsxElement ? whole.openingElement : whole, 'items')); if (items) for (const x of listed(items)) opens.add(x); any = true }
      if (el.parent.kind === K.JsxElement && /\.Close$/.test(tag(open(el.parent)))) any = true
      options = choices(value(jsxAttr(n, 'options') ?? jsxAttr(n, 'tabs')))
    }
    for (const s of out.sets) for (const e of shownBy(s)) for (const x of holds(e, ids)) opens.add(x)
    return { calls: [...out.calls].sort(), goes: [...out.goes].sort(), sets: out.sets.size, unknown: [...out.unknown], local: any, opens: [...opens], options }
  }
  return { about, component, holds, source: (f) => program.getSourceFile(f) }
}
