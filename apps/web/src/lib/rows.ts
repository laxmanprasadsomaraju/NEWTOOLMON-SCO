'use client'
import { useQuery } from '@tanstack/react-query'
import { api } from './api'
/** Endpoints answer with a bare list or `{data,total}`; screens only want the rows. */
export const rowsOf = <T,>(r: T[] | { data?: T[] } | null | undefined): T[] => (Array.isArray(r) ? r : r?.data ?? [])
/** A read-only list from any endpoint. `key[0]` names what it shows, so realtime can refresh it. */
export const useRows = <T,>(key: unknown[], path: string, enabled = true, poll?: number) => useQuery({ queryKey: key, queryFn: async () => rowsOf(await api.get<T[] | { data: T[] }>(path)), enabled, refetchInterval: poll })
