'use client'
import { useSyncExternalStore } from 'react'
const Q = '(min-width: 1024px)'
/** Whether there is room for a panel beside the content. */
export const useWide = () => useSyncExternalStore((f) => { const m = matchMedia(Q); m.addEventListener('change', f); return () => m.removeEventListener('change', f) }, () => matchMedia(Q).matches, () => true)
