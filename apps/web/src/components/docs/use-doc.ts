'use client'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import { api, qs, type Page, type Row } from '@/lib/api'
import { Autosaver, type SaveState } from '@/lib/autosave'
import { useCan } from '@/lib/data'
export type Doc = Row & { kind: 'doc' | 'canvas' | 'note'; title: string; icon: string | null; cover: string | null; workspace_id: string | null; parent_id: string | null; content: Record<string, unknown> | null; content_text: string; visibility: 'main' | 'private'; object_type: string | null; object_id: string | null; version: number; position: number; locked: boolean }
export type DocPatch = Pick<Doc, 'title' | 'content' | 'content_text'>
/** The open editor. `take` brings what others saved into it and says what it holds then; null when that can't be done. */
export type Joint = { busy: () => boolean; take: (base: Doc['content'], theirs: Doc['content']) => { content: Doc['content']; content_text: string; same: boolean } | null }
/** The page tree needs titles, not bodies. */
export const useDocTree = (kind: 'doc' | 'canvas') => useQuery({ queryKey: ['docs', 'tree', kind], staleTime: 60_000, queryFn: () => api.get<Page<Doc>>(`/r/docs${qs({ filter: { field: 'kind', op: 'eq', value: kind }, fields: 'id,title,icon,parent_id,position,kind,visibility,workspace_id,created_by,updated_at,locked', limit: 1000, sort: 'position' })}`).then((r) => r.data) })
/**
 * One doc with autosave. What others save is joined into the open editor (`joint`), also under unsaved edits.
 * Without an editor that can do that, `epoch` changes when the content was replaced, and the editor restarts from it.
 */
export function useDoc(id: string) {
  const qc = useQueryClient(), can = useCan(); const q = useQuery({ queryKey: ['docs', 'row', id], queryFn: () => api.get<Doc>(`/r/docs/${id}`), staleTime: Infinity })
  const [state, setState] = useState<SaveState>('saved'), [message, setMessage] = useState(''), [epoch, setEpoch] = useState(0), [base, setBase] = useState<Doc | null>(null); const saver = useRef<Autosaver<DocPatch> | null>(null)
  const joint = useRef<Joint | null>(null), known = useRef<Doc | null>(null), [joined, setJoined] = useState<{ title: string; content: Doc['content'] } | null>(null)
  const version = q.data?.version, key = ['docs', 'row', id], newer = (r: Doc) => qc.setQueryData<Doc>(key, (o) => (o && o.version > r.version ? o : r))
  const join = (d: Doc) => {
    const s = saver.current, b = known.current; if (!s || !b || !joint.current) return null; const t = joint.current.take(b.content, d.content); if (!t) return null
    const mine = s.pending?.title, title = mine !== undefined && mine !== b.title ? mine : d.title, patch: Partial<DocPatch> = { ...(title !== d.title && { title }), ...(s.pending?.content !== undefined && !t.same && { content: t.content, content_text: t.content_text }) }
    known.current = d; setJoined({ title, content: t.content }); return { version: d.version, patch: Object.keys(patch).length ? patch : null }
  }
  const settle = () => {
    const s = saver.current, d = qc.getQueryData<Doc>(key); if (!s || !d || s.saving || s.state === 'conflict' || d.version <= s.version) return
    if (joint.current?.busy()) { setTimeout(settle, 300); return }
    const r = join(d); if (r) return s.rebase(r.version, r.patch)
    // With nothing of ours pending, just show it; otherwise our next save reports the conflict.
    if (!s.dirty) { s.takeTheirs(d.version); known.current = d; setBase(d); setEpoch((e) => e + 1) }
  }
  useEffect(() => {
    if (!q.data) return; if (saver.current) return settle()
    const s = new Autosaver<DocPatch>(q.data.version, async (patch, v) => { const r = await api.patch<Doc>(`/r/docs/${id}`, patch, { 'If-Match': String(v) }); known.current = r; newer(r); if ('title' in patch) qc.setQueryData<Doc[]>(['docs', 'tree', r.kind], (o) => o?.map((d) => (d.id === id ? { ...d, title: r.title } : d))); return r }, (x, m) => { setState(x); setMessage(m); queueMicrotask(settle) })
    s.onStale = async () => { const d = await latest(); while (joint.current?.busy()) await new Promise((r) => setTimeout(r, 200)); const r = join(d); if (r) newer(d); return r }
    saver.current = s; known.current = q.data; setBase(q.data)
  }, [version]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const flush = () => { if (document.visibilityState === 'hidden') void saver.current?.flush() }, warn = (e: BeforeUnloadEvent) => { if (saver.current?.dirty) { void saver.current.flush(); e.preventDefault() } }
    document.addEventListener('visibilitychange', flush); addEventListener('beforeunload', warn)
    return () => { document.removeEventListener('visibilitychange', flush); removeEventListener('beforeunload', warn); const s = saver.current; void s?.flush().finally(() => s.stop()); saver.current = null }
  }, [id])
  const latest = () => api.get<Doc>(`/r/docs/${id}`)
  const replace = (d: Doc) => { saver.current?.takeTheirs(d.version); known.current = d; qc.setQueryData(key, d); setBase(d); setEpoch((e) => e + 1) }
  return {
    doc: q.data, base, error: q.error, retry: q.refetch, epoch, joint, joined, known, live: (on: boolean) => { if (saver.current) saver.current.live = on }, state, message, editable: can('work', true) && !q.data?.locked, change: (p: Partial<DocPatch>) => saver.current?.change(p),
    keepMine: async () => { const d = await latest(); await saver.current?.keepMine(d.version) }, takeTheirs: async () => replace(await latest()), reload: async () => replace(await latest()),
    /** Settings such as cover or lock, saved at once on top of whatever text is pending. */
    patch: async (p: Partial<Doc>) => { await saver.current?.flush(); const s = joint.current ? null : saver.current; const r = await api.patch<Doc>(`/r/docs/${id}`, p, s ? { 'If-Match': String(s.version) } : undefined); if (s) { s.version = r.version; known.current = r } newer(r); void qc.invalidateQueries({ queryKey: ['docs', 'tree'] }); return r },
  }
}
