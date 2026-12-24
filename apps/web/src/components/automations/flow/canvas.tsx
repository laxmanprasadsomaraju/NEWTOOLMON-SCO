'use client'
import { BadgeCheck, CircleStop, Clock, Filter as FilterIcon, GitBranch, Plus, Repeat, TriangleAlert, Zap, type LucideIcon } from 'lucide-react'
import { Fragment, useRef, type KeyboardEvent, type ReactNode } from 'react'
import { phrase } from '@/lib/automation'
import { parseFlat } from '@/lib/filters'
import type { BoardDef } from '@/lib/fields'
import { cn } from '@/lib/format'
import { ROOT, say, waysOf, type Flow, type FlowCatalog, type FlowStep, type Place, type Problem, type RunStep } from '@/lib/workflow'
import { Icon } from '@/components/icon'
import { GROUP_ICONS } from '../data'
export type Pick = { kind: 'trigger'; at: number } | { kind: 'conditions' } | { kind: 'step'; id: string } | { kind: 'settings' }
const FLOW_ICONS: Record<string, LucideIcon> = { wait: Clock, if: GitBranch, for_each: Repeat, approval: BadgeCheck, stop: CircleStop }
type P = { flow: Flow; catalog: FlowCatalog; def?: BoardDef; people: (id: string) => string | undefined; problems: Problem[]; pick: Pick | null; onPick: (p: Pick) => void; onAdd?: (at: Place, index: number) => void; onRemove?: (id: string) => void; /** Shows a run instead: what each step did. */ done?: Map<string, RunStep> }
const Line = ({ className }: { className?: string }) => <span aria-hidden className={cn('mx-auto block h-4 w-px bg-line-strong', className)} />
/** The whole workflow from top to bottom. Branches stand side by side, and one below the other on a phone. */
export function Canvas(p: P) {
  const ref = useRef<HTMLDivElement>(null), { flow, catalog: c, def } = p, conds = parseFlat(flow.conditions)?.conds.length ?? 1
  // Arrow keys walk through the steps in reading order; Delete removes the one in focus.
  const keys = (e: KeyboardEvent) => {
    const cards = [...(ref.current?.querySelectorAll<HTMLElement>('[data-node]') ?? [])], i = cards.indexOf(document.activeElement as HTMLElement); if (i < 0) return
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); cards[i + (e.key === 'ArrowDown' ? 1 : -1)]?.focus() } else if ((e.key === 'Delete' || e.key === 'Backspace') && cards[i]!.dataset.step) { e.preventDefault(); p.onRemove?.(cards[i]!.dataset.step!) }
  }
  const bad = (step: string | null) => p.problems.filter((x) => x.step === step), on = (x: Pick) => JSON.stringify(x) === JSON.stringify(p.pick)
  return <div ref={ref} onKeyDown={keys} role="group" aria-label="Steps of this workflow" className="mx-auto flex w-max min-w-full flex-col items-center px-2 pb-10 max-sm:w-full max-sm:items-stretch">
    <div className="grid gap-2 max-sm:w-full">{flow.triggers.map((t, i) => <Fragment key={i}>{i > 0 && <span className="text-center text-xs text-ink-3">or</span>}<Card word="When" icon={<Icon name={GROUP_ICONS[c.triggers.find((x) => x.type === t.type)?.group ?? ''] ?? 'zap'} className="size-4" />} title={c.triggers.find((x) => x.type === t.type)?.label ?? 'Choose what starts it'} text={phrase(t, c.triggers.find((x) => x.type === t.type), def).replace(t.resource ? /^$/ : /^[^:]*: /, '')} item={`trigger-${i}`} tone="accent" selected={on({ kind: 'trigger', at: i })} bad={bad(`trigger.${i}`)} onClick={() => p.onPick({ kind: 'trigger', at: i })} /></Fragment>)}
      {!flow.triggers.length && <Card word="When" icon={<Zap className="size-4" />} title="Choose what starts it" text="" item="trigger-0" tone="accent" selected={on({ kind: 'trigger', at: 0 })} bad={bad(null).filter((x) => x.field === 'triggers')} onClick={() => p.onPick({ kind: 'trigger', at: 0 })} />}</div>
    {(conds > 0 || !p.done) && <><Line /><Card word="Only if" small icon={<FilterIcon className="size-4" />} title={conds ? `${conds} ${conds === 1 ? 'condition' : 'conditions'}` : 'It always runs'} text="" item="conditions" selected={on({ kind: 'conditions' })} bad={bad(null).filter((x) => x.field === 'conditions')} onClick={() => p.onPick({ kind: 'conditions' })} /></>}
    <List {...p} steps={flow.flow} at={ROOT} prefix="" />
    <span className="mt-1 self-center rounded-full border border-line px-2.5 py-0.5 text-xs text-ink-3">End</span></div>
}
function Card({ word, icon, title, text, item, step, tone, small, selected, bad, state, onClick }: { word: string; icon: ReactNode; title: string; text: string; item: string; step?: string; tone?: 'accent'; small?: boolean; selected: boolean; bad: Problem[]; state?: RunStep; onClick: () => void }) {
  const mark = state && { ok: 'border-ok', failed: 'border-danger', waiting: 'border-warn', skipped: 'border-line opacity-60' }[state.status]
  return <button data-action="flow.canvas.and-more" data-node data-step={step} data-item={item} aria-pressed={selected} onClick={onClick} className={cn('card flex w-64 items-start gap-2.5 text-left transition-colors hover:border-line-strong max-sm:w-full', small ? 'px-3 py-2' : 'p-3', mark, selected && 'border-accent ring-2 ring-accent/25', bad.length > 0 && !selected && 'border-danger')}><span className={cn('mt-0.5 grid size-7 shrink-0 place-items-center rounded-md', tone === 'accent' ? 'bg-accent-soft text-accent-ink' : 'bg-sunken text-ink-2')}>{icon}</span><span className="min-w-0 flex-1"><span className="block text-xs text-ink-3">{word}</span><span className="block truncate text-sm font-medium">{title}</span>{text && text !== title && <span className="line-clamp-2 text-sm text-ink-2">{text}</span>}{state?.summary && <span className={cn('line-clamp-3 text-sm', state.status === 'failed' ? 'text-danger' : 'text-ink-2')}>{state.summary}</span>}{bad.length > 0 && <span className="mt-0.5 flex items-start gap-1 text-xs text-danger"><TriangleAlert className="mt-0.5 size-3 shrink-0" /><span>{bad[0]!.message}{bad.length > 1 && ` and ${bad.length - 1} more`}</span></span>}</span></button>
}
function Add({ onAdd, where }: { onAdd?: () => void; where: string }) {
  return <div className="relative grid h-8 place-items-center max-sm:h-9"><span aria-hidden className="absolute inset-y-0 left-1/2 w-px bg-line-strong" />{onAdd && <button data-action="flow.canvas.add-a-step-here" data-item={where} aria-label="Add a step here" title="Add a step here" onClick={onAdd} className="relative grid size-5.5 place-items-center rounded-full border border-line-strong bg-surface text-ink-3 hover:border-accent hover:text-accent max-sm:size-7"><Plus className="size-3.5" /></button>}</div>
}
function List({ steps, at, prefix, ...p }: P & { steps: FlowStep[]; at: Place; prefix: string }) {
  const key = `${at.in ?? 'top'}-${at.slot}`
  return <div className="flex flex-col items-center max-sm:items-stretch"><Add where={`${key}-0`} onAdd={p.onAdd && (() => p.onAdd!(at, 0))} />{steps.map((s, i) => <Fragment key={s.id}><Node {...p} step={s} prefix={prefix} />{s.type !== 'stop' && <Add where={`${key}-${i + 1}`} onAdd={p.onAdd && (() => p.onAdd!(at, i + 1))} />}</Fragment>)}</div>
}
function Node({ step: s, prefix, ...p }: P & { step: FlowStep; prefix: string }) {
  const c = p.catalog, spec = c.flow.find((x) => x.type === s.type) ?? c.actions.find((x) => x.type === s.type), I = FLOW_ICONS[s.type], ways = waysOf(s), me: Pick = { kind: 'step', id: s.id }, state = p.done?.get(prefix + s.id), card = <Card word={({ wait: 'Wait', if: 'Decide', for_each: 'Repeat', approval: 'Ask', stop: 'Stop' } as Record<string, string>)[s.type] ?? 'Do'} icon={I ? <I className="size-4" /> : <Icon name={GROUP_ICONS[spec?.group ?? ''] ?? 'zap'} className="size-4" />} title={spec?.label ?? 'No longer available'} text={say(s, c, p.def, p.people)} item={s.id} step={s.id} selected={JSON.stringify(me) === JSON.stringify(p.pick)} bad={p.problems.filter((x) => x.step === s.id)} state={state} onClick={() => p.onPick(me)} />
  if (!ways.length) return card
  return <div role="group" aria-label={spec?.label} className="flex flex-col items-center max-sm:items-stretch">{card}<Line className="h-3" /><div className="flex items-stretch gap-3 max-sm:flex-col">{ways.map((w) => <div key={w.slot} data-item={`${s.id}-${w.slot}`} className={cn('flex flex-col items-center rounded-xl border border-dashed border-line-strong px-3 pt-2 pb-3 max-sm:items-stretch max-sm:border-y-0 max-sm:border-r-0 max-sm:rounded-none max-sm:border-solid max-sm:py-1 max-sm:pr-0 max-sm:pl-3', w.steps.length === 0 && 'min-w-44')}><span className="max-w-64 truncate text-center text-xs font-medium text-ink-2">{w.label}</span><List {...p} steps={w.steps} at={{ in: s.id, slot: w.slot }} prefix={s.type === 'for_each' ? `${prefix}${s.id}#0/` : prefix} />{!w.steps.length && <span className="text-center text-xs text-ink-3">{s.type === 'for_each' ? 'Nothing yet' : 'Goes on below'}</span>}</div>)}</div></div>
}
