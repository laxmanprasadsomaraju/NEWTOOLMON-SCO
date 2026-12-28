/** Document arithmetic, mirroring crates/core/src/money.rs so the editor shows what the server will store.
 *  Integer (BigInt) maths: 1.005 must round to 1.01, which binary floats get wrong. The server's figures always win. */
export type Line = {
  key: string; id?: string; section: string | null; name: string; description: string | null
  product_id: string | null; job_role_id: string | null; phase_id: string | null; ledger_account_id: string | null; supplier_id: string | null
  quantity: number; unit: string; unit_price: number; unit_cost: number; discount_pct: number; tax_rate: number; hours: number; optional: boolean; selected: boolean
  _labels?: Record<string, string>
}
export type LineTotal = { amount: number; net: number; tax: number; cost: number; counts: boolean }
export type Totals = { lines: LineTotal[]; gross: number; discount: number; subtotal: number; tax_total: number; total: number; cost_total: number; margin: number; margin_pct: number | null; hours: number; taxes: { rate: number; net: number; tax: number }[]; optional_total: number }

type Priced = Pick<Line, 'quantity' | 'unit_price' | 'unit_cost' | 'discount_pct' | 'tax_rate' | 'hours' | 'optional' | 'selected'>
const DP = 4, HUNDRED = 100n * 10n ** BigInt(DP)
/** A number as an integer count of 1/10⁴ths, the finest step any input column stores. */
const fixed = (v: number): bigint => { const n = Number.isFinite(v) ? Math.max(-1e14, Math.min(1e14, v)) : 0; return BigInt(n.toFixed(DP).replace('.', '')) }
/** Divides, rounding half away from zero. */
/** Quantities carry eight decimals: ten minutes is 0.16666667 h. */
const QDP = 8, exact = (v: number): bigint => BigInt((Number.isFinite(v) ? Math.max(-1e12, Math.min(1e12, v)) : 0).toFixed(QDP).replace('.', ''))
const div = (n: bigint, d: bigint) => { const neg = n < 0n, a = neg ? -n : n, q = (a * 2n + d) / (d * 2n); return neg ? -q : q }
const p10 = (n: number) => 10n ** BigInt(n)
const cents = (c: bigint) => Number(c) / 100
export const round2 = (v: number) => cents(div(BigInt((Number.isFinite(v) ? v : 0).toFixed(8).replace('.', '')), p10(6)))

export function totals(lines: Priced[], documentDiscount: number): Totals {
  const out: LineTotal[] = []; let gross = 0n, sub = 0n, tax = 0n, cost = 0n, hours = 0n, optional = 0n
  const rates = new Map<number, { net: bigint; tax: bigint }>()
  for (const l of lines) {
    const q = exact(l.quantity)
    // Bring q·p·(100−d)/100 to cents.
    const amount = div(q * fixed(l.unit_price) * (HUNDRED - fixed(l.discount_pct)), HUNDRED * p10(QDP + DP - 2))
    // The document discount lowers charges only: deductions and credits are already net.
    const net = amount > 0n ? div(amount * (HUNDRED - fixed(documentDiscount)), HUNDRED) : amount
    const t = div(net * fixed(l.tax_rate), HUNDRED), c = div(q * fixed(l.unit_cost), p10(QDP + DP - 2)), counts = !l.optional || l.selected
    out.push({ amount: cents(amount), net: cents(net), tax: cents(t), cost: cents(c), counts })
    if (!counts) { optional += net; continue }
    gross += amount; sub += net; tax += t; cost += c; hours += fixed(l.hours)
    const r = rates.get(l.tax_rate) ?? { net: 0n, tax: 0n }; r.net += net; r.tax += t; rates.set(l.tax_rate, r)
  }
  return {
    lines: out, gross: cents(gross), discount: cents(gross - sub), subtotal: cents(sub), tax_total: cents(tax), total: cents(sub + tax), cost_total: cents(cost), margin: cents(sub - cost), margin_pct: sub === 0n ? null : (Number(sub - cost) / Number(sub)) * 100, hours: Number(hours) / 1e4,
    taxes: [...rates].filter(([r]) => r !== 0).sort((a, b) => a[0] - b[0]).map(([rate, r]) => ({ rate, net: cents(r.net), tax: cents(r.tax) })), optional_total: cents(optional),
  }
}

