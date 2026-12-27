'use client'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { api } from './api'
import { useMe, type Me } from './data'
export type HomeSettings = { hidden?: string[]; setup?: { dismissed?: boolean; seen?: string[] } }
export type NavSettings = { hidden?: string[] }
export type SavedPage = { id: string; name: string; href: string }
/** Per-person preferences kept with the account, so they follow you between devices. Saved whole: the endpoint replaces the object. */
export function useUserSetting<T extends object>(key: string): [T, (patch: Partial<T>) => Promise<unknown>] {
  const qc = useQueryClient(), me = useMe(), all = me.data?.user.settings ?? {}
  const save = useMutation({
    mutationFn: (settings: Record<string, unknown>) => api.patch('/auth/me', { settings }),
    onMutate: (settings) => { const old = qc.getQueryData<Me>(['me']); if (old) qc.setQueryData<Me>(['me'], { ...old, user: { ...old.user, settings } }); return old },
    onError: (_e, _v, old) => { if (old) qc.setQueryData(['me'], old) },
  })
  return [(all[key] ?? {}) as T, (patch) => { const now = qc.getQueryData<Me>(['me'])?.user.settings ?? all; return save.mutateAsync({ ...now, [key]: { ...(now[key] as object), ...patch } }).catch(() => null) }]
}
