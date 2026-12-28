'use client'
import { Check } from 'lucide-react'
import Link from 'next/link'
import type { ReactNode } from 'react'
import { cn, shortDate } from '@/lib/format'
import { Avatar } from '@/components/ui'
import { kindOf, share, type Face, type Journey, type Kind } from './lib'

export const KindIcon = ({ kind, className }: { kind: Kind | string; className?: string }) => { const I = kindOf(kind).icon; return <I aria-hidden className={cn('size-4 shrink-0 text-ink-3', className)} /> }
/** A person, also one who has no account yet. */
export const Pic = ({ who, name, size = 24 }: { who?: Face | null; name?: string; size?: number }) => <Avatar name={who?.name ?? name ?? '?'} src={who?.avatar_url} color={who?.color} size={size} />
export const Faces = ({ l, max = 3 }: { l: Face[]; max?: number }) => l.length ? <span className="flex shrink-0 -space-x-1.5" title={l.map((x) => x.name).join(', ')}>{l.slice(0, max).map((x) => <Pic key={x.id} who={x} size={20} />)}{l.length > max && <span className="pl-2.5 text-xs text-ink-2">+{l.length - max}</span>}</span> : null
/** How far, as a thin line. The number stands beside it wherever there is room. */
export function Bar({ value, label, className }: { value: number; label: string; className?: string }) { return <span role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100} className={cn('block h-1.5 overflow-hidden rounded-full bg-sunken', className)}><span className="block h-full rounded-full bg-accent transition-[width] duration-500" style={{ width: `${value}%` }} /></span> }
export function Ring({ value, size = 44, children }: { value: number; size?: number; children?: ReactNode }) {
  const r = size / 2 - 2.5, c = 2 * Math.PI * r
  return <span className="relative grid shrink-0 place-items-center" style={{ width: size, height: size }} role="progressbar" aria-label="Progress" aria-valuenow={value} aria-valuemin={0} aria-valuemax={100}><svg aria-hidden width={size} height={size} className="absolute inset-0 -rotate-90"><circle cx={size / 2} cy={size / 2} r={r} fill="none" strokeWidth={3} className="stroke-[var(--line)]" /><circle cx={size / 2} cy={size / 2} r={r} fill="none" strokeWidth={3} strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - value / 100)} className="stroke-[var(--accent)] transition-[stroke-dashoffset] duration-500" /></svg>{children ?? <span className="text-xs font-medium tabular-nums">{value}%</span>}</span>
}
/** The mark in front of a step: its number, or a tick. */
export function Mark({ n, status, next }: { n: ReactNode; status: string; next?: boolean }) {
  const done = status === 'done'
  return <span aria-hidden className={cn('grid size-7 shrink-0 place-items-center rounded-full border text-xs font-medium tabular-nums', done ? 'border-transparent bg-accent text-on-accent' : status === 'check' ? 'border-dashed border-ink-3 text-ink-2' : status === 'skipped' ? 'border-line text-ink-3 line-through' : next ? 'border-ink text-ink' : 'border-line-strong text-ink-2')}>{done ? <Check className="size-4" /> : n}</span>
}
export const DueOn = ({ on, late, done }: { on: string | null; late?: boolean; done?: boolean }) => on && !done ? <span className={cn('shrink-0 text-xs', late ? 'font-medium text-danger' : 'text-ink-2')}>{late ? 'Was due ' : ''}{shortDate(on)}</span> : null
export const Progress = ({ j }: { j: Journey }) => <span className="flex items-center gap-2 text-xs text-ink-2"><Bar value={share(j)} label={`${j.name}: ${share(j)}%`} className="min-w-16 flex-1" /><span className="shrink-0 tabular-nums">{j.steps_done} of {j.steps_total}</span></span>
/** Pages of this part, for those who see more than their own way. */
export function AreaTabs({ at, tabs }: { at: string; tabs: { key: string; label: string; count?: number }[] }) {
  return <nav aria-label="Onboarding" className="flex gap-1 overflow-x-auto border-b border-line px-4 sm:px-6">{tabs.map((t) => <Link key={t.key} data-item={t.key} data-action="onboarding.tab" data-value={t.key} aria-current={at === t.key ? 'page' : undefined} href={t.key === 'people' ? '/onboarding' : `/onboarding?tab=${t.key}`} className={cn('-mb-px flex h-9 shrink-0 items-center gap-1.5 border-b-2 px-2 text-sm', at === t.key ? 'border-accent font-medium text-ink' : 'border-transparent text-ink-2 hover:text-ink')}>{t.label}{!!t.count && <span className="rounded-full bg-sunken px-1.5 text-xs text-ink-2">{t.count}</span>}</Link>)}</nav>
}
