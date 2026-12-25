'use client'
import { CalendarClock, DoorOpen, FileSignature, FileStack, Pilcrow, ReceiptText } from 'lucide-react'
import Link from 'next/link'
import { usePathname } from 'next/navigation'
import { useCan, type Module } from '@/lib/data'
import { cn } from '@/lib/format'

const PAGES: { href: string; label: string; icon: typeof FileStack; needs: Module }[] = [
  { href: '/agreements', label: 'Agreements', icon: FileSignature, needs: 'agreements' }, { href: '/quotes', label: 'Quotes', icon: ReceiptText, needs: 'finance' }, { href: '/agreements/templates', label: 'Templates', icon: FileStack, needs: 'agreements' },
  { href: '/agreements/clauses', label: 'Clauses', icon: Pilcrow, needs: 'agreements' }, { href: '/rooms', label: 'Rooms', icon: DoorOpen, needs: 'agreements' }, { href: '/agreements/calendar', label: 'Dates', icon: CalendarClock, needs: 'agreements' },
]
/** Everything a client reads, accepts or signs is one place: the same row of tabs on each of its pages. */
export function PaperTabs() {
  const path = usePathname(), can = useCan(), pages = PAGES.filter((p) => can(p.needs)); if (pages.length < 2) return null
  return <nav aria-label="Quotes and agreements" className="flex gap-1 overflow-x-auto border-b border-line px-4 sm:px-6">{pages.map((p) => <Link key={p.href} data-item={p.href} data-action="agreements.hub.page" data-value={p.href} href={p.href} aria-current={path === p.href ? 'page' : undefined} className={cn('-mb-px flex h-9 shrink-0 items-center gap-1.5 border-b-2 border-transparent px-2.5 text-sm font-medium -outline-offset-2 text-ink-2 hover:text-ink [&_svg]:size-4', path === p.href && 'border-accent text-ink')}><p.icon />{p.label}</Link>)}</nav>
}
