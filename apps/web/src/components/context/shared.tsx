'use client'
import { BadgeCheck, Check, Pencil } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, qs } from '@/lib/api'
import { useAction } from '@/lib/data'
import type { Certified } from '@/lib/context'
import { ago, cn } from '@/lib/format'
import { Button, IconButton, Pill, Textarea, Tip } from '@/components/ui'

/** Who stands behind a text, or that nobody has yet. */
export function Trust({ certified: c, unconfirmed, from }: { certified?: Certified | null; unconfirmed?: boolean; from?: string | null }) {
  if (c) return <Tip label={`${c.by ? `${c.by} agreed` : 'Agreed'}${c.at ? ` ${ago(c.at)}` : ''}${c.by_agent ? ', through an agent' : ''}${c.outdated ? '. The text changed since.' : ''}`}><span tabIndex={0} className={cn('inline-flex items-center gap-1 text-xs', c.outdated ? 'text-ink-3' : 'text-ink')}><BadgeCheck className="size-3.5" />{c.outdated ? 'Changed since certified' : 'Certified'}</span></Tip>
  if (unconfirmed) return <Pill title={from ? `From ${from}` : undefined}>Not confirmed</Pill>
  return null
}
/** One description, edited in place. An empty one offers a draft made from the facts. */
export function Describe({ about, text, can, certified, from, placeholder = 'Not described yet', draft }: { about: string; text?: string | null; can?: boolean; certified?: Certified | null; from?: string | null; placeholder?: string; draft?: string }) {
  const [now, setNow] = useState<string | null>(null), [offered, setOffered] = useState<string | null>(null), save = useAction((b: { body: string; origin?: string }) => api.post('/context-notes', { about, kind: 'description', ...b }), ['context']), cert = useAction((on: boolean) => api.post('/context-notes/certify', { about, certified: on }), ['context'])
  const start = async () => { setNow(text ?? draft ?? ''); setOffered(draft ?? null); if (!text && !draft) try { const s = await api.get<{ body: string }>(`/context/suggest${qs({ about })}`); setNow((x) => x || s.body); setOffered(s.body) } catch { /* there is no draft for everything */ } }
  const keep = () => save.mutate({ body: now!.trim(), ...(now === offered ? { origin: 'suggestion' } : {}) }, { onSuccess: () => { setNow(null); toast.success('Saved') } })
  if (now !== null) return <div className="grid gap-2"><Textarea autoFocus data-action="context.describe.text" aria-label="Description" value={now} onChange={(e) => setNow(e.target.value)} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setNow(null) } if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && now.trim()) keep() }} />{offered && now === offered && <p className="text-xs text-ink-3">A draft made from the facts. Keep it or change it.</p>}
    <div className="flex gap-2"><Button data-action="context.describe.save" variant="primary" disabled={!now.trim()} loading={save.isPending} onClick={keep}>Save</Button><Button data-action="context.describe.cancel" onClick={() => setNow(null)}>Cancel</Button></div></div>
  return <div className="flex flex-wrap items-center gap-x-2 gap-y-1"><p className={cn('min-w-0 [overflow-wrap:anywhere]', !text && 'text-ink-3')}>{text || placeholder}</p><Trust certified={certified} unconfirmed={from === 'import' || from === 'agent'} />
    {can && <span className="flex"><IconButton data-action="context.describe.edit" data-value={about} label={text ? 'Change the description' : 'Describe it'} icon={Pencil} onClick={() => void start()} />{text && <IconButton data-action="context.describe.certify" data-value={about} label={certified && !certified.outdated ? 'Take the certificate back' : 'Certify: this is right'} icon={certified && !certified.outdated ? Check : BadgeCheck} loading={cert.isPending} onClick={() => cert.mutate(!(certified && !certified.outdated))} />}</span>}</div>
}
