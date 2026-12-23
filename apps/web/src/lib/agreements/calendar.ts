import type { Row } from '@/lib/api'
export type Moment = { key: string; on: string; what: string; title: string; agreement: string; obligation?: string }
/** The dates that matter after signing: last day to give notice, the end or renewal, and what each side promised. */
export function contractDates(agreements: Row[], obligations: Row[], until: string): Moment[] {
  const out: Moment[] = []
  for (const a of agreements) {
    if (!a.end_date) continue; const base = { title: a.title as string, agreement: a.id }
    if (a.notice_days) { const d = new Date(`${a.end_date}T00:00:00Z`); d.setUTCDate(d.getUTCDate() - Number(a.notice_days)); out.push({ ...base, key: `n${a.id}`, on: d.toISOString().slice(0, 10), what: a.auto_renew ? 'Last day to stop the renewal' : 'Last day to give notice' }) }
    out.push({ ...base, key: `e${a.id}`, on: a.end_date, what: a.auto_renew ? `Renews${a.renewal_months ? ` for ${a.renewal_months} months` : ''}` : 'Ends' })
  }
  for (const o of obligations) if (o.due_date) out.push({ key: `o${o.id}`, on: o.due_date, what: o.title, title: o._labels?.agreement_id ?? 'Agreement', agreement: o.agreement_id, obligation: o.id })
  return out.filter((x) => x.on <= until).sort((x, y) => x.on.localeCompare(y.on))
}
