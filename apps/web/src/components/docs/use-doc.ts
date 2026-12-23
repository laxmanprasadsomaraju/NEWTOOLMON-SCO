'use client'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import { api, qs, type Page, type Row } from '@/lib/api'
import { Autosaver, type SaveState } from '@/lib/autosave'
import { useCan } from '@/lib/data'
export type Doc = Row & { kind: 'doc' | 'canvas' | 'note'; title: string; icon: string | null; cover: string | null; workspace_id: string | null; parent_id: string | null; content: Record<string, unknown> | null; content_text: string; visibility: 'main' | 'private'; object_type: string | null; object_id: string | null; version: number; position: number; locked: boolean }
export type DocPatch = Pick<Doc, 'title' | 'content' | 'content_text'>
/** The page tree needs titles, not bodies. */
export const useDocTree = (kind: 'doc' | 'canvas') => useQuery({ queryKey: ['docs', 'tree', kind], staleTime: 60_000, queryFn: () => api.get<Page<Doc>>(`/r/docs${qs({ filter: { field: 'kind', op: 'eq', value: kind }, fields: 'id,title,icon,parent_id,position,kind,visibility,workspace_id,created_by,updated_at,locked', limit: 1000, sort: 'position' })}`).then((r) => r.data) })
/** One doc with autosave. `epoch` changes when the content was replaced from outside, so the editor should restart from it. */
export function useDoc(id: string) {
  const qc = useQueryClient(), can = useCan(); const q = useQuery({ queryKey: ['docs', 'row', id], queryFn: () => api.get<Doc>(`/r/docs/${id}`), staleTime: Infinity })
  const [state, setState] = useState<SaveState>('saved'), [message, setMessage] = useState(''), [epoch, setEpoch] = useState(0), [base, setBase] = useState<Doc | null>(null); const saver = useRef<Autosaver<DocPatch> | null>(null)
  const version = q.data?.version
  useEffect(() => {
    if (!q.data) return; const s = saver.current
    if (!s) { saver.current = new Autosaver<DocPatch>(q.data.version, async (patch, v) => { const r = await api.patch<Doc>(`/r/docs/${id}`, patch, { 'If-Match': String(v) }); qc.setQueryData(['docs', 'row', id], r); if ('title' in patch) qc.setQueryData<Doc[]>(['docs', 'tree', r.kind], (o) => o?.map((d) => (d.id === id ? { ...d, title: r.title } : d))); return r }, (x, m) => { setState(x); setMessage(m) }); setBase(q.data); return }
    // Someone else saved. With nothing of ours pending, just show it; otherwise our next save reports the conflict.
    if (q.data.version > s.version && !s.dirty) { s.takeTheirs(q.data.version); setBase(q.data); setEpoch((e) => e + 1) }
  }, [version]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const flush = () => { if (document.visibilityState === 'hidden') void saver.current?.flush() }, warn = (e: BeforeUnloadEvent) => { if (saver.current?.dirty) { void saver.current.flush(); e.preventDefault() } }
    document.addEventListener('visibilitychange', flush); addEventListener('beforeunload', warn)
    return () => { document.removeEventListener('visibilitychange', flush); removeEventListener('beforeunload', warn); const s = saver.current; void s?.flush().finally(() => s.stop()); saver.current = null }
  }, [id])
  const latest = () => api.get<Doc>(`/r/docs/${id}`)
  const replace = (d: Doc) => { saver.current?.takeTheirs(d.version); qc.setQueryData(['docs', 'row', id], d); setBase(d); setEpoch((e) => e + 1) }
  return {
    doc: q.data, base, error: q.error, retry: q.refetch, epoch, state, message, editable: can('work', true) && !q.data?.locked, change: (p: Partial<DocPatch>) => saver.current?.change(p),
    keepMine: async () => { const d = await latest(); await saver.current?.keepMine(d.version) }, takeTheirs: async () => replace(await latest()), reload: async () => replace(await latest()),
    /** Settings such as cover or lock, saved at once on top of whatever text is pending. */
    patch: async (p: Partial<Doc>) => { await saver.current?.flush(); const s = saver.current; const r = await api.patch<Doc>(`/r/docs/${id}`, p, s ? { 'If-Match': String(s.version) } : undefined); if (s) s.version = r.version; qc.setQueryData(['docs', 'row', id], r); void qc.invalidateQueries({ queryKey: ['docs', 'tree'] }); return r },
  }
}
