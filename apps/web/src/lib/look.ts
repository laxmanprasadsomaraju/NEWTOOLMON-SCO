/** How a chart is drawn. The engine checks the same description (`insight/look.rs`); this turns it into colours, labels and numbers. */
import type { TableView } from './arrange'
import { hm, money, num } from './format'

export type Rule = { op: 'gt' | 'gte' | 'lt' | 'lte' | 'eq' | 'between'; value: number; to?: number; color: string; label?: string }
export type NumberFormat = 'number' | 'money' | 'percent' | 'minutes' | 'hours'
export type ColumnLook = { key: string; label?: string; hide?: boolean; width?: number; align?: 'left' | 'center' | 'right'; format?: NumberFormat | 'text'; decimals?: number; total?: 'auto' | 'sum' | 'avg' | 'min' | 'max' | 'none'; bars?: boolean; rules?: Rule[] }
export type PaletteKey = 'standard' | 'vivid' | 'calm' | 'earth' | 'strong' | 'one' | 'own'
export type Density = 'compact' | 'normal' | 'roomy'
export type AxisLook = { show?: boolean; title?: string; grid?: boolean }
export type Look = {
  title?: string; subtitle?: string; note?: string; align?: 'left' | 'center' | 'right'
  palette?: PaletteKey | `brand:${string}`; own?: string[]; color?: string; color_by?: 'auto' | 'one' | 'group' | 'status' | 'rules'; series?: Record<string, string>; values?: Record<string, string>; rules?: Rule[]
  labels?: { show?: 'auto' | 'all' | 'ends' | 'largest' | 'off'; value?: boolean; share?: boolean; name?: boolean; place?: 'auto' | 'end' | 'inside' | 'base' | 'center'; size?: 'small' | 'normal' | 'large' }
  number?: { format?: NumberFormat; decimals?: number; compact?: boolean; prefix?: string; suffix?: string }
  legend?: { place?: 'auto' | 'top' | 'bottom' | 'left' | 'right' | 'off'; align?: 'left' | 'center' | 'right' }
  group_axis?: AxisLook & { angle?: 'auto' | 'flat' | 'slanted' | 'upright' }; value_axis?: AxisLook & { min?: number; max?: number; scale?: 'linear' | 'log' }
  sort?: 'auto' | 'value' | '-value' | 'name' | '-name'; order?: unknown[]; top?: number; rest?: 'other' | 'hide'; most_series?: number
  curve?: 'straight' | 'smooth' | 'steps'; points?: boolean; gaps?: 'zero' | 'gap' | 'join'; totals?: boolean; bars?: 'thin' | 'normal' | 'wide'; corners?: 'round' | 'square'; bins?: number
  columns?: ColumnLook[]; density?: Density; /** What its table opens with. */ table?: TableView
}
/** What a dashboard sets for all its widgets. */
export type PageLook = { palette?: PaletteKey | `brand:${string}`; own?: string[]; values?: Record<string, string>; density?: Density; titles?: 'left' | 'center'; frames?: 'lines' | 'none' | 'shadow' }

