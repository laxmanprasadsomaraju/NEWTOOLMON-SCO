'use client'
import { X } from 'lucide-react'
import type { ReactNode } from 'react'
import { Drawer, IconButton } from '@/components/ui'
/** A drawer with a title bar and a scrolling body. */
export function SidePanel({ title, onClose, children, actions, open = true }: { title: string; onClose: () => void; children: ReactNode; actions?: ReactNode; open?: boolean }) {
  return <Drawer data-action="side-panel.drawer" open={open} onOpenChange={(v) => !v && onClose()} title={title}><header className="flex shrink-0 items-center gap-2 border-b border-line py-3 pr-3 pl-5"><h2 className="min-w-0 flex-1 truncate text-lg">{title}</h2>{actions}<IconButton data-action="side-panel.close" label="Close" icon={X} onClick={onClose} /></header><div className="min-h-0 flex-1 overflow-auto px-5 py-4">{children}</div></Drawer>
}
