'use client'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, type Row } from '@/lib/api'
import { fromRow, isEmptyLine, mergeLines, toPayload, type Line } from '@/lib/billing'
import type { Check } from './doc-checks'

export type Ref = { id: string; kind: string; number: string | null; title: string | null; status: string; total: number; currency: string }
export type OrgCard = { name: string; base_currency?: string; settings?: Record<string, any> } // eslint-disable-line @typescript-eslint/no-explicit-any
export type Approval = { id: string; approver_id: string; approver_name: string; status: 'waiting' | 'pending' | 'approved' | 'rejected'; note: string | null; required: boolean; decided_at: string | null; step?: number; rule_id?: string | null; why?: string | null; stand_in_for?: string | null }
export type Needs = { needed: boolean; reasons: { rule_id: string | null; text: string; done: boolean; steps: { people: string[]; need: 'all' | 'any' }[] }[] }
export type Full = { document: Row; lines: Row[]; lines_version?: string; payments: Row[]; company: Row | null; contact: Row | null; project: Row | null; source: Ref | null; derived: Ref[]; org: OrgCard; approvals: Approval[]; approval?: Needs; client_order?: { id: string; number: string } | null; checks?: Check[] }
export const useFull = (id: string) => useQuery({ queryKey: ['documents', 'full', id], queryFn: () => api.get<Full>(`/documents/${id}/full`) })
const TOUCHED = ['documents', 'payments', 'deals', 'projects', 'time_entries', 'expenses', 'retainers', 'events', 'files', 'reports']
/** Runs a document action such as `send`; refreshes everything it can affect. `quiet` leaves errors to the caller's form. */
export function useDocAction(id: string, quiet = false) {
  const qc = useQueryClient()
  return useMutation({ meta: { quiet }, mutationFn: ({ path, body }: { path: string; body?: object }) => api.post<Row>(`/documents/${id}/${path}`, body ?? {}), onSuccess: () => { for (const k of TOUCHED) void qc.invalidateQueries({ queryKey: [k] }) } })
}
export type SaveState = 'saved' | 'dirty' | 'saving' | 'error' | 'invalid'
/** Lines are edited locally and saved shortly after typing stops, one request at a time. The server's copy replaces ours whenever nothing is pending. */
export function useLines(id: string, full: Full, enabled: boolean) {
  const qc = useQueryClient(); const [lines, setLines] = useState<Line[]>(() => full.lines.map(fromRow)); const [state, setState] = useState<SaveState>('saved'); const [problem, setProblem] = useState<{ message: string; index?: number } | null>(null)
  const now = useRef(lines), rev = useRef(0), done = useRef(0), running = useRef<Promise<boolean> | null>(null), timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const base = useRef({ lines: full.lines.map(fromRow), version: full.lines_version }) // what the server had when we last agreed with it
  const put = (l: Line[]) => { now.current = l; setLines(l) }
  const flush = useCallback(async (): Promise<boolean> => {
    clearTimeout(timer.current); if (running.current) { await running.current; return rev.current === done.current || flush() }
    if (rev.current === done.current) return true
    let kept = now.current.filter((l) => !isEmptyLine(l)); const bad = now.current.findIndex((l) => !isEmptyLine(l) && !l.name.trim())
    if (bad >= 0) { setState('invalid'); setProblem({ message: 'Give this line a name to save your changes', index: bad }); return false }
    let at = rev.current; setState('saving')
    const run = (async () => {
      try {
        const send = () => api.put<Full>(`/documents/${id}/lines`, toPayload(now.current), base.current.version ? { 'If-Match': base.current.version } : undefined)
        let r: Full | undefined
        for (let tries = 0; !r; tries++) try { r = await send() } catch (e) {
          if (!(e instanceof ApiError && e.status === 409 && base.current.version) || tries > 3) throw e
          const f = await api.get<Full>(`/documents/${id}/full`); if (f.document.status !== 'draft' || f.lines_version === base.current.version) throw e
          const theirs = f.lines.map(fromRow); put(mergeLines(base.current.lines, now.current, theirs)); base.current = { lines: theirs, version: f.lines_version }
          kept = now.current.filter((l) => !isEmptyLine(l)); at = rev.current; if (!tries) toast('Someone else is editing these lines too. Their changes and yours are both kept.')
        }
        done.current = at; setProblem(null); base.current = { lines: r.lines.map(fromRow), version: r.lines_version }
        if (r.lines.length === kept.length) { const saved = r.lines, ids = new Map(kept.map((l, i) => [l.key, saved[i]!.id])); put(now.current.map((l) => (ids.has(l.key) ? { ...l, id: ids.get(l.key) } : l))) }
        // A read that started before this write would bring the old lines back, so drop it and read again.
        const key = ['documents', 'full', id], reading = qc.isFetching({ queryKey: key }) > 0; if (reading) await qc.cancelQueries({ queryKey: key })
        qc.setQueryData(key, r); void qc.invalidateQueries({ queryKey: reading ? ['documents'] : ['documents', 'list'] }); setState(rev.current === at ? 'saved' : 'dirty'); return true
      } catch (e) {
        const m = e instanceof ApiError ? e.field?.match(/^lines\.(\d+)\./) : null; const l = m && kept[Number(m[1])]
        setState('error'); setProblem({ message: e instanceof Error ? e.message : 'Your changes were not saved', index: l ? now.current.findIndex((x) => x.key === l.key) : undefined }); return false
      }
    })()
    running.current = run; const ok = await run; running.current = null; return ok && rev.current !== done.current ? flush() : ok
  }, [id, qc])
  const change = useCallback((next: Line[] | ((l: Line[]) => Line[])) => { put(typeof next === 'function' ? next(now.current) : next); rev.current++; setState('dirty'); clearTimeout(timer.current); timer.current = setTimeout(() => void flush(), 700) }, [flush])
  useEffect(() => {
    if (rev.current !== done.current || running.current) return
    const own = new Map(now.current.filter((l) => l.id).map((l) => [l.id, l])), blanks = now.current.filter(isEmptyLine)
    base.current = { lines: full.lines.map(fromRow), version: full.lines_version }
    // Keep our keys so inputs hold focus, and keep the blank row someone may be about to type in.
    put([...full.lines.map((r) => { const l = fromRow(r); return { ...l, key: own.get(r.id)?.key ?? l.key } }), ...(enabled ? blanks : [])])
  }, [full.lines, full.lines_version, enabled])
  useEffect(() => { const warn = (e: BeforeUnloadEvent) => { if (rev.current !== done.current) { void flush(); e.preventDefault() } }; addEventListener('beforeunload', warn); return () => { removeEventListener('beforeunload', warn); void flush() } }, [flush])
  return { lines, change, flush, state, problem }
}
