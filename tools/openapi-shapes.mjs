#!/usr/bin/env node
// Learns what requests and answers look like from the ones the tests really make, so openapi.json has schemas and examples nobody has to write.
//   KEYSTEAD_RECORD=/some/dir cargo test -p keystead-server      the test client notes every call
//   node tools/openapi-shapes.mjs /some/dir [--fresh]            adds to crates/server/src/platform/shapes.json
// One test file is enough after a change: what it did not call stays as it was, and calls that no longer exist go. --fresh forgets the rest, for a recording of every test.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { createInterface } from 'node:readline'
import { createReadStream } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..'), src = join(root, 'crates/server/src'), dir = process.argv[2]
if (!dir) { console.error('Usage: node tools/openapi-shapes.mjs <directory of recorded calls>'); process.exit(2) }
const files = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? files(p) : p.endsWith('.rs') ? [p] : [] })
const routes = [...new Set(files(src).flatMap((f) => [...readFileSync(f, 'utf8').matchAll(/\.route\(\s*"([^"]+)"/g)].map((m) => m[1])))].map((r) => ({ r, parts: r.split('/'), fixed: r.split('/').filter((x) => !x.startsWith('{')).length })).sort((a, b) => b.fixed - a.fixed)
const route = (p) => { const q = p.split('?')[0].split('/'); return routes.find((r) => r.parts.length === q.length && r.parts.every((x, i) => x.startsWith('{') ? q[i] !== '' : x === q[i]))?.r }

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-/, KEYED = new Set(['_labels', 'labels', 'custom', 'cells', 'computed', 'values', 'data', 'settings', 'detail', 'days', 'counts', 'columns', 'tables', 'decisions', 'pages', 'places', 'members']), WHOLE = /^(total|count|limit|offset|version|seq|rows|bytes|size|created|updated|unchanged|rejected|failed|deleted|index|row|status|.*_count)$/
// A key someone chose (a column's name, a date, an id) is data; a client can't have a property for each.
const data = (x) => !/^[a-z_][A-Za-z0-9_-]*$/.test(x) || UUID.test(x)
const keyed = (k, o) => KEYED.has(k) || Object.keys(o).length > 40 || Object.keys(o).some(data)
// A sample is folded into what is known: {t: types seen, p: properties, i: items, map: keys are data}.
const FREE = new Set(['filter', 'value', 'default', 'before', 'after', 'content'])
function learn(k, v, s = { t: new Set() }, depth = 0) {
  if (FREE.has(k)) return s
  if (v === null || v === undefined) return s.t.add('null'), s
  if (depth > 5) return s
  if (Array.isArray(v)) { s.t.add('array'); for (const x of v.slice(0, 20)) s.i = learn('', x, s.i, depth + 1); return s }
  if (typeof v === 'object') { s.t.add('object'); if (depth ? keyed(k, v) : Object.keys(v).some(data)) s[depth ? 'map' : 'open'] = true; s.p ??= {}; if (!s.map) for (const [n, x] of Object.entries(v)) if (!data(n)) s.p[n] = learn(n, x, s.p[n], depth + 1); return s }
  s.t.add(typeof v); if (typeof v === 'number' && !Number.isInteger(v)) s.part = true; if (typeof v === 'string' && !/^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(v)) s.words = true
  return s
}
function schema(k, s) {
  if (!s) return {}
  if (FREE.has(k)) return {}
  const t = [...s.t].filter((x) => x !== 'null'); if (t.length !== 1) return {}
  const type = t[0], kind = type === 'number' && !s.part && WHOLE.test(k) ? 'integer' : type, out = { type: [kind, 'null'] }
  if (type === 'string' && !s.words && k.endsWith('_at')) out.format = 'date-time'
  if (type === 'array') out.items = schema('', s.i)
  if (type === 'object') { if (s.map) out.additionalProperties = true; else out.properties = Object.fromEntries(Object.entries(s.p).sort(([a], [b]) => a.localeCompare(b)).map(([n, x]) => [n, schema(n, x)])); if (s.open) out.additionalProperties = true }
  return out
}
// Examples stay small and hold nothing that looks like a key.
const ids = new Map(), fake = (u) => { if (!ids.has(u)) ids.set(u, `0194f3c0-0000-7000-8000-${String(ids.size + 1).padStart(12, '0')}`); return ids.get(u) }
const HIDDEN = /secret|token|password|recovery|otpauth|hash|signature|credential|challenge/
function sample(v, depth = 0) {
  if (typeof v === 'string') { const s = v.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, fake).replace(/(ks_[a-z]+_)[\w-]+/g, '$1…').replace(/\b[A-Za-z0-9_-]{40,}\b/g, '…').replace(/^\d{4}-\d\d-\d\dT[\d:.]+(Z|\+00:00)$/, '2026-01-31T09:00:00Z'); return s.length > 80 ? s.slice(0, 77) + '…' : s }
  if (Array.isArray(v)) return depth > 3 ? [] : v.slice(0, 1).map((x) => sample(x, depth + 1))
  if (v && typeof v === 'object') return depth > 3 ? {} : Object.fromEntries(Object.entries(v).slice(0, 24).map(([k, x]) => [k, UUID.test(k) ? null : (HIDDEN.test(k) || /^sk-/.test(x)) && x !== null && typeof x !== 'boolean' && typeof x !== 'number' ? (Array.isArray(x) ? [] : typeof x === 'object' ? {} : '…') : sample(x, depth + 1)]).filter(([k]) => !UUID.test(k)))
  return v
}
const weight = (v) => { const n = JSON.stringify(v ?? null).length; return n < 4 ? 0 : n > 1500 ? 1 / n : n }

const seen = {}
for (const f of readdirSync(dir).filter((f) => f.endsWith('.ndjson')).sort()) for await (const line of createInterface({ input: createReadStream(join(dir, f)) })) {
  let c; try { c = JSON.parse(line) } catch { continue }
  const r = route(c.p); if (!r || r.startsWith('/r/')) continue
  const o = (seen[`${c.m} ${r}`] ??= { s: {} }), a = (o.s[c.s] ??= {})
  if (c.r !== null) { a.shape = learn('', c.r, a.shape); if (weight(c.r) > (a.w ?? 0)) { a.w = weight(c.r); a.ex = sample(c.r) } }
  if (c.b !== null) { o.b = learn('', c.b, o.b); if (weight(c.b) > (o.w ?? 0)) { o.w = weight(c.b); o.ex = sample(c.b) } }
}
const out = Object.fromEntries(Object.entries(seen).sort(([a], [b]) => a < b ? -1 : 1).map(([k, o]) => [k, { ...(o.b && { body: schema('', o.b), sent: o.ex }), answers: Object.fromEntries(Object.entries(o.s).map(([s, a]) => [s, a.shape ? { schema: schema('', a.shape), example: a.ex } : {}])) }]))
const top = (s) => { if (Array.isArray(s?.type)) s.type = s.type[0]; return s }
for (const o of Object.values(out)) { top(o.body); for (const a of Object.values(o.answers)) top(a.schema) }
const file = join(src, 'platform/shapes.json')
// A recording of a few tests sees fewer fields than all of them did, so fields add up; what both know, the new one says.
const obj = (x) => !!x && typeof x === 'object' && !Array.isArray(x), both = (a, b) => (!obj(a) || !obj(b) ? b : Object.fromEntries([...new Set([...Object.keys(a), ...Object.keys(b)])].map((k) => [k, !(k in b) ? a[k] : !(k in a) || k === 'example' || k === 'sent' ? b[k] : both(a[k], b[k])])))
if (!process.argv.includes('--fresh')) { const old = JSON.parse(readFileSync(file, 'utf8')), all = both(old, out), live = new Set(routes.map((r) => r.r)); for (const k of Object.keys(out)) delete out[k]; for (const k of Object.keys(all).sort()) if (live.has(k.slice(k.indexOf(' ') + 1))) out[k] = all[k] }
writeFileSync(file, '{\n' + Object.entries(out).map(([k, v]) => `${JSON.stringify(k)}:${JSON.stringify(v)}`).join(',\n') + '\n}\n')
console.log(`${Object.keys(out).length} operations, ${(statSync(file).size / 1024).toFixed(0)} KB`)
