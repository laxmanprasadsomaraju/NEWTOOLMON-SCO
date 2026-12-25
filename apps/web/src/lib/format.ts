import { format, formatDistanceToNowStrict, isValid, parseISO } from 'date-fns'
import { clsx, type ClassValue } from 'clsx'
import { twMerge } from 'tailwind-merge'
export const cn = (...c: ClassValue[]) => twMerge(clsx(c))
export function money(v: unknown, currency = 'USD', opts: Intl.NumberFormatOptions = {}) { const n = Number(v ?? 0) || 0; try { return new Intl.NumberFormat(undefined, { style: 'currency', currency, ...opts }).format(n) } catch { return `${n.toFixed(2)} ${currency}` } }
export const compactMoney = (v: unknown, c = 'USD') => money(v, c, { notation: 'compact', maximumFractionDigits: 1, minimumFractionDigits: 0 })
export const num = (v: unknown, d = 2) => new Intl.NumberFormat(undefined, { maximumFractionDigits: d }).format(Number(v ?? 0))
export const pct = (v: unknown, d = 1) => `${num(v, d)}%`
export function hm(minutes: unknown) { const m = Math.round(Number(minutes ?? 0)); return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}` }
/** Reads "1:30", "1.5", "1h 30m", "90m" as minutes. */
export function parseDuration(s: string): number | null {
  const t = s.trim().toLowerCase().replace(',', '.'); if (!t) return 0
  let m = t.match(/^(\d+):([0-5]?\d)$/); if (m) return +m[1] * 60 + +m[2]
  m = t.match(/^(?:(\d+(?:\.\d+)?)\s*h)?\s*(?:(\d+)\s*m(?:in)?)?$/) ?? t.match(/^(\d+)\s*h\s*([0-5]?\d)$/); if (m && (m[1] || m[2])) return Math.round(+(m[1] ?? 0) * 60 + +(m[2] ?? 0))
  return /^\d*\.?\d+$/.test(t) ? Math.round(+t * 60) : null
}
const d = (v?: string | Date | null) => { if (!v) return null; const x = typeof v === 'string' ? parseISO(v) : v; return isValid(x) ? x : null }
export const date = (v?: string | Date | null, f = 'd MMM yyyy') => { const x = d(v); return x ? format(x, f) : '' }
/** Dates inside a text, as lines made from hours have them, the way people write them. The text itself stays as it is. */
export const datesIn = (v?: string | null) => (v ?? '').replace(/\b\d{4}-\d{2}-\d{2}\b/g, (x) => date(x) || x)
export const shortDate = (v?: string | Date | null) => { const x = d(v); return x ? format(x, x.getFullYear() === new Date().getFullYear() ? 'd MMM' : 'd MMM yyyy') : '' }
export const ago = (v?: string | null) => { const x = d(v); return x ? formatDistanceToNowStrict(x, { addSuffix: true }) : '' }
export const iso = (x: Date) => format(x, 'yyyy-MM-dd')
export const human = (s: string) => { const t = s.replace(/_id$/, '').replace(/[_-]/g, ' '); return t.charAt(0).toUpperCase() + t.slice(1) }
export const initials = (n: string) => n.split(/\s+/).filter(Boolean).slice(0, 2).map((x) => x[0]!.toUpperCase()).join('')
/** Categorical hues that stay distinguishable from each other and legible through `.pill`. */
export const HUES = ['#0f6b56', '#2f7de1', '#c2571a', '#8a4fd0', '#d13f7f', '#b98900', '#1a97a6', '#c4342d', '#5a8f1f', '#5b6ad6', '#8b6a4f', '#6f7872']
export const hueFor = (s: string) => HUES[[...s].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7) % (HUES.length - 1)]!
/** Domain statuses → colour, shared by every list, badge and chart. */
export const STATUS: Record<string, string> = { draft: '#6f7872', pending_approval: '#b98900', approved: '#1a97a6', sent: '#2f7de1', viewed: '#5b6ad6', accepted: '#1f9d57', declined: '#c4342d', partially_paid: '#b98900', paid: '#1f9d57', overdue: '#c4342d', void: '#8b8d98', received: '#1a97a6', closed: '#6f7872', active: '#1f9d57', planned: '#2f7de1', on_hold: '#b98900', completed: '#0f6b56', cancelled: '#8b8d98', on_track: '#1f9d57', at_risk: '#b98900', off_track: '#c4342d', done: '#0f6b56', open: '#2f7de1', won: '#1f9d57', lost: '#c4342d', submitted: '#2f7de1', rejected: '#c4342d', reimbursed: '#0f6b56', requested: '#b98900', confirmed: '#1f9d57', invoiced: '#5b6ad6', mitigating: '#b98900' }