/** [light, dark]. Each was checked by calculation in both themes: neighbours stay apart for people who see fewer colours, and every colour has 3:1 to the page. The order is part of that, so never cycle or reorder. */
export const PALETTES: Record<Exclude<PaletteKey, 'own'>, { label: string; about: string; colors: [string[], string[]] }> = {
  standard: { label: 'Standard', about: 'Six colours, the ones charts have always had', colors: [['#008a66', '#d9691e', '#2f7de1', '#b98900', '#8a4fd0', '#d13f7f'], ['#2fa583', '#d9732f', '#4a8fe8', '#b88a14', '#9a6ae0', '#d9558c']] },
  vivid: { label: 'Vivid', about: 'Eight clear colours', colors: [['#11a276', '#a24102', '#8e64e7', '#298806', '#e155a1', '#9e7b03', '#0776e2', '#e74e4c'], ['#00ba87', '#c85201', '#8560d6', '#4ca836', '#c7498e', '#9a7705', '#1d79de', '#cc4241']] },
  calm: { label: 'Calm', about: 'Eight muted colours', colors: [['#a25729', '#30a786', '#994b72', '#709546', '#816db8', '#ae882e', '#1c84b5', '#b1585a'], ['#a9633a', '#4eb393', '#a45a7f', '#86a961', '#9a87cf', '#b79445', '#378eba', '#ad5c5d']] },
  earth: { label: 'Earth', about: 'Eight warm, natural colours', colors: [['#7c4904', '#bb76b5', '#8e9939', '#923a3e', '#0f77ae', '#b58d2c', '#016944', '#d07a52'], ['#c48747', '#90538b', '#626b09', '#cc7475', '#54a4d9', '#83630c', '#55b083', '#9a502c']] },
  strong: { label: 'Strong', about: 'Eight colours far apart, for screens at a distance', colors: [['#f05811', '#4986fd', '#02853c', '#89209f', '#a3740a', '#623bc4', '#059096', '#b6043c'], ['#e3581f', '#3c76e9', '#05ae50', '#af53c3', '#a87806', '#7f62e1', '#1aadb4', '#d23d57']] },
  one: { label: 'One colour', about: 'Shades of one colour, for steps that have an order', colors: [['#0e3d7e', '#1b64be', '#338ced', '#84b9f3'], ['#cce3fd', '#84b9f3', '#338ced', '#1b64be']] },
}
export const OTHER = '#8b8d98', PAPER = ['#ffffff', '#0a0a0a'] as const
/** What the organisation calls its own. Admins define them once; the page hands them over when it learns who is here. */
export type Brand = { key: string; name: string; colors: string[] }
const brands = new Map<string, Brand>()
let known: Brand[] | undefined
export const setBrands = (l: Brand[] | undefined) => { if (l === known) return; known = l; brands.clear(); for (const b of l ?? []) brands.set(`brand:${b.key}`, b) }
/** The colours to take from, in order. A short list of one's own is filled up from the standard ones. */
export const paletteOf = (l: Pick<Look, 'palette' | 'own'>, dark: boolean): string[] => { const base = PALETTES.standard.colors[dark ? 1 : 0], own = l.palette === 'own' ? l.own : l.palette?.startsWith('brand:') ? brands.get(l.palette)?.colors : undefined; if (own?.length) return [...own.map((c) => visible(c, dark, 3)), ...base.filter((c) => !own.includes(c)).slice(0, Math.max(0, base.length - own.length))]; return PALETTES[(l.palette ?? 'standard') as 'standard']?.colors[dark ? 1 : 0] ?? base }

const channels = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)), light = (h: string) => { const [r, g, b] = channels(h).map((c) => { const x = c / 255; return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4 }); return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! }
export const isHex = (s: unknown): s is string => typeof s === 'string' && /^#[0-9a-f]{6}$/i.test(s)
export function contrast(a: string, b: string) { const [x, y] = [light(a), light(b)].sort((p, q) => q - p); return (x! + 0.05) / (y! + 0.05) }
/** Black or white, whichever reads better on this colour. */
export const inkOn = (c: string) => (isHex(c) ? (contrast(c, '#ffffff') >= contrast(c, '#0a0a0a') ? '#ffffff' : '#0a0a0a') : 'var(--on-accent)')
/** A picked colour, moved towards the ink only as far as it takes to be seen on this page at all. */
export function visible(c: string, dark: boolean, least = 1.6): string {
  if (!isHex(c)) return c; const paper = PAPER[dark ? 1 : 0], to = dark ? 255 : 0; let out = c
  for (let k = 0; k <= 1 && contrast(out, paper) < least; k += 0.05) out = `#${channels(c).map((x) => Math.round(x + (to - x) * k).toString(16).padStart(2, '0')).join('')}`
  return out
}
/** `share` of the way from the page to a colour, for steps of one hue. */
export const mix = (c: string, dark: boolean, share: number) => { const [a, b] = [channels(PAPER[dark ? 1 : 0]), channels(isHex(c) ? c : '#2f7de1')]; return `#${a.map((x, i) => Math.round(x + (b[i]! - x) * Math.max(0, Math.min(1, share))).toString(16).padStart(2, '0')).join('')}` }
/** One colour for every series asked for. Beyond the palette come paler versions, never the same colour twice. */
export function seats(l: Look, dark: boolean): string[] { const p = paletteOf(l, dark), n = l.most_series ?? 0; return n <= p.length ? p : [...p, ...Array.from({ length: n - p.length }, (_, i) => mix(p[i % p.length]!, dark, 0.55))] }
/** Picked colours that are hard to see on one of the two pages, in words. */
export const faint = (c: string): string | null => { if (!isHex(c)) return null; const [l, d] = PAPER.map((p) => contrast(c, p) < 3); return l && d ? 'Hard to see on any page' : l ? 'Hard to see on a light page' : d ? 'Hard to see on a dark page' : null }

