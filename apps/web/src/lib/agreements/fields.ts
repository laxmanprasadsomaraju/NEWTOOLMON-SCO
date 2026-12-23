import type { Condition, Field, FieldKind, Recipient } from './types'
/** Every kind of field: what it is called and how large it starts, in PDF points. */
export const KIND: Record<FieldKind, { label: string; size: [number, number]; icon: string; group: 'sign' | 'about' | 'ask' }> = {
  signature: { label: 'Signature', size: [180, 46], icon: 'signature', group: 'sign' }, initials: { label: 'Initials', size: [64, 40], icon: 'pen-line', group: 'sign' }, date: { label: 'Date signed', size: [110, 22], icon: 'calendar', group: 'sign' },
  full_name: { label: 'Full name', size: [160, 22], icon: 'user', group: 'about' }, email: { label: 'Email', size: [190, 22], icon: 'at-sign', group: 'about' }, company: { label: 'Company', size: [160, 22], icon: 'building-2', group: 'about' }, phone: { label: 'Phone', size: [130, 22], icon: 'phone', group: 'about' },
  text: { label: 'Text', size: [160, 22], icon: 'type', group: 'ask' }, long_text: { label: 'Long text', size: [260, 66], icon: 'text', group: 'ask' }, number: { label: 'Number', size: [90, 22], icon: 'hash', group: 'ask' }, checkbox: { label: 'Checkbox', size: [16, 16], icon: 'square-check', group: 'ask' },
  radio: { label: 'One of several', size: [170, 54], icon: 'circle-dot', group: 'ask' }, select: { label: 'List', size: [140, 22], icon: 'chevrons-up-down', group: 'ask' }, multi_select: { label: 'Several of a list', size: [170, 54], icon: 'list-checks', group: 'ask' },
  image: { label: 'Image', size: [120, 80], icon: 'image', group: 'ask' }, stamp: { label: 'Stamp', size: [100, 70], icon: 'stamp', group: 'sign' }, file: { label: 'File', size: [170, 22], icon: 'paperclip', group: 'ask' },
}
export const KINDS = Object.keys(KIND) as FieldKind[]
export const needsOptions = (k: FieldKind) => k === 'radio' || k === 'select' || k === 'multi_select'
export const isSignature = (k: FieldKind) => k === 'signature' || k === 'initials'
/** One colour per person, so it is clear at a glance who fills what. */
export const PEOPLE = ['#2f7de1', '#c2571a', '#0f6b56', '#8a4fd0', '#d13f7f', '#b98900', '#1a97a6', '#c4342d']
export const personColor = (id: string | null | undefined, people: { id: string }[]) => { const i = people.findIndex((p) => p.id === id); return i < 0 ? '#6f7872' : PEOPLE[i % PEOPLE.length]! }
export const signers = <T extends Pick<Recipient, 'role'>>(r: T[]) => r.filter((x) => x.role === 'signer' || x.role === 'approver')

export type Box = { x: number; y: number; w: number; h: number }
const MIN = 0.008
export const clamp = (b: Box): Box => { const w = Math.min(1, Math.max(MIN, b.w)), h = Math.min(1, Math.max(MIN, b.h)); return { w, h, x: Math.min(1 - w, Math.max(0, b.x)), y: Math.min(1 - h, Math.max(0, b.y)) } }
/** Resizing keeps the top left corner still, so growing past the edge stops there. */
export const resize = (b: Box, dw: number, dh: number): Box => ({ ...b, w: Math.min(1 - b.x, Math.max(MIN, b.w + dw)), h: Math.min(1 - b.y, Math.max(MIN, b.h + dh)) })
/** Pulls a box onto the edges and centres of others when it is close, and says where the guides go. */
export function snap(b: Box, others: Box[], tx: number, ty: number): { box: Box; gx: number | null; gy: number | null } {
  const best = (mine: number[], theirs: number[], t: number) => { let d = t, at: number | null = null, off = 0; for (const m of mine) for (const o of theirs) if (Math.abs(o - m) < d) { d = Math.abs(o - m); at = o; off = o - m } return { at, off } }
  const x = best([b.x, b.x + b.w / 2, b.x + b.w], others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w]), tx), y = best([b.y, b.y + b.h / 2, b.y + b.h], others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h]), ty)
  return { box: clamp({ ...b, x: b.x + x.off, y: b.y + y.off }), gx: x.at, gy: y.at }
}
/** First free spot below what is already on the page, for fields added without pointing. */
export function freeSpot(b: Box, others: Box[]): Box {
  let y = b.y; const hit = (yy: number) => others.some((o) => b.x < o.x + o.w && b.x + b.w > o.x && yy < o.y + o.h && yy + b.h > o.y)
  for (let i = 0; i < 80 && hit(y); i++) { y += Math.max(b.h, 0.02) + 0.008; if (y + b.h > 0.98) y = 0.04 }
  return clamp({ ...b, y })
}

