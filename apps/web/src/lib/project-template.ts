import { dayIndex, shift } from './planner'
export type TemplatePhase = { name: string; offset_days?: number; duration_days?: number; budget_hours?: number; milestone?: boolean; tasks?: { name: string; hours?: number }[] }
export type PhaseDraft = { name: string; start_date: string | null; due_date: string | null; budget_hours: number | null; is_milestone: boolean; position: number }
type Row = Record<string, unknown>
/** Phases with dates, counted from the day the project starts. */
export function phasesFrom(list: TemplatePhase[], start: string | null): PhaseDraft[] {
  return list.filter((p) => p.name?.trim()).map((p, i) => {
    const at = start && p.offset_days !== undefined ? shift(start, p.offset_days) : null, days = p.milestone ? 1 : p.duration_days
    return { name: p.name.trim(), start_date: at, due_date: at && days ? shift(at, Math.max(1, days) - 1) : at, budget_hours: p.budget_hours ?? null, is_milestone: !!p.milestone, position: i + 1 }
  })
}
/** The reverse: a project's phases as offsets, so the plan can start on any date. */
export function toTemplate(phases: Row[], start: string | null): TemplatePhase[] {
  const zero = start ?? phases.map((p) => p.start_date as string | null).filter(Boolean).sort()[0] ?? null
  return phases.map((p) => { const a = (p.start_date ?? p.due_date) as string | null, b = p.due_date as string | null; return { name: String(p.name), ...(zero && a && { offset_days: Math.max(0, dayIndex(zero, a)) }), ...(a && b && { duration_days: Math.max(1, dayIndex(a, b) + 1) }), ...(p.budget_hours ? { budget_hours: Number(p.budget_hours) } : {}), ...(p.is_milestone ? { milestone: true } : {}) } })
}
/** Running total of hours per period with the budget as a flat reference. */
export function burn(rows: { name: string; hours: number }[], budget: number | null) { let sum = 0; return [...rows].sort((a, b) => a.name.localeCompare(b.name)).map((r) => ({ week: r.name, hours: Math.round((sum += Number(r.hours)) * 100) / 100, ...(budget ? { budget } : {}) })) }