/** Most points a line is drawn with. More would only paint over each other. */
export const POINTS = 400
/** Which of many points to draw: the first, the last, and the lowest and highest of every line in each stretch, so no peak is lost. */
export function thin(n: number, lines: (number | null | undefined)[][], most = POINTS): number[] {
  if (n <= Math.max(4, most)) return Array.from({ length: n }, (_, i) => i); const parts = Math.max(1, Math.floor((most - 2) / (2 * Math.max(1, lines.length)))), inner = n - 2, keep = new Set([0, n - 1])
  for (let k = 0; k < parts; k++) { const a = 1 + Math.floor((inner * k) / parts), z = 1 + Math.floor((inner * (k + 1)) / parts); for (const l of lines) { let lo = -1, hi = -1; for (let i = a; i < z; i++) { const v = l[i]; if (v === null || v === undefined) continue; if (lo < 0 || v < l[lo]!) lo = i; if (hi < 0 || v > l[hi]!) hi = i } if (lo >= 0) keep.add(lo).add(hi) } }
  return [...keep].sort((a, b) => a - b)
}

export const keyOf = (raw: unknown) => (raw === null || raw === undefined ? '' : String(raw))
export const fits = (r: Rule, v: number) => (r.op === 'gt' ? v > r.value : r.op === 'gte' ? v >= r.value : r.op === 'lt' ? v < r.value : r.op === 'lte' ? v <= r.value : r.op === 'eq' ? v === r.value : v >= r.value && v <= (r.to ?? r.value))
export const ruleFor = (rules: Rule[] | undefined, v: unknown) => (v === null || v === undefined || v === '' ? undefined : rules?.find((r) => fits(r, Number(v))))
/** Gives every value its place in the palette. The engine names the values that hold a place whatever a filter leaves over; others take what is free, in order. */
export function places(raws: unknown[], slots: unknown[] | undefined, size: number): Map<string, number> {
  const out = new Map<string, number>(), known = (slots ?? []).map(keyOf).slice(0, size), taken = new Set<number>(); for (const r of raws) { const i = known.indexOf(keyOf(r)); if (i >= 0) { out.set(keyOf(r), i); taken.add(i) } }
  let next = 0; const free = (avoid: Set<number>) => { while (avoid.has(next)) next++; return next }, held = new Set(known.map((_, i) => i))
  for (const r of raws) { const k = keyOf(r); if (out.has(k)) continue; let i = free(held); if (i >= size) { i = 0; while (taken.has(i) && i < size) i++ } out.set(k, i); taken.add(i); held.add(i) }
  return out
}
/** Colour of a mark. Picked for this value first, then for the dashboard, then by rule, then the value's own (a status), then its place in the palette. */
export type Mark = { raw?: unknown; value?: unknown; own?: string; place?: number; series?: boolean }
export function painter(look: Look, page: PageLook, dark: boolean, byGroup: boolean) {
  const pal = seats(look, dark), by = look.color_by ?? 'auto', v = (c: string) => visible(c, dark)
  return (m: Mark): string => {
    const k = keyOf(m.raw), picked = (m.series ? look.series?.[k] : look.values?.[k]) ?? page.values?.[k]; if (picked) return v(picked)
    const rule = by === 'rules' || (by === 'auto' && look.rules?.length && !m.series) ? ruleFor(look.rules, m.value) : undefined; if (rule) return v(rule.color)
    if (by === 'one') return look.color ? v(look.color) : pal[0]!
    if (m.own && by !== 'group' && by !== 'rules' && !look.palette) return isHex(m.own) ? v(m.own) : m.own
    if (m.own && by === 'status') return isHex(m.own) ? v(m.own) : m.own
    if (m.series || by === 'group' || byGroup) return m.place === undefined ? pal[0]! : pal[m.place] ?? OTHER
    return look.color ? v(look.color) : pal[0]!
  }
}

