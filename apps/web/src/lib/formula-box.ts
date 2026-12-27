/** What the formula box knows by itself: where the cursor stands, what fits there, and slots to fill. Whether a formula works is said by the engine. */
export type Slot = { name: string; kind: 'any' | 'number' | 'text' | 'date' | 'yes_no' | 'unit' | 'pattern' | string; optional: boolean; repeats: boolean }
export type Fn = { name: string; group: string; gives: string; slots: Slot[]; does: string; example: string; totals: boolean; also: string[] }
export type FormulaDef = { key: string; name: string; formula: string; kind?: string }
export const KIND_WORDS: Record<string, string> = { text: 'Text', number: 'Number', percent: 'Percent', money: 'Money', time: 'Time', date: 'Date', yes_no: 'Yes or no' }

/** A slot still to be filled stands in the text as `‹date›`. */
const HOLE = /‹[^‹›]*›/g
export const hole = (s: string) => `‹${s.replace(/_/g, ' ')}›`
export type Span = { from: number; to: number }
/** The next open slot after a place, going round at the end. */
export function nextHole(text: string, at: number, back = false): Span | null {
  const l = [...text.matchAll(HOLE)].map((m) => ({ from: m.index, to: m.index + m[0].length })); if (!l.length) return null
  return back ? l.findLast((h) => h.to < at || (h.to === at && h.from < at && l.length === 1)) ?? l.at(-1)! : l.find((h) => h.from >= at) ?? l[0]!
}
export const firstHole = (text: string) => { const h = nextHole(text, 0); return h && { ...h, name: text.slice(h.from + 1, h.to - 1) } }
/** The engine counts letters, the browser counts pairs. */
export const unit = (text: string, at: number) => Array.from(text).slice(0, at).join('').length

/** Outside of braces and quotes, from the start to the cursor. */
type Token = { t: 'word' | 'field' | 'text' | 'open' | 'close' | 'comma' | 'other'; s: string; from: number; done: boolean }
export function tokens(text: string): Token[] {
  const out: Token[] = []; let i = 0; const push = (t: Token['t'], to: number, done = true) => { out.push({ t, s: text.slice(i, to), from: i, done }); i = to }
  while (i < text.length) {
    const c = text[i]!; if (/\s/.test(c)) { i++; continue }
    if (c === '{') { const e = text.indexOf('}', i); push('field', e < 0 ? text.length : e + 1, e >= 0); continue }
    if (c === '"' || c === "'") { let j = i + 1; while (j < text.length && text[j] !== c) j += text[j] === '\\' ? 2 : 1; push('text', Math.min(j + 1, text.length), j < text.length); continue }
    if (c === '‹') { const e = text.indexOf('›', i); push('other', e < 0 ? text.length : e + 1); continue }
    const w = /^[\p{L}_][\p{L}\p{N}_]*/u.exec(text.slice(i)); if (w) { push('word', i + w[0].length); continue }
    push(c === '(' ? 'open' : c === ')' ? 'close' : c === ',' ? 'comma' : 'other', i + 1)
  }
  return out
}
/** The function around the cursor and which of its slots is being filled. */
export function around(text: string, at: number, fns: Fn[]): { fn: Fn; index: number; slot?: Slot } | null {
  const stack: { name: string | null; index: number }[] = [], l = tokens(text.slice(0, at)); l.forEach((k, i) => { const p = l[i - 1]; if (k.t === 'open') stack.push({ name: p?.t === 'word' ? p.s.toUpperCase() : null, index: 0 }); else if (k.t === 'close') stack.pop(); else if (k.t === 'comma' && stack.length) stack.at(-1)!.index++ })
  const top = stack.at(-1), fn = top?.name ? fns.find((f) => f.name === top.name || f.also.includes(top.name!)) : undefined; if (!fn || !top) return null
  return { fn, index: top.index, slot: slotAt(fn, top.index) }
}
/** Slots that repeat go round: in SWITCH, case and answer take turns. */
export function slotAt(fn: Fn, i: number): Slot | undefined { if (i < fn.slots.length) return fn.slots[i]; const n = fn.slots.length; if (!fn.slots.at(-1)?.repeats) return undefined; return n > 2 ? fn.slots[1 + ((i - 1) % (n - 1))] : n === 2 && fn.slots[1]!.name === 'then' ? fn.slots[i % 2] : fn.slots[n - 1] }
/** The piece being typed at the cursor, if it can be completed. */
export function typing(text: string, at: number): (Span & { q: string; field: boolean }) | null {
  const k = tokens(text.slice(0, at)).at(-1); if (!k || k.from + k.s.length !== at) return null
  if (k.t === 'field' && !k.done) { const e = /^[^{}]*\}/.exec(text.slice(at)); return { from: k.from, to: e ? at + e[0].length : at, q: k.s.slice(1).trim(), field: true } }
  if (k.t !== 'word') return null; const rest = /^[\p{L}\p{N}_]*/u.exec(text.slice(at))![0]; return { from: k.from, to: at + rest.length, q: k.s, field: false }
}
/** `DATE_DIFF(‹from›, ‹to›, ‹unit›)`: slots that can be left out are left out. */
export const written = (f: Fn) => `${f.name}(${f.slots.filter((s) => !s.optional).map((s) => (s.kind === 'unit' ? '"days"' : hole(s.name))).join(', ')})`
/** A field's words, as a formula names it. A name that would break the braces gives way to its key. */
export const named = (f: { key: string; label: string }) => `{${/[{}#]/.test(f.label) ? f.key : f.label}}`
export type Edit = { text: string; select: Span }
/** Puts a piece in place of a stretch, and marks the first slot in it. */
export function put(text: string, at: Span, piece: string): Edit { const out = text.slice(0, at.from) + piece + text.slice(at.to), h = /‹[^‹›]*›/.exec(piece), end = at.from + piece.length; return { text: out, select: h ? { from: at.from + h.index, to: at.from + h.index + h[0].length } : { from: end, to: end } } }

const GIVES: Record<string, string> = { number: 'number', date: 'date', yes_no: 'yes_no', text: 'text', option: 'text', person: 'text', record: 'text', list: 'list' }
/** How well something fits a slot: 2 is exactly, 1 is possible, 0 is not. */
export function suits(gives: string, slot?: string): 0 | 1 | 2 { const g = GIVES[gives] ?? gives; if (!slot || slot === 'any') return 1; if (g === slot) return 2; if (g === 'any') return 1; return slot === 'text' ? 1 : 0 }
/** What was typed against a name: 3 begins with it, 2 a word of it does, 1 it holds it, 0 it doesn't. */
export function match(name: string, q: string): number { const n = name.toLowerCase(), x = q.toLowerCase(); return !x ? 1 : n.startsWith(x) ? 3 : n.split(/[\s_›.]+/).some((w) => w.startsWith(x)) ? 2 : n.includes(x) ? 1 : 0 }
export const keyFor = (name: string, taken: string[]) => { let k = name.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 40) || 'formula'; if (/^\d/.test(k)) k = `f_${k}`; if (!taken.includes(k)) return k; let i = 2; while (taken.includes(`${k}_${i}`)) i++; return `${k}_${i}` }
/** Typing `)` before one that closes what is open. */
export const stepsOver = (text: string, from: number, to: number) => { const n = (t: string) => tokens(text).filter((k) => k.t === t).length; return from === to && tokens(text).some((k) => k.t === 'close' && k.from === from) && n('close') >= n('open') }
