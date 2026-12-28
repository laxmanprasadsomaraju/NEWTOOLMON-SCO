'use client'
/** What people asked while they followed a plan, and the answers that stay for whoever comes next. */
import { useQuery } from '@tanstack/react-query'
import { MessageCircleQuestion } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, qs } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago } from '@/lib/format'
import { Rows, Section } from '@/components/business'
import { Button, Dialog, Empty, ErrorState, FormField, Pill, Textarea } from '@/components/ui'
import { useRights } from './lib'

type Asked = { id: string; step_id: string; step_key: string | null; journey_id: string; plan_id: string | null; step: string; text: string; by: string | null; at: string; resolved: boolean; kept: boolean; answers: { id: string; text: string; by: string | null; at: string }[] }
type Kept = { id: string; plan_id: string; step_key: string | null; question: string; answer: string; source: { title?: string; url?: string } | null; status: 'kept' | 'draft'; by: string | null }
export const useQuestions = (plan?: string) => useQuery({ queryKey: ['onboarding', 'questions', plan], queryFn: () => api.get<{ asked: Asked[]; kept: Kept[] }>(`/onboarding/questions${qs({ plan_id: plan })}`) })
export function Questions({ plan }: { plan?: string }) {
  const q = useQuestions(plan), rights = useRights(), [keep, setKeep] = useState<Asked | null>(null), [edit, setEdit] = useState<Kept | null>(null), yes = useAction((id: string) => api.patch(`/onboarding/questions/${id}`, { keep: true }), ['onboarding']), gone = useAction((id: string) => api.del(`/onboarding/questions/${id}`), ['onboarding'])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!q.data) return <Rows />
  const open = q.data.asked.filter((a) => !a.answers.length && !a.resolved), done = q.data.asked.filter((a) => !open.includes(a)), drafts = q.data.kept.filter((k) => k.status === 'draft'), kept = q.data.kept.filter((k) => k.status === 'kept')
  if (!q.data.asked.length && !q.data.kept.length) return <Empty icon={MessageCircleQuestion} title="Nobody has asked anything yet" body="Questions people ask on a step appear here. Answers can be kept, so that the next person finds them right there." />
  const line = (a: Asked) => <li key={a.id} data-item={a.id} className="px-3 py-3 text-sm"><p className="font-medium whitespace-pre-wrap">{a.text}</p><p className="mt-0.5 text-xs text-ink-2">{a.by}, {ago(a.at)}, on <Link data-action="onboarding.asked.step" className="link" href={`/onboarding/journeys/${a.journey_id}?step=${a.step_id}`}>{a.step}</Link></p>{a.answers.map((r) => <p key={r.id} className="mt-2 border-l-2 border-line pl-3 whitespace-pre-wrap">{r.text}<span className="block text-xs text-ink-2">{r.by}</span></p>)}{!a.answers.length && !a.resolved && <Reply a={a} />}{a.answers.length > 0 && a.plan_id && !a.kept && <Button data-action="onboarding.asked.keep" size="xs" className="mt-2" onClick={() => setKeep(a)}>Keep for the next person</Button>}{a.kept && <span className="mt-2 block text-xs text-ink-2">Kept for the next person</span>}</li>
  const card = (k: Kept) => <li key={k.id} data-item={k.id} className="px-3 py-3 text-sm"><p className="font-medium">{k.question}</p><p className="mt-0.5 whitespace-pre-wrap text-ink-2">{k.answer}</p>{k.source?.url && <a data-action="onboarding.asked.source" href={k.source.url} className="link text-xs">{k.source.title ?? 'Source'}</a>}<span className="mt-2 flex items-center gap-2">{k.status === 'draft' && rights.write && <Button data-action="onboarding.asked.yes" size="xs" variant="primary" onClick={() => yes.mutate(k.id)}>Keep it</Button>}{rights.write && <><Button data-action="onboarding.asked.edit" size="xs" variant="ghost" onClick={() => setEdit(k)}>Change</Button><Button data-action="onboarding.asked.remove" size="xs" variant="ghost" onClick={() => gone.mutate(k.id, { onSuccess: () => toast.success('Removed') })}>Remove</Button></>}{k.status === 'draft' && <Pill>Draft</Pill>}</span></li>
  return <div className="grid max-w-3xl gap-7">{open.length > 0 && <Section title="Waiting for an answer"><ul className="card divide-y divide-line">{open.map(line)}</ul></Section>}{drafts.length > 0 && <Section title="Answers to look at"><p className="mb-2 text-sm text-ink-2">Written by an agent. Nobody sees them until you keep them.</p><ul className="card divide-y divide-line">{drafts.map(card)}</ul></Section>}{done.length > 0 && <Section title="Answered"><ul className="card divide-y divide-line">{done.map(line)}</ul></Section>}{kept.length > 0 && <Section title="Shown as “Asked before”"><ul className="card divide-y divide-line">{kept.map(card)}</ul></Section>}
    {(keep || edit) && <Keep q={keep?.text ?? edit!.question} a={keep?.answers.map((r) => r.text).join('\n\n') ?? edit!.answer} go={(question, answer) => (edit ? api.patch(`/onboarding/questions/${edit.id}`, { question, answer }) : api.post('/onboarding/questions', { step_id: keep!.step_id, update_id: keep!.id, question, answer }))} onClose={() => { setKeep(null); setEdit(null) }} />}</div>
}
function Reply({ a }: { a: Asked }) {
  const [text, setText] = useState<string | null>(null), go = useAction(() => api.post('/updates', { object_type: 'onboarding_step', object_id: a.step_id, parent_id: a.id, body_text: text }), ['onboarding', 'updates'])
  if (text === null) return <Button data-action="onboarding.asked.answer" size="xs" className="mt-2" onClick={() => setText('')}>Answer</Button>
  return <form className="mt-2 grid gap-2" onSubmit={(e) => { e.preventDefault(); if (text.trim()) go.mutate(undefined, { onSuccess: () => toast.success('Answered') }) }}><Textarea data-action="onboarding.asked.answer-text" aria-label="Your answer" autoFocus rows={3} value={text} onChange={(e) => setText(e.target.value)} /><span className="flex gap-2"><Button data-action="onboarding.asked.answer-send" type="submit" variant="primary" size="xs" disabled={!text.trim()} loading={go.isPending}>Answer</Button><Button data-action="onboarding.asked.answer-cancel" type="button" size="xs" variant="ghost" onClick={() => setText(null)}>Cancel</Button></span></form>
}
function Keep({ q, a, go, onClose }: { q: string; a: string; go: (q: string, a: string) => Promise<unknown>; onClose: () => void }) {
  const [x, setX] = useState(q), [y, setY] = useState(a), save = useAction(() => go(x, y), ['onboarding'], true)
  return <Dialog data-action="onboarding.keep" open onOpenChange={onClose} title="Keep this answer" description="Shown on this step to everybody who follows the plan. Leave out names and anything personal." footer={<><Button data-action="onboarding.keep.cancel" onClick={onClose}>Cancel</Button><Button data-action="onboarding.keep.save" variant="primary" loading={save.isPending} disabled={!x.trim() || !y.trim()} onClick={() => save.mutate(undefined, { onSuccess: onClose })}>Keep</Button></>}><div className="grid grid-cols-1 gap-4"><FormField label="Question">{(p) => <Textarea {...p} data-action="onboarding.keep.question" rows={2} value={x} onChange={(e) => setX(e.target.value)} />}</FormField><FormField label="Answer" error={save.error?.message}>{(p) => <Textarea {...p} data-action="onboarding.keep.answer" rows={5} value={y} onChange={(e) => setY(e.target.value)} />}</FormField></div></Dialog>
}
