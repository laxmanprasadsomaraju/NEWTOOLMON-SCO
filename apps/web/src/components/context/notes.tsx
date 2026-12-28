'use client'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import type { CField, CNote, Kind } from '@/lib/context'
import { useAction } from '@/lib/data'
import { Button, Dialog, FormField, Input, Select, Textarea } from '@/components/ui'

const KINDS: { value: Exclude<Kind, 'description'>; label: string; hint: string; text: string }[] = [
  { value: 'rule', label: 'Rule', hint: 'How it has to be read or counted', text: 'For example: Leave out drafts when you add up invoices.' }, { value: 'caution', label: 'Careful', hint: 'What easily goes wrong', text: 'For example: Rows before 2024 were typed in by hand.' },
  { value: 'term', label: 'Word', hint: 'What a word means here', text: 'What it means, in a sentence' }, { value: 'example', label: 'Question', hint: 'A question with the query that answers it', text: 'Anything to know about the answer' }]
/** Adds what can't be worked out: a rule, a warning, a word or a question with its answer. */
export function NoteDialog({ about, name, fields, note, kind: first = (note?.kind as Exclude<Kind, 'description'>) ?? 'rule', onClose }: { /** The one to change. */ note?: CNote;  about?: string; name?: string; fields?: CField[]; kind?: Exclude<Kind, 'description'>; onClose: () => void }) {
  const [kind, setKind] = useState(first), [at, setAt] = useState(note?.about ?? about ?? 'org'), [title, setTitle] = useState(note?.title ?? ''), [body, setBody] = useState(note?.body ?? ''), [also, setAlso] = useState(note?.synonyms.join(', ') ?? ''), [query, setQuery] = useState(note?.query ? JSON.stringify(note.query, null, 2) : ''), [err, setErr] = useState<{ field?: string; message: string } | null>(null), k = KINDS.find((x) => x.value === kind)!
  const save = useAction((b: unknown) => (note ? api.patch(`/context-notes/${note.id}`, b) : api.post('/context-notes', b)), ['context'], true), wrong = (f: string) => (err?.field === f ? err.message : undefined)
  const go = () => { let q: unknown; if (kind === 'example') try { q = JSON.parse(query) } catch { setErr({ field: 'query', message: "This isn't a complete query" }); return } save.mutate({ about: at, kind, title, body, synonyms: also.split(',').map((s) => s.trim()).filter(Boolean), ...(q ? { query: q } : {}) }, { onSuccess: () => { toast.success('Saved'); onClose() }, onError: (e) => setErr({ field: e instanceof ApiError ? e.field : undefined, message: e.message }) }) }
  return <Dialog data-action="context.note" open onOpenChange={(v) => !v && onClose()} title={note ? 'Change it' : name ? `Add to ${name}` : 'Add to the context'} description="People see it here, and agents read it before they answer." footer={<><Button data-action="context.note.cancel" onClick={onClose}>Cancel</Button><Button data-action="context.note.save" variant="primary" loading={save.isPending} onClick={go}>Save</Button></>}>
    <div className="grid gap-4">
      {!note && <FormField label="What is it" hint={k.hint}>{(p) => <Select {...p} data-action="context.note.kind" value={kind} options={KINDS.map((x) => ({ value: x.value, label: x.label }))} onChange={(v) => v && setKind(v as typeof kind)} />}</FormField>}
      {fields && <FormField label="About" error={wrong('about')}>{(p) => <Select {...p} data-action="context.note.about" value={at} options={[{ value: about!, label: name! }, ...fields.map((f) => ({ value: f.ref, label: f.name }))]} onChange={(v) => v && setAt(v)} />}</FormField>}
      {(kind === 'term' || kind === 'example') && <FormField required label={kind === 'term' ? 'Word' : 'Question'} error={wrong('title')}>{(p) => <Input {...p} data-action="context.note.title" value={title} onChange={(e) => setTitle(e.target.value)} />}</FormField>}
      <FormField label={kind === 'term' ? 'Meaning' : 'Text'} required={kind !== 'example'} error={wrong('body') ?? (err && !err.field ? err.message : undefined)}>{(p) => <Textarea {...p} data-action="context.note.body" placeholder={k.text} value={body} onChange={(e) => setBody(e.target.value)} />}</FormField>
      {kind === 'term' && <FormField label="Also called" hint="Separated by commas" error={wrong('synonyms')}>{(p) => <Input {...p} data-action="context.note.also" value={also} onChange={(e) => setAlso(e.target.value)} />}</FormField>}
      {kind === 'example' && <FormField required label="Query" hint="As a saved report or an agent sends it. It is tried before it is saved." error={wrong('query')}>{(p) => <Textarea {...p} data-action="context.note.query" className="font-mono text-xs" rows={5} placeholder={'{"source":"deals","measure":{"agg":"count"}}'} value={query} onChange={(e) => setQuery(e.target.value)} />}</FormField>}
    </div></Dialog>
}
