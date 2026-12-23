'use client'
import { useQuery } from '@tanstack/react-query'
import { qs } from './api'
export type Article = { id: number; title: string; category?: string | null; summary?: string | null; body?: unknown; updatedAt: string }
export type Announcement = { id: number; title: string; body?: string | null; tone?: 'info' | 'success' | 'warning' | null; startsAt?: string | null; endsAt?: string | null }
export type Media = { id: number; url: string; alt: string; thumbnailURL?: string | null; sizes?: Record<string, { url?: string | null }> }
async function cms<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`/cms-api${path}`, { credentials: 'same-origin', ...init }).catch(() => { throw new Error("Can't reach the content service. Try again in a moment.") })
  const j = await res.json().catch(() => null)
  if (!res.ok) throw new Error(j?.errors?.[0]?.message ?? `The content service returned an error (${res.status})`)
  return j as T
}
export const useContent = <T,>(collection: string, params: Record<string, unknown> = {}, enabled = true) => useQuery({ queryKey: ['cms', collection, params], queryFn: () => cms<{ docs: T[] }>(`/${collection}${qs({ limit: 200, ...params })}`).then((r) => r.docs), enabled, staleTime: 300_000, retry: 1 })
export const useArticle = (id?: string) => useQuery({ queryKey: ['cms', 'article', id], queryFn: () => cms<Article>(`/articles/${id}`), enabled: !!id, staleTime: 300_000 })
/** Uploads an image to the media library. Everyone signed in may add; only the organisation can see it. */
export async function uploadImage(file: File, alt: string): Promise<Media> {
  if (!/^image\/(png|jpeg|webp|gif|avif)$/.test(file.type)) throw new Error('Choose a PNG, JPEG, WebP, GIF or AVIF image')
  if (file.size > 10 * 1024 * 1024) throw new Error('Choose an image under 10 MB')
  const f = new FormData(); f.set('file', file); f.set('_payload', JSON.stringify({ alt: alt || file.name }))
  return (await cms<{ doc: Media }>('/media', { method: 'POST', body: f })).doc
}
export const isCurrent = (a: Announcement, now = Date.now()) => (!a.startsAt || Date.parse(a.startsAt) <= now) && (!a.endsAt || Date.parse(a.endsAt) >= now)