let seq = 0
export const blankLine = (p: Partial<Line> = {}): Line => ({ section: null, name: '', description: null, product_id: null, job_role_id: null, phase_id: null, ledger_account_id: null, supplier_id: null, quantity: 1, unit: 'pc', unit_price: 0, unit_cost: 0, discount_pct: 0, tax_rate: 0, hours: 0, optional: false, selected: true, ...p, key: `l${++seq}` })
/** API row → editable line. Decimals may arrive as strings from older servers. */
export const fromRow = (r: Record<string, any>): Line => { // eslint-disable-line @typescript-eslint/no-explicit-any
  const n = (v: unknown) => Number(v ?? 0) || 0
  return blankLine({ id: r.id, section: r.section || null, name: r.name ?? '', description: r.description || null, product_id: r.product_id ?? null, job_role_id: r.job_role_id ?? null, phase_id: r.phase_id ?? null, ledger_account_id: r.ledger_account_id ?? null, supplier_id: r.supplier_id ?? null, quantity: n(r.quantity), unit: r.unit ?? 'pc', unit_price: n(r.unit_price), unit_cost: n(r.unit_cost), discount_pct: n(r.discount_pct), tax_rate: n(r.tax_rate), hours: n(r.hours), optional: !!r.optional, selected: r.selected !== false, _labels: r._labels })
}
export const isEmptyLine = (l: Line) => !l.name.trim() && !l.unit_price && !l.unit_cost && !l.description && !l.product_id && !l.job_role_id
/** What PUT /documents/{id}/lines receives. Untouched blank rows are an editing aid, not data. */
export const toPayload = (lines: Line[]) => lines.filter((l) => !isEmptyLine(l)).map(({ key: _k, _labels, ...l }, i) => ({ ...l, position: i + 1 }))
/** Two people edited the same lines: their changes stay, ours go on top, field by field. `base` is what both started from. */
export function mergeLines(base: Line[], mine: Line[], theirs: Line[]): Line[] {
  const by = (l: Line[]) => new Map(l.filter((x) => x.id).map((x) => [x.id!, x])), b = by(base), t = by(theirs), m = by(mine)
  const kept = mine.flatMap((l) => {
    if (!l.id) return [l]
    const was = b.get(l.id), now = t.get(l.id); if (!was) return [l]
    const ours = Object.fromEntries(Object.entries(l).filter(([k, v]) => k !== '_labels' && v !== was[k as keyof Line]))
    if (now) return [{ ...now, ...ours, key: l.key }]
    return Object.keys(ours).some((k) => k !== 'key') ? [{ ...l, id: undefined }] : [] // removed there: only what we were working on comes back
  })
  return [...kept, ...theirs.filter((l) => l.id && !b.has(l.id) && !m.has(l.id))]
}
export const isTime = (unit: string) => /^(h|hr|hrs|hour|hours)$/i.test(unit.trim())
/** Hours follow the quantity of hourly lines until someone sets them apart. */
export function edit(l: Line, p: Partial<Line>): Line { const n = { ...l, ...p }; if ('hours' in p) return n; if (isTime(n.unit) && ('unit' in p || ('quantity' in p && l.hours === l.quantity))) n.hours = Math.max(0, n.quantity); else if ('unit' in p && isTime(l.unit)) n.hours = 0; return n }

/** Moves a line one step; crossing a section boundary joins that section instead of swapping rows. */
export function moveLine(lines: Line[], i: number, by: -1 | 1): Line[] {
  const l = lines[i], j = i + by; if (!l) return lines
  const other = lines[j]; if (!other) return by === -1 && l.section ? lines.map((x, k) => (k === i ? { ...x, section: null } : x)) : lines
  if (other.section !== l.section) return lines.map((x, k) => (k === i ? { ...x, section: other.section } : x))
  const n = [...lines]; n[i] = other; n[j] = l; return n
}
export function dropLine(lines: Line[], from: number, to: number): Line[] { const l = lines[from], t = lines[to]; if (!l || !t || from === to) return lines; const n = lines.filter((_, i) => i !== from); n.splice(to, 0, { ...l, section: t.section }); return n }
/** Runs of consecutive lines that share a section. */
export function sections(lines: Line[]): { section: string | null; from: number; to: number }[] { const out: { section: string | null; from: number; to: number }[] = []; lines.forEach((l, i) => { const last = out.at(-1); if (last && last.section === l.section) last.to = i; else out.push({ section: l.section, from: i, to: i }) }); return out }
export const nextSection = (lines: Line[], base = 'Section') => { const used = new Set(lines.map((l) => l.section)); let i = 1; while (used.has(`${base} ${i}`)) i++; return `${base} ${i}` }

type Rate = { rate_card_id: string; job_role_id: string | null; user_id: string | null; work_type_id: string | null; job_level_id?: string | null; hourly: number }
type Card = { id: string; company_id: string | null; is_default: boolean; currency: string | null }
/** Hourly price for a role: the client's own rate card, then the default card, then the role. Prices are in base currency unless a card says otherwise. */
export function roleRate(role: { id: string; bill_rate?: number | null }, cards: Card[], rates: Rate[], company: string | null, currency: string, base: string, fx: number): number {
  const order = [...cards.filter((c) => company && c.company_id === company), ...cards.filter((c) => !c.company_id && c.is_default)]
  for (const c of order) {
    const r = rates.find((x) => x.rate_card_id === c.id && x.job_role_id === role.id && !x.user_id && !x.work_type_id && !x.job_level_id); if (!r) continue
    const cur = c.currency || base; if (cur === currency) return Number(r.hourly)
    if (cur === base) return toCurrency(Number(r.hourly), currency, base, fx) // a card in a third currency has no rate here, so keep looking
  }
  return toCurrency(Number(role.bill_rate ?? 0), currency, base, fx)
}
/** Base-currency amount expressed in the document's currency (fx = base per unit of that currency). */
export const toCurrency = (v: number, currency: string, base: string, fx: number) => (currency === base || !fx ? v : Math.round((v / fx) * 1e4) / 1e4)
/** Reads a typed amount in either notation: 1,234.50 · 1.234,50 · 12,5 · -3. Null when it isn't a number. */
export function parseNum(s: string): number | null {
  let t = s.replace(/[\s\u00a0'’]/g, ''); if (!t) return 0
  const c = t.lastIndexOf(','), d = t.lastIndexOf('.')
  if (c >= 0 && d >= 0) t = c > d ? t.replace(/\./g, '').replace(',', '.') : t.replace(/,/g, '')
  else if (c >= 0) t = /^-?[1-9]\d{0,2}(,\d{3})+$/.test(t) ? t.replace(/,/g, '') : t.replace(',', '.')
  return /^-?(\d+\.?\d*|\.\d+)$/.test(t) ? Number(t) : null
}
