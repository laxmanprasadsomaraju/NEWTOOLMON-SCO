'use client'
import { useSyncExternalStore } from 'react'
const useMedia = (q: string, server: boolean) => useSyncExternalStore((f) => { const m = matchMedia(q); m.addEventListener('change', f); return () => m.removeEventListener('change', f) }, () => matchMedia(q).matches, () => server)
/** Whether there is room for a panel beside the content. */
export const useWide = () => useMedia('(min-width: 1024px)', true)
/** Whether a table with a column per day would have to scroll sideways. */
export const usePhone = () => useMedia('(max-width: 639px)', false)
