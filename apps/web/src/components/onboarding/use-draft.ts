'use client'
/** The draft of a plan while it is written: saves by itself, can be taken back step by step, and says when somebody else was faster. */
import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, ApiError } from '@/lib/api'
import type { Content, FullPlan } from './lib'
import { did, redo, start, undo, type Past } from './plan-edit'

export type Saving = 'saved' | 'saving' | 'waiting' | 'error' | 'conflict'
export type Change = (f: (c: Content) => Content, what?: string) => void
export function useDraft(plan: FullPlan) {
  const qc = useQueryClient(), key = ['onboarding', 'plan', plan.id], [past, setPast] = useState<Past>(() => start(plan.draft)), [state, setState] = useState<Saving>('saved'), [message, setMessage] = useState('')
  const rev = useRef(plan.rev), kept = useRef<Content>(plan.draft), now = useRef(past.now), timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined), busy = useRef<Promise<void> | null>(null); now.current = past.now
  const take = useCallback((v: FullPlan) => { rev.current = v.rev; kept.current = v.draft; now.current = v.draft; setPast((p) => did(p, v.draft)); setState('saved'); setMessage(''); qc.setQueryData(key, v) }, [plan.id]) // eslint-disable-line react-hooks/exhaustive-deps
  const save = useCallback(async (force?: number): Promise<void> => {
    clearTimeout(timer.current); if (busy.current) await busy.current; const content = now.current; if (content === kept.current && !force) return
    const work = (async () => { setState('saving'); try { const v = await api.put<FullPlan>(`/onboarding/plans/${plan.id}/draft`, { rev: force ?? rev.current, content }); rev.current = v.rev; kept.current = content; qc.setQueryData(key, v); setState(now.current === content ? 'saved' : 'waiting'); setMessage('') } catch (e) { const c = e instanceof ApiError && e.status === 409; setState(c ? 'conflict' : 'error'); setMessage((e as Error).message); throw e } })()
    busy.current = work.catch(() => {}); try { await work } finally { busy.current = null }
  }, [plan.id]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (state === 'conflict') return; if (past.now === kept.current) { /* Taken back and brought back: nothing is left to save. */ if (!busy.current) { setState('saved'); setMessage('') } return } setState((s) => (s === 'saving' ? s : 'waiting')); clearTimeout(timer.current); timer.current = setTimeout(() => void save().catch(() => {}), 700); return () => clearTimeout(timer.current) }, [past.now, state === 'conflict', save]) // eslint-disable-line react-hooks/exhaustive-deps
  // Somebody else saved. With nothing of ours waiting, simply show it.
  useEffect(() => { if (plan.rev > rev.current && now.current === kept.current && !busy.current) take(plan) }, [plan, take])
  useEffect(() => { const warn = (e: BeforeUnloadEvent) => { if (now.current !== kept.current) { void save().catch(() => {}); e.preventDefault() } }; addEventListener('beforeunload', warn); return () => { removeEventListener('beforeunload', warn); if (now.current !== kept.current) void save().catch(() => {}) } }, [save])
  const change: Change = useCallback((f, what) => setPast((p) => did(p, f(p.now), what)), [])
  return { content: past.now, change, take, save, state, message, canUndo: past.back.length > 0, canRedo: past.ahead.length > 0, undo: () => setPast(undo), redo: () => setPast(redo),
    /** After a conflict: what the other person wrote, or ours over it. */
    theirs: async () => take(await api.get<FullPlan>(`/onboarding/plans/${plan.id}`)), ours: async () => { const v = await api.get<FullPlan>(`/onboarding/plans/${plan.id}`); await save(v.rev) } }
}
export type Draft = ReturnType<typeof useDraft>
