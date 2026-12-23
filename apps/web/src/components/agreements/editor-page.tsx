'use client'
import type { Editor } from '@tiptap/react'
import { AlertCircle, Check, Eye, FileSignature, Loader2, MoreHorizontal } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, type Row } from '@/lib/api'
import { useAction, useRemove, useSave } from '@/lib/data'
import type { SaveState } from '@/lib/autosave'
import { signers } from '@/lib/agreements/fields'
import type { FieldKind, Full, Problem } from '@/lib/agreements/types'
import { cn } from '@/lib/format'
import { Button, Confirm, Dialog, FormField, IconButton, Input, Menu, PageFrame } from '@/components/ui'
import { Blanks, Details } from './details'
import { DocArea, insertField, useKnown } from './doc-area'
import { AgreementStatus } from './list-page'
import { FieldPanel } from './field-panel'
import { People } from './people'
import { SendDialog } from './send-dialog'
import { useDraft } from './use-agreement'

export function Saved({ state, message, retry }: { state: SaveState; message?: string; retry: () => void }) {
  return <span role="status" className="flex items-center gap-1.5 text-xs text-ink-3">{state === 'saved' ? <><Check className="size-3.5" />Saved</> : state === 'error' || state === 'conflict' ? <><AlertCircle className="size-3.5 shrink-0 text-danger" /><span className="max-w-60 truncate text-danger" title={message}>Not saved{message && `: ${message}`}</span><Button variant="link" size="sm" onClick={retry}>Try again</Button></> : <><Loader2 className="size-3.5 animate-spin" />Saving</>}</span>
}
const TABS = [['doc', 'Document'], ['people', 'People'], ['fields', 'Fields'], ['details', 'Details']] as const
/** Tabs of the side panel. On a phone the document is one of them. */
export function PanelTabs({ tab, onTab, tabs = TABS, counts = {} }: { tab: string; onTab: (t: string) => void; tabs?: readonly (readonly [string, string])[]; counts?: Record<string, number> }) {
  return <div role="tablist" aria-label="Agreement" className="flex shrink-0 border-b border-line px-2">{tabs.map(([k, l]) => <button key={k} role="tab" aria-selected={tab === k || (k === 'people' && tab === 'doc' ? undefined : false)} onClick={() => onTab(k)} className={cn('h-10 flex-1 border-b-2 border-transparent px-2 text-sm text-ink-2 hover:text-ink', tab === k && 'border-accent font-medium text-ink', k === 'doc' && 'lg:hidden', k === 'people' && tab === 'doc' && 'lg:border-accent lg:font-medium lg:text-ink')}>{l}{counts[k] ? <span className="ml-1 text-xs text-ink-3">{counts[k]}</span> : null}</button>)}</div>
}
export function EditorPage({ full }: { full: Full }) {
  const a = full.agreement, router = useRouter(), d = useDraft(full), save = useSave('agreements'), del = useRemove('agreements'), editable = !!full.can.edit, [tab, setTab] = useState('doc'), [active, setActive] = useState<string | null>(null), [selected, setSel] = useState<string[]>([]), [adding, setAdding] = useState<{ kind: FieldKind; n: number } | null>(null), [send, setSend] = useState(false), [ask, setAsk] = useState(false), [keep, setKeep] = useState(false), editor = useRef<Editor | null>(null)
  const dup = useAction(() => api.post<Full>(`/agreements/${a.id}/duplicate`, {}), ['agreements']), people = signers(d.recipients).map((r) => ({ id: r.id, name: r.name || 'Unnamed' })), who = active && people.some((p) => p.id === active) ? active : people[0]?.id ?? null, known = useKnown(a, d.variables)
  const select = (ids: string[]) => { setSel(ids); if (ids.length === 1) setTab((t) => (t === 'doc' && innerWidth < 1024 ? t : 'fields')) }
  const add = (k: FieldKind) => { if (a.format === 'pdf') { setAdding({ kind: k, n: Date.now() }); return } if (!editor.current) return; const f = insertField(editor.current, k, 'recipient_id', who, d.fields); d.change({ fields: [...d.fields, f] }); select([f.id]) }
  const ready = async (then: () => void) => { if (await d.flush()) then(); else toast.error(d.message || 'Your last change isn’t saved yet') }
  const jump = (p: Problem) => { if (p.recipient_id) { setTab(p.code === 'no_signature_field' ? 'fields' : 'people'); setActive(p.recipient_id); setSel([]) } else if (p.field_id) { setTab('fields'); setSel([p.field_id]); const n = d.fields.find((f) => f.id === p.field_id)?.node_id; if (n) document.querySelector(`[data-node-field="${n}"]`)?.scrollIntoView({ block: 'center' }) } else if (p.code === 'no_signer') setTab('people'); else if (p.code === 'variable') { setTab('details'); const k = p.message.match(/\{\{custom\.([^}]+)\}\}/)?.[1]; setTimeout(() => (k ? document.querySelector<HTMLElement>(`[data-blank="${k}"]`)?.focus() : undefined), 50) } else setTab(['expiry', 'quote', 'provider'].includes(p.code) ? 'details' : 'doc') }
  const side = tab === 'doc' ? 'people' : tab
  return <PageFrame flush title={<span className="flex min-w-0 items-center gap-2.5"><span className="truncate">{a.title}</span><AgreementStatus row={a as never} /></span>} icon={FileSignature} crumbs={[{ label: 'Agreements', href: '/agreements' }]} actions={<>{editable && <Saved state={d.state} message={d.message} retry={() => void d.flush()} />}<Button icon={Eye} onClick={() => { const w = open('', '_blank'); void ready(() => { if (w) w.location.href = `/api/v1/agreements/${a.id}/preview.pdf` }) }}>Preview</Button>{full.can.send && <Button variant="primary" onClick={() => void ready(() => setSend(true))}>Send</Button>}
    <Menu align="end" trigger={<IconButton label="More" icon={MoreHorizontal} />} items={[{ label: 'Duplicate', onSelect: () => void ready(() => dup.mutate(undefined, { onSuccess: (r) => router.push(`/agreements/${r.agreement.id}`) })) }, { label: 'Save as template', onSelect: () => void ready(() => setKeep(true)) }, full.can.delete && 'separator', full.can.delete && { label: 'Delete', danger: true, onSelect: () => setAsk(true) }]} /></>}>
    <div className="flex h-full min-h-0 flex-col border-t border-line lg:grid lg:grid-cols-[minmax(0,1fr)_340px]"><div className={cn('min-h-0 min-w-0 flex-1 max-lg:order-2', tab !== 'doc' && 'max-lg:hidden')}><DocArea format={a.format} content={d.content} onContent={(content) => d.change({ content })} src={a.file_id ? `/api/v1/files/${a.file_id}/content` : null} fields={d.fields} onFields={(fields) => d.change({ fields })} people={people} active={who} selected={selected} onSelect={select} known={known} quote={full.document} onQuote={() => setTab('details')} editable={editable} adding={adding} editor={editor} /></div>
      <aside aria-label="Settings of this agreement" className={cn('flex min-h-0 flex-col bg-surface max-lg:order-1 lg:border-l lg:border-line', tab !== 'doc' && 'max-lg:flex-1')}><PanelTabs tab={tab} onTab={setTab} counts={{ people: d.recipients.length, fields: d.fields.length }} />
        <div role="tabpanel" className={cn('min-h-0 flex-1 overflow-y-auto p-4', tab === 'doc' && 'max-lg:hidden')}>{side === 'people' ? <People agreement={a} people={d.recipients} editable={editable} active={who} onActive={setActive} onChange={(recipients) => { const ids = new Set(recipients.map((r) => r.id)); d.change({ recipients, ...(d.fields.some((f) => f.recipient_id && !ids.has(f.recipient_id)) && { fields: d.fields.map((f) => (f.recipient_id && !ids.has(f.recipient_id) ? { ...f, recipient_id: null } : f)) }) }) }} onOrdered={(ordered) => save.mutate({ id: a.id, ordered })} />
          : side === 'fields' ? <FieldPanel fields={d.fields} onChange={(fields) => d.change({ fields })} people={people} active={who} onActive={setActive} selected={selected} onSelect={setSel} onAdd={add} rich={a.format === 'rich'} /> : <div className="grid gap-6"><Blanks content={d.content} variables={d.variables} editable={editable} onChange={(variables) => d.change({ variables })} /><Details a={a} editable={editable} /></div>}</div></aside></div>
    {send && <SendDialog full={full} onClose={() => setSend(false)} onJump={jump} />}{keep && <SaveTemplate id={a.id} name={a.title} onClose={() => setKeep(false)} />}
    <Confirm open={ask} onOpenChange={setAsk} title={`Delete “${a.title}”?`} body="It moves to the trash and can be restored." action="Delete" loading={del.isPending} onConfirm={() => del.mutate(a.id, { onSuccess: () => router.push('/agreements') })} /></PageFrame>
}
export function SaveTemplate({ id, name: start, onClose }: { id: string; name: string; onClose: () => void }) {
  const router = useRouter(), [name, setName] = useState(start), [category, setCategory] = useState(''), go = useAction(() => api.post<Row>(`/agreements/${id}/save-as-template`, { name: name.trim(), category: category.trim() || undefined }), ['agreement_templates'], true), submit = () => go.mutate(undefined, { onSuccess: (r) => { toast.success('Template saved', { action: { label: 'Open', onClick: () => router.push(`/agreements/templates/${r.id}`) } }); onClose() } })
  return <Dialog open onOpenChange={(o) => !o && onClose()} title="Save as template" description="Text, fields and settings are kept. People become roles you fill in next time." footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim()} loading={go.isPending} onClick={submit}>Save template</Button></>}><form className="grid gap-3" onSubmit={(e) => { e.preventDefault(); submit() }}><FormField label="Name" error={go.error?.message}>{(p) => <Input {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</FormField><FormField label="Category">{(p) => <Input {...p} value={category} onChange={(e) => setCategory(e.target.value)} />}</FormField><button type="submit" className="hidden" /></form></Dialog>
}
