'use client'
/** Shared server-state hooks. Every query key starts with the thing it reads so realtime can invalidate it. */
import type { Status } from './presence'
import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, qs, type Filter, type Page, type Row } from './api'

export type Module = 'work' | 'crm' | 'projects' | 'resourcing' | 'time' | 'finance' | 'agreements' | 'ontology' | 'onboarding' | 'admin' | 'privacy'
/** Something an owner switched off for now. */
export type Stop = { id: string; kind: 'outside' | 'agents' | 'sending' | 'people' | 'project'; project_id: string | null; project: string | null; note: string | null; started_by: string | null; started_at: string }
export type Me = { stops?: Stop[]; user: { id: string; name: string; email: string; color: string; avatar_url: string | null; title: string | null; phone: string | null; timezone: string | null; totp_enabled: boolean; has_passkey?: boolean; settings: Record<string, unknown> }; org: { id: string; name: string; slug: string; base_currency: string; timezone: string; week_start: number; workdays: number[]; hours_per_day: number; time_locked_until: string | null; require_2fa: boolean; default_reach?: 'assigned' | 'team' | 'all'; settings: Record<string, unknown> }; role: 'owner' | 'admin' | 'manager' | 'member' | 'viewer' | 'custom' | 'guest'; grants: string[]; reach?: 'assigned' | 'team' | 'all'; orgs: { id: string; name: string; role: string }[]; portal?: boolean; must_setup_2fa?: boolean; signed_in_with?: 'password' | 'passkey' | 'sso' | 'token'; policy?: { tokens: boolean; links: boolean; guests: boolean; exports: boolean; token_max_days: number | null; sso: boolean }; modules: { key: Module; read: boolean; write: boolean; delete: boolean; analytics: boolean }[] }
export type FieldType = 'text' | 'long' | 'int' | 'num' | 'money' | 'pct' | 'date' | 'datetime' | 'bool' | 'json' | 'tags' | 'uuid' | 'enum' | 'ref' | 'refs'
export type Field = { name: string; type: FieldType; of?: string | string[]; required: boolean; readonly: boolean }
export type Resource = { key: string; singular: string; label: string; module: Module; icon: string; title: string; sort: string; fields: Field[]; can_write: boolean }
export type Member = { user_id: string; name: string; email: string; color: string; avatar_url: string | null; title: string | null; role: Me['role']; grants: string[]; bundle_ids?: string[]; reach?: string | null; active: boolean; team_ids: string[]; status?: Status | null; away_until?: string | null }

export const useMe = () => useQuery({ queryKey: ['me'], queryFn: () => api.get<Me>('/auth/me'), staleTime: 300_000 })
export function useCan() { const { data } = useMe(); return (m: Module, what: boolean | 'delete' | 'analytics' = false) => !!data?.modules.find((x) => x.key === m)?.[what === true ? 'write' : what || 'read'] }
export const useSchema = () => useQuery({ queryKey: ['schema'], queryFn: () => api.get<{ resources: Resource[] }>('/schema'), staleTime: Infinity })
export function useResource(key: string) { return useSchema().data?.resources.find((r) => r.key === key) }
export const useMembers = () => useQuery({ queryKey: ['members'], queryFn: () => api.get<Member[]>('/org/members'), staleTime: 300_000 })
export function useMember(id?: string | null) { return useMembers().data?.find((m) => m.user_id === id) }

export type ListParams = { filter?: Filter; q?: string; sort?: string; limit?: number; offset?: number; trashed?: boolean }
export const useList = <T extends Row = Row>(resource: string, p: ListParams = {}, enabled = true) => useQuery({ queryKey: [resource, 'list', p], queryFn: () => api.get<Page<T>>(`/r/${resource}${qs(p)}`), enabled, placeholderData: keepPreviousData })
export const useRow = <T extends Row = Row>(resource: string, id?: string | null) => useQuery({ queryKey: [resource, 'row', id], queryFn: () => api.get<T>(`/r/${resource}/${id}`), enabled: !!id })
/** Create (no id) or update (id) a record, then refresh everything derived from that resource. */
export function useSave(resource: string, quiet = false) {
  const qc = useQueryClient()
  return useMutation({ meta: { quiet }, mutationFn: ({ id, ...b }: Partial<Row>) => id ? api.patch<Row>(`/r/${resource}/${id}`, b) : api.post<Row>(`/r/${resource}`, b), onSuccess: () => qc.invalidateQueries({ queryKey: [resource] }) })
}
export function useRemove(resource: string) { const qc = useQueryClient(); return useMutation({ mutationFn: (id: string) => api.del(`/r/${resource}/${id}`), onSuccess: () => qc.invalidateQueries({ queryKey: [resource] }) }) }
/** Any other endpoint: `useAction((id) => api.post(...), ['documents'])`. */
export function useAction<V, R>(fn: (v: V) => Promise<R>, invalidate: string[] = [], quiet = false) { const qc = useQueryClient(); return useMutation({ meta: { quiet }, mutationFn: fn, onSuccess: () => Promise.all(invalidate.map((k) => qc.invalidateQueries({ queryKey: [k] }))) }) }