/** Writes a figure. `short` is for axes and labels, where room is scarce. */
export function written(v: unknown, f: string | undefined, currency: string, n: Look['number'] = {}, short = false): string {
  if (v === null || v === undefined || v === '') return '–'; const fmt = n.format ?? f, d = n.decimals, x = Number(v), brief = n.compact ?? short, opts = d === undefined ? {} : { minimumFractionDigits: d, maximumFractionDigits: d }
  let out: string
  if (fmt === 'text' || (typeof v === 'string' && Number.isNaN(x))) return String(v)
  else if (fmt === 'money') out = money(x, currency, brief ? { notation: 'compact', minimumFractionDigits: 0, maximumFractionDigits: 1, ...opts } : opts)
  else if (fmt === 'minutes') out = brief && Math.abs(x) >= 6000 ? `${num(x / 60, 0)} h` : x < 0 ? `-${hm(-x)}` : hm(x)
  else { const plain = brief && Math.abs(x) >= 10_000 ? new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1, ...opts }).format(x) : d === undefined ? num(x, fmt === 'hours' || fmt === 'percent' ? 1 : 2) : new Intl.NumberFormat(undefined, opts).format(x); out = fmt === 'percent' ? `${plain}%` : fmt === 'hours' ? `${plain} h` : plain }
  return `${n.prefix ?? ''}${out}${n.suffix ? ` ${n.suffix}` : ''}`
}
export type Line = { value?: number; of?: 'average' | 'median' | 'lowest' | 'highest'; label?: string; color?: string }
const NAMES = { average: 'Average', median: 'Middle', lowest: 'Lowest', highest: 'Highest' }
/** Lines across a chart, with the ones that depend on the figures worked out. */
export function linesOf(lines: Line[] | undefined, figures: number[]): { value: number; label: string; color?: string }[] {
  return (lines ?? []).flatMap((l) => { if (!l.of) return typeof l.value === 'number' && !Number.isNaN(l.value) ? [{ value: l.value, label: l.label ?? '', color: l.color }] : []; if (!figures.length) return []; const s = [...figures].sort((a, b) => a - b), m = s.length >> 1
    return [{ value: l.of === 'average' ? s.reduce((a, b) => a + b, 0) / s.length : l.of === 'median' ? (s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2) : l.of === 'lowest' ? s[0]! : s.at(-1)!, label: l.label || NAMES[l.of], color: l.color }] })
}
/** The dashboard's own colours and spacing under a widget's look. */
export const under = (page: PageLook, own: Look | undefined): Look => ({ ...(page.palette && { palette: page.palette, own: page.own }), ...(page.density && { density: page.density }), ...own })
/** Leaves out what is empty, so a look that was reset is as if it had never been. */
export function clean<T extends object>(l: T): T | undefined { const e = Object.entries(l).flatMap(([k, v]) => { if (v === undefined || v === null || v === '') return []; if (typeof v !== 'object') return [[k, v] as const]; if (Array.isArray(v)) return v.length ? [[k, v] as const] : []; const c = clean(v as object); return c ? [[k, c] as const] : [] }); return e.length ? (Object.fromEntries(e) as T) : undefined }
/** The part of a look that changes what the engine answers. Colours don't, so picking one never loads anything again. */
export const asked = (l: Look | undefined): Look | undefined => l && clean({ sort: l.sort, order: l.order, top: l.top, rest: l.rest, bins: l.bins, color_by: l.color_by === 'group' ? ('group' as const) : undefined, columns: l.columns?.map(({ key, label, hide, format }) => ({ key, label, hide, format })) })

/** Going back and forth through changes to a look. */
export type History<T> = { past: T[]; now: T; next: T[] }
export const begin = <T,>(now: T): History<T> => ({ past: [], now, next: [] })
export const step = <T,>(h: History<T>, now: T): History<T> => (JSON.stringify(now) === JSON.stringify(h.now) ? h : { past: [...h.past.slice(-49), h.now], now, next: [] })
export const back = <T,>(h: History<T>): History<T> => (h.past.length ? { past: h.past.slice(0, -1), now: h.past.at(-1)!, next: [h.now, ...h.next] } : h)
export const forth = <T,>(h: History<T>): History<T> => (h.next.length ? { past: [...h.past, h.now], now: h.next[0]!, next: h.next.slice(1) } : h)

const HOURS = [1, 2, 5, 10, 15, 30, 60, 120, 180, 300, 600]
/** Round steps between two figures. Time goes in whole hours, not in hundreds of minutes; what can only be counted goes in whole numbers. */
export function ticks(lo: number, hi: number, n = 5, format?: string, whole = false): number[] {
  if (!(hi > lo)) return [lo]; const raw = (hi - lo) / n, unit = format === 'minutes' && raw > 600 ? 60 : 1, r = raw / unit, p = 10 ** Math.floor(Math.log10(r)), s = (format === 'minutes' && raw <= 600 ? HOURS.find((x) => x >= raw)! : ([1, 2, 2.5, 5, 10].map((x) => x * p).find((x) => x >= r && (!whole || Number.isInteger(x))) ?? (whole ? 1 : 10 * p)) * unit), out: number[] = []
  for (let v = Math.ceil(lo / s) * s; v <= hi + s * 1e-6; v += s) out.push(Math.abs(v) < s * 1e-6 ? 0 : +v.toPrecision(12)); return out
}
/** The same steps, reaching around both ends, for an axis that starts and stops on one. */
export function around(lo: number, hi: number, n = 5, format?: string, whole = false): number[] { const t = ticks(lo, hi, n, format, whole), s = t.length > 1 ? t[1]! - t[0]! : hi - lo || 1; if (t[0]! > lo) t.unshift(+(t[0]! - s).toPrecision(12)); if (t.at(-1)! < hi) t.push(+(t.at(-1)! + s).toPrecision(12)); return t }
