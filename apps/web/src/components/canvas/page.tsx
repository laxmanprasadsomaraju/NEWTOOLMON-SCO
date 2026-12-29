'use client'
import { ArrowLeft, History, Lock, LockOpen, MessageSquare, MoreHorizontal, Share2, Trash2, Users } from 'lucide-react'
import dynamic from 'next/dynamic'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useEffect, useRef, useState } from 'react'
import { useAction, useCan, useMe, useRemove } from '@/lib/data'
import { Conflict, SaveStatus } from '@/components/docs/save-status'
import { AlsoHere, useTogether } from '@/components/docs/together'
import { useDoc, type Doc } from '@/components/docs/use-doc'
import { VersionsDialog } from '@/components/docs/versions'
import { FavouriteButton } from '@/components/favourite'
import { ShareDialog } from '@/components/share-dialog'
import { Button, Confirm, Drawer, ErrorState, IconButton, Menu, Spinner } from '@/components/ui'
import { UpdatesThread } from '@/components/updates'
import type { Scene } from './scene'

const Wait = () => <div className="grid h-full place-items-center"><Spinner /></div>
const Board = dynamic(() => { (window as unknown as { EXCALIDRAW_ASSET_PATH: string }).EXCALIDRAW_ASSET_PATH = '/excalidraw/'; return import('./board') }, { ssr: false, loading: Wait })
export function CanvasPage({ id }: { id: string }) {
  const d = useDoc(id), me = useMe().data, can = useCan()('work', true), router = useRouter(), del = useRemove('docs'), set = useAction((p: Partial<Doc>) => d.patch(p)); const [title, setTitle] = useState(''), [panel, setPanel] = useState(false), [versions, setVersions] = useState(false), [share, setShare] = useState(false), [gone, setGone] = useState(false)
  const point = useRef<{ x: number; y: number } | null>(null), together = useTogether(id, null, d.known, d.state, d.joined, point); d.live(together.company)
  useEffect(() => { if (d.base) setTitle(d.base.title) }, [d.base]); useEffect(() => { if (d.joined) setTitle(d.joined.title) }, [d.joined])
  if (d.error) return <ErrorState error={d.error} retry={() => d.retry()} />
  if (!d.doc || !d.base) return <Wait />
  const doc = d.doc
  return <div className="flex h-full flex-col bg-surface"><header className="flex h-11 shrink-0 items-center gap-1.5 border-b border-line px-3"><Link data-action="canvas.all-canvases" href="/canvas" aria-label="All canvases" className="grid size-7.5 place-items-center rounded-md text-ink-2 hover:bg-hover"><ArrowLeft className="size-4" /></Link><input data-action="canvas.canvas-title" aria-label="Canvas title" readOnly={!d.editable} value={title} onChange={(e) => { setTitle(e.target.value); d.change({ title: e.target.value.trim() || 'Untitled canvas' }) }} className="h-7.5 min-w-0 flex-1 rounded-md bg-transparent px-2 text-sm font-semibold hover:bg-hover focus:bg-surface" />
    <AlsoHere people={together.people} /><SaveStatus state={d.state} message={d.message} /><FavouriteButton type="doc" id={id} label={title} url={`/canvas/${id}`} /><IconButton data-action="canvas.comments" label="Comments" icon={MessageSquare} aria-pressed={panel} onClick={() => setPanel(!panel)} />{can && <Button data-action="canvas.share" icon={Share2} onClick={() => setShare(true)}>Share</Button>}
    <Menu align="end" trigger={<Button data-action="canvas.canvas-options" variant="ghost" size="icon" aria-label="Canvas options" icon={MoreHorizontal} />} items={[can && { act: 'canvas.unlock-canvas', label: doc.locked ? 'Unlock canvas' : 'Lock canvas', icon: doc.locked ? LockOpen : Lock, onSelect: () => set.mutate({ locked: !doc.locked }) }, can && doc.created_by === me?.user.id && { act: 'canvas.share-with-the-organisation', label: doc.visibility === 'private' ? 'Share with the organisation' : 'Make private', icon: doc.visibility === 'private' ? Users : Lock, onSelect: () => set.mutate({ visibility: doc.visibility === 'private' ? 'main' : 'private' }) }, { act: 'canvas.version-history', label: 'Version history', icon: History, onSelect: () => setVersions(true) }, can && { act: 'canvas.delete-canvas', label: 'Delete canvas', icon: Trash2, danger: true, onSelect: () => setGone(true) }]} /></header>
    {d.state === 'conflict' && <Conflict onMine={() => void d.keepMine()} onTheirs={() => void d.takeTheirs()} />}{d.state === 'error' && <p role="alert" className="bg-danger-soft px-4 py-2 text-sm text-danger">{d.message} Your drawing stays here; keep this page open and it will save when it can.</p>}
    <div className="min-h-0 flex-1"><Board key={`${id}:${d.epoch}:${d.editable}`} name={title} editable={d.editable} value={d.doc.content as Scene | null} onChange={(s, text) => d.change({ content: s as unknown as Record<string, unknown>, content_text: text })} joint={d.joint} others={together.others} onPoint={(p) => { point.current = p; together.moved() }} /></div>
    <Drawer data-action="canvas.page.comments" open={panel} onOpenChange={setPanel} title="Comments" width="w-[min(420px,100vw)]"><div className="flex h-11 items-center justify-between border-b border-line pr-2 pl-4"><h2 className="text-sm">Comments</h2><Button data-action="canvas.close" variant="ghost" onClick={() => setPanel(false)}>Close</Button></div><div className="min-h-0 flex-1 overflow-y-auto p-4"><UpdatesThread objectType="doc" objectId={id} /></div></Drawer>
    <VersionsDialog id={id} preview={false} open={versions} onOpenChange={setVersions} canRestore={d.editable} onRestored={() => void d.reload()} /><ShareDialog objectType="doc" objectId={id} open={share} onOpenChange={setShare} /><Confirm data-action="canvas.delete" open={gone} onOpenChange={setGone} title={`Delete “${title}”?`} body="You can restore it from the trash." action="Delete canvas" loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => router.push('/canvas') })} /></div>
}
