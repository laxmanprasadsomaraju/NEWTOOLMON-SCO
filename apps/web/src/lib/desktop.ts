'use client'
import { useEffect, useRef } from 'react'
import { api } from './api'
/** Pops up what just reached the inbox, on devices where someone asked for it, while the tab is out of sight. */
export function useDesktopNotices(unread?: number) {
  const seen = useRef<number | null>(null)
  useEffect(() => {
    if (unread === undefined) return
    const before = seen.current; seen.current = unread
    if (before === null || unread <= before || !document.hidden || !('Notification' in window) || Notification.permission !== 'granted' || localStorage.getItem('ks:desktop') !== '1') return
    void api.get<{ data: { id: string; title: string; body: string | null; url: string | null }[] }>(`/notifications?unread=true&limit=${Math.min(3, unread - before)}`).then((r) => { for (const n of r.data) { try { const x = new Notification(n.title, { body: n.body ?? undefined, tag: n.id, icon: '/icon.svg' }); x.onclick = () => { window.focus(); if (n.url) location.assign(n.url); x.close() } } catch { /* not allowed here */ } } }, () => {})
  }, [unread])
}
