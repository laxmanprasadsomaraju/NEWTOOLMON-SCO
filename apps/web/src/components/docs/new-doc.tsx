'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useList, useSave } from '@/lib/data'
import { Dialog } from '@/components/ui'
import { Icon } from '@/components/icon'
import { DOC_TEMPLATES } from './templates'
/** Creates the page straight away: an empty page with a cursor in it beats a form. */
export function useNewDoc() { const save = useSave('docs'), router = useRouter(); return { pending: save.isPending, create: (v: Record<string, unknown> = {}) => save.mutate({ kind: 'doc', title: 'Untitled', visibility: 'main', position: Date.now() / 1000, ...v }, { onSuccess: (d) => router.push(d.kind === 'canvas' ? `/canvas/${d.id}` : `/docs/${d.id}`) }) } }
export function NewDocDialog({ open, onOpenChange, parentId }: { open: boolean; onOpenChange: (v: boolean) => void; parentId?: string | null }) {
  const own = useList('templates', { filter: { field: 'kind', op: 'eq', value: 'doc' }, limit: 100 }, open), make = useNewDoc()
  const all = [...DOC_TEMPLATES, ...(own.data?.data ?? []).map((t) => ({ key: t.id, name: t.name as string, description: (t.description as string) ?? 'Saved by your team', icon: (t.icon as string) ?? 'file-text', content: t.content?.content ?? t.content }))]
  const pick = (v: Record<string, unknown>) => { onOpenChange(false); make.create({ parent_id: parentId ?? undefined, ...v }) }
  return <Dialog data-action="docs.new-doc.new-page-inside" open={open} onOpenChange={onOpenChange} title={parentId ? 'New page inside' : 'New page'} size="lg"><div className="grid gap-2 sm:grid-cols-2">{[{ key: '', name: 'Blank page', description: 'Start writing', icon: 'plus', content: null }, ...all].map((t) => <button data-action="docs.new-doc.open-key" key={t.key} data-item={t.key} onClick={() => pick(t.key ? { title: t.name, icon: t.icon, content: t.content } : {})} className="flex items-start gap-3 rounded-lg border border-line p-3 text-left hover:border-line-strong hover:bg-hover">{t.key ? <Icon name={t.icon} className="mt-0.5 size-4 text-accent" /> : <Plus className="mt-0.5 size-4 text-accent" />}<span><span className="block text-sm font-medium">{t.name}</span><span className="text-xs text-ink-2">{t.description}</span></span></button>)}</div></Dialog>
}