export const isEmpty = (v: unknown) => v === null || v === undefined || v === '' || v === false || (Array.isArray(v) && !v.length)
export const optionsOf = (f: Pick<Field, 'options'>) => (f.options ?? []).map((o) => (typeof o === 'string' ? { value: o, label: o } : { value: o.id, label: o.label ?? o.id }))
/** Whether a field applies. Mirrors `applies` in the engine: an answer in a hidden field counts as empty, and a circle never applies. */
export function visible(f: Pick<Field, 'id' | 'condition'>, all: Field[], values: Record<string, unknown>, seen: string[] = []): boolean {
  const c: Condition | null | undefined = f.condition; if (!c?.field_id) return true; if (seen.includes(f.id)) return false
  const on = all.find((x) => x.id === c.field_id); if (!on) return false
  const v = visible(on, all, values, [...seen, f.id]) ? values[on.id] : null, text = (x: unknown) => (x === null || x === undefined ? '' : String(x).trim().toLowerCase()), want = text(c.value), same = isEmpty(v) && on.kind === 'checkbox' ? want === 'false' : text(v) === want
  switch (c.op) {
    case 'equals': return same; case 'not_equals': return !same; case 'filled': return !isEmpty(v); case 'empty': return isEmpty(v); case 'contains': return Array.isArray(v) ? v.some((x) => text(x) === want) : text(v).includes(want)
    default: { const a = Number(v), b = Number(c.value); return !isEmpty(v) && Number.isFinite(a) && Number.isFinite(b) && (c.op === 'greater' ? a > b : a < b) }
  }
}
export type Fault = 'required' | 'email' | 'number' | 'phone' | 'min' | 'max' | 'pattern'
/** What is wrong with a value, or null. Signatures are checked where they are made. */
export function fault(f: Field, v: unknown): Fault | null {
  if (isEmpty(v)) return f.required ? 'required' : null
  const s = String(v), r = f.validation ?? {}
  if (f.kind === 'email' && !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(s)) return 'email'
  if (f.kind === 'phone' && !/^\+?[\d\s().-]{5,24}$/.test(s)) return 'phone'
  if (f.kind === 'number') { const n = Number(s); if (!Number.isFinite(n)) return 'number'; if (r.min != null && n < r.min) return 'min'; if (r.max != null && n > r.max) return 'max'; return null }
  if (['text', 'long_text', 'full_name', 'company'].includes(f.kind)) { if (r.min != null && s.length < r.min) return 'min'; if (r.max != null && s.length > r.max) return 'max'; if (r.pattern && s.length < 2000) { try { if (!new RegExp(`^(?:${r.pattern})$`, 'u').test(s)) return 'pattern' } catch { return null } } }
  return null
}
/** The order a person is led through their fields: down the pages, then as listed. */
export const inOrder = (a: Field[]) => [...a].sort((p, q) => (p.page ?? 0) - (q.page ?? 0) || (p.page ? Math.round(((p.y ?? 0) - (q.y ?? 0)) * 50) || (p.x ?? 0) - (q.x ?? 0) : 0) || (p.position ?? 0) - (q.position ?? 0))
