'use client'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import type { JSONContent } from '@tiptap/react'
import { useEffect, useRef, useState } from 'react'
import { api, type Row } from '@/lib/api'
import { Autosaver, type SaveState } from '@/lib/autosave'
import { useAction } from '@/lib/data'
import type { Check, Field, Full, Recipient } from '@/lib/agreements/types'

export const useFull = (id: string) => useQuery({ queryKey: ['agreements', 'full', id], queryFn: () => api.get<Full>(`/agreements/${id}/full`) })
export const useCheck = (id: string, on = true) => useQuery({ queryKey: ['agreements', 'check', id], queryFn: () => api.get<Check>(`/agreements/${id}/check`), enabled: on, staleTime: 0 })
/** Any verb on one agreement, then refresh everything that shows it. */
export const useVerb = (id: string, quiet = false) => useAction(({ path, body }: { path: string; body?: unknown }) => api.post<Row & { url?: string }>(`/agreements/${id}/${path}`, body ?? {}), ['agreements', 'documents', 'deals', 'context', 'events'], quiet)

type Draft = { content: JSONContent | null; variables: Record<string, unknown>; recipients: Recipient[]; fields: Field[] }
const out = (r: Recipient) => ({ id: r.id, role: r.role, role_key: r.role_key, name: r.name, email: r.email, phone: r.phone || null, contact_id: r.contact_id, user_id: r.user_id, sign_order: r.sign_order, auth: r.auth, country: r.country || null, language: r.language || null, meaning: r.meaning || null, ...(r.access_code ? { access_code: r.access_code } : {}) })
const outField = ({ value: _v, ...f }: Field, i: number) => ({ ...f, position: i })
/** What is being written, saved as it changes. People are saved before fields, because fields point at them. */
export function useDraft(full: Full) {
  const id = full.agreement.id, qc = useQueryClient(), start = (): Draft => ({ content: full.agreement.content ?? null, variables: (full.agreement.variables as Record<string, unknown>) ?? {}, recipients: full.recipients, fields: full.fields })
  const [d, setD] = useState<Draft>(start), [state, setState] = useState<SaveState>('saved'), [message, setMessage] = useState(''), saver = useRef<Autosaver<Draft> | null>(null)
  useEffect(() => {
    const s = new Autosaver<Draft>(0, async (p) => {
      if (p.content !== undefined || p.variables) await api.patch(`/r/agreements/${id}`, { ...(p.content !== undefined && { content: p.content }), ...(p.variables && { variables: p.variables }) })
      if (p.recipients) await api.put(`/agreements/${id}/recipients`, p.recipients.map(out)); if (p.fields) await api.put(`/agreements/${id}/fields`, p.fields.map(outField))
      void qc.invalidateQueries({ queryKey: ['agreements', 'check', id] }); if (p.recipients) void qc.invalidateQueries({ queryKey: ['agreements', 'full', id] }); return { version: 0 }
    }, (x, m) => { setState(x === 'conflict' ? 'error' : x); setMessage(m) }, 700); saver.current = s
    const warn = (e: BeforeUnloadEvent) => { if (s.dirty) { void s.flush(); e.preventDefault() } }; addEventListener('beforeunload', warn)
    return () => { removeEventListener('beforeunload', warn); void s.flush().finally(() => s.stop()) }
  }, [id, qc])
  // Someone else's change shows up when nothing of ours is waiting.
  useEffect(() => { if (!saver.current?.dirty) setD((o) => ({ ...start(), content: JSON.stringify(o.content) === JSON.stringify(full.agreement.content ?? null) ? o.content : full.agreement.content ?? null })) }, [full]) // eslint-disable-line react-hooks/exhaustive-deps
  const change = (p: Partial<Draft>) => { setD((o) => ({ ...o, ...p })); saver.current?.change(p) }
  return { ...d, change, state, message, flush: async () => { await saver.current?.flush(); return saver.current?.state === 'saved' } }
}
export type DraftApi = ReturnType<typeof useDraft>
