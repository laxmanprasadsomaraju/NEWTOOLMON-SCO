'use client'
import { useRouter } from 'next/navigation'
import { MoreHorizontal, Plus } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useRef, useState } from 'react'
import { useList, useRemove, useSave } from '@/lib/data'
import { Button, Confirm, Empty, ErrorState, Menu, Pill, Skeleton } from '@/components/ui'
import { useFinance } from '@/components/business'
import { bare, type Design } from './design-settings'
import { PaperPreview } from './paper-preview'

/** Draws the page only once the card is in sight: every one is a real file. */
function Thumb({ d }: { d: Design }) {
  const box = useRef<HTMLDivElement>(null), [near, setNear] = useState(false)
  useEffect(() => { const o = new IntersectionObserver(([e]) => { if (e!.isIntersecting) setNear(true) }, { rootMargin: '200px' }); o.observe(box.current!); return () => o.disconnect() }, [])
  return <div ref={box} aria-hidden className="pointer-events-none aspect-[1/1.18] overflow-hidden rounded-md bg-sunken p-3">{near ? <PaperPreview first path="/document-designs/preview" input={{ design: { settings: d.settings, before: d.before, after: d.after } }} label={`Example of ${d.name}`} /> : <Skeleton className="size-full" />}</div>
}
export function Designs() {
  const router = useRouter(), fin = useFinance(), q = useList('document_designs', { limit: 100, sort: 'created_at' }), save = useSave('document_designs'), del = useRemove('document_designs'), [gone, setGone] = useState<Design | null>(null)
  if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />; if (q.isPending) return <div className="grid gap-5 @min-[36rem]/pane:grid-cols-2 @min-[60rem]/pane:grid-cols-3">{[0, 1, 2].map((i) => <Skeleton key={i} className="h-80" />)}</div>
  const list = [...(q.data.data as Design[])].sort((a, b) => Number(!!b.is_default) - Number(!!a.is_default) || a.name.localeCompare(b.name)); const make = (d: Partial<Design>, name: string) => save.mutate({ ...bare(d), name } as never, { onSuccess: (r) => router.push(`/designs/${(r as Design).id}`) })
  return <><div className="mb-4 flex flex-wrap items-center gap-3"><p className="min-w-0 flex-1 text-sm text-ink-2">How your invoices, quotes and other documents look, and the email that goes with them.</p>{fin.edit && <Button data-action="finance.designs-page.new" variant="primary" icon={Plus} loading={save.isPending} onClick={() => make({ ...list.find((d) => d.is_default), description: null }, 'New design')}>New design</Button>}</div>
    {!list.length ? <Empty title="No designs yet" body="Documents use a plain layout until you make one." /> : <ul className="grid gap-5 @min-[36rem]/pane:grid-cols-2 @min-[60rem]/pane:grid-cols-3">{list.map((d) => <li key={d.id} data-item={d.id} className="card relative flex flex-col p-3 transition-shadow hover:shadow-2"><Thumb d={d} /><div className="mt-3 flex items-start gap-2"><div className="min-w-0 flex-1"><h2 className="flex items-center gap-2 text-sm font-medium"><Link data-action="finance.designs-page.open" href={`/designs/${d.id}`} className="truncate after:absolute after:inset-0 after:rounded-lg">{d.name}</Link>{d.is_default && <Pill>Default</Pill>}</h2>{d.description && <p className="mt-0.5 line-clamp-2 text-sm text-ink-2">{d.description}</p>}</div>
      {fin.edit && <div className="relative z-10"><Menu align="end" trigger={<Button data-action="finance.designs-page.more" variant="ghost" size="icon" aria-label={`More for ${d.name}`}><MoreHorizontal /></Button>} items={[{ act: 'finance.designs-page.duplicate', label: 'Duplicate', onSelect: () => make(d, `${d.name} copy`.slice(0, 80)) }, !d.is_default && { act: 'finance.designs-page.make-default', label: 'Use for new documents', onSelect: () => save.mutate({ id: d.id, is_default: true }) }, { act: 'finance.designs-page.delete', label: 'Delete', danger: true, onSelect: () => setGone(d) }]} /></div>}</div></li>)}</ul>}
    <Confirm data-action="finance.designs-page.confirm-delete" open={!!gone} onOpenChange={(o) => !o && setGone(null)} title={`Delete “${gone?.name}”?`} body="Documents already sent keep how they look. Drafts that use it change to your default design." action="Delete design" loading={del.isPending} onConfirm={() => gone && del.mutate(gone.id, { onSuccess: () => setGone(null) })} /></>
}
