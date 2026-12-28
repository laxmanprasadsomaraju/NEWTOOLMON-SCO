/** Changes to a plan while somebody writes it. Everything gives a new plan back, so that undo is only a list. */
import type { Content, Kind, Material, Phase, Step } from './lib'
import { embedFor } from '@/lib/embeds'

export const newId = () => crypto.randomUUID()
export const newStep = (p: Partial<Step> = {}): Step => ({ id: newId(), kind: 'do', title: '', required: true, who: { kind: 'newcomer' }, ...p })
export const find = (c: Content, id: string | null) => { for (const [p, ph] of c.phases.entries()) { const s = ph.steps.findIndex((x) => x.id === id); if (s >= 0) return { p, s, phase: ph, step: ph.steps[s]! } } return null }
export const patchStep = (c: Content, ids: string[], f: (s: Step) => Step): Content => ({ phases: c.phases.map((p) => (p.steps.some((s) => ids.includes(s.id)) ? { ...p, steps: p.steps.map((s) => (ids.includes(s.id) ? f(s) : s)) } : p)) })
export const patchPhase = (c: Content, id: string, x: Partial<Phase>): Content => ({ phases: c.phases.map((p) => (p.id === id ? { ...p, ...x } : p)) })
export const addSteps = (c: Content, phase: string, at: number, l: Step[]): Content => ({ phases: c.phases.map((p) => (p.id === phase ? { ...p, steps: [...p.steps.slice(0, at), ...l, ...p.steps.slice(at)] } : p)) })
export const without = (c: Content, ids: string[]): Content => ({ phases: c.phases.map((p) => (p.steps.some((s) => ids.includes(s.id)) ? { ...p, steps: p.steps.filter((s) => !ids.includes(s.id)) } : p)) })
/** Moves steps, in the order they stand in, so that the first one gets this place in the phase. */
export function move(c: Content, ids: string[], phase: string, at: number): Content { const l = c.phases.flatMap((p) => p.steps).filter((s) => ids.includes(s.id)), to = c.phases.find((p) => p.id === phase); if (!to || !l.length) return c; const n = without(c, ids), len = n.phases.find((p) => p.id === phase)!.steps.length; return addSteps(n, phase, Math.max(0, Math.min(at, len)), l) }
/** One place up or down, over the edge of a phase when there is one. */
export function nudge(c: Content, id: string, d: 1 | -1): Content { const f = find(c, id); if (!f) return c; const n = f.s + d; if (n >= 0 && n < f.phase.steps.length) return move(c, [id], f.phase.id, n); const p = c.phases[f.p + d]; return p ? move(c, [id], p.id, d > 0 ? 0 : p.steps.length) : c }
/** A copy with ids of its own. Two plans that both have it still count as one step for the person who follows both. */
export const copyStep = (s: Step): Step => ({ ...s, id: newId(), same_as: s.same_as ?? s.id, materials: s.materials?.map((m) => ({ ...m, id: newId() })), questions: s.questions?.map((q) => ({ ...q, id: newId(), options: q.options?.map((o) => ({ ...o, id: newId() })) })) })
export const duplicate = (c: Content, ids: string[]): Content => ({ phases: c.phases.map((p) => ({ ...p, steps: p.steps.flatMap((s) => (ids.includes(s.id) ? [s, { ...copyStep(s), same_as: undefined }] : [s])) })) })
export function copyPhase(c: Content, id: string): Content { return { phases: c.phases.flatMap((p) => (p.id === id ? [p, { ...p, id: newId(), name: `${p.name} (copy)`, steps: p.steps.map((s) => ({ ...copyStep(s), same_as: undefined })) }] : [p])) } }
export function movePhase(c: Content, id: string, to: number): Content { const p = c.phases.find((x) => x.id === id); if (!p) return c; const l = c.phases.filter((x) => x.id !== id); l.splice(Math.max(0, Math.min(to, l.length)), 0, p); return { phases: l } }

const VIDEO = /(^|\.)(youtube\.com|youtu\.be|youtube-nocookie\.com|vimeo\.com|loom\.com)$/
export function linkMaterial(url: string): Material | null { let u: URL; try { u = new URL(url.trim()) } catch { return null } if (!/^https?:$/.test(u.protocol)) return null; const video = VIDEO.test(u.hostname) || embedFor(u.href)?.kind === 'video'; return { id: newId(), kind: video ? 'video' : 'link', url: u.href, title: '' } }
/** Lines pasted from anywhere become steps: a bullet or number in front goes, an address in the line becomes its material. */
export function stepsFrom(text: string): Step[] {
  return text.split(/\r?\n/).map((l) => l.replace(/^\s*(?:[-*•–]|\d+[.)]|\[[ xX]?\]|[☐☑✓])\s*/, '').replace(/^\[[ xX]?\]\s*/, '').trim()).filter(Boolean).slice(0, 100).map((l) => {
    const url = /https?:\/\/\S+/.exec(l)?.[0]?.replace(/[).,;]+$/, ''), m = url ? linkMaterial(url) : null; if (!m) return newStep({ title: l.slice(0, 200) })
    const title = l.replace(url!, '').replace(/[\s:–-]+$/, '').replace(/^[\s:–-]+/, '').replace(/\(\)/g, '').trim(), kind: Kind = m.kind === 'video' ? 'watch' : 'read'
    return newStep({ kind, title: (title || `${kind === 'watch' ? 'Watch' : 'Read'} ${new URL(m.url!).hostname.replace(/^www\./, '')}`).slice(0, 200), materials: [m] }) })
}

/** What was before and what was undone. Typing in one place counts as one change. */
export type Past = { now: Content; back: Content[]; ahead: Content[]; last: string; at: number }
export const start = (c: Content): Past => ({ now: c, back: [], ahead: [], last: '', at: 0 })
export function did(p: Past, c: Content, what = '', time = Date.now()): Past { if (c === p.now) return p; const same = !!what && what === p.last && time - p.at < 1500; return { now: c, back: same ? p.back : [...p.back, p.now].slice(-200), ahead: [], last: what, at: time } }
export const undo = (p: Past): Past => (p.back.length ? { now: p.back.at(-1)!, back: p.back.slice(0, -1), ahead: [p.now, ...p.ahead], last: '', at: 0 } : p)
export const redo = (p: Past): Past => (p.ahead.length ? { now: p.ahead[0]!, back: [...p.back, p.now], ahead: p.ahead.slice(1), last: '', at: 0 } : p)
