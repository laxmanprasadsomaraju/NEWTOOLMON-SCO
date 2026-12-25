'use client'
import { Maximize2, Minimize2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { IconButton } from '@/components/ui'
/** Gives the page the whole window. Escape or the same button brings the rest back. */
export function FullPage() {
  const [on, setOn] = useState(false), ref = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    const e = ref.current?.closest('[data-pane]')?.parentElement; if (!on || !e) return; e.setAttribute('data-full', '')
    const key = (k: KeyboardEvent) => { if (k.key === 'Escape' && !k.defaultPrevented && !document.querySelector('[role=dialog],[role=menu],[role=listbox]') && !(k.target as HTMLElement).closest?.('input,textarea,[contenteditable=true]')) setOn(false) }
    addEventListener('keydown', key); return () => { removeEventListener('keydown', key); e.removeAttribute('data-full') }
  }, [on])
  return <span ref={ref} className="flex max-md:hidden"><IconButton data-action="shell.full-page" label={on ? 'Leave full page' : 'Full page'} aria-pressed={on} icon={on ? Minimize2 : Maximize2} onClick={() => setOn(!on)} /></span>
}
