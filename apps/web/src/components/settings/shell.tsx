'use client'
import Link from 'next/link'
import { usePathname, useRouter } from 'next/navigation'
import type { ReactNode } from 'react'
import { useMe } from '@/lib/data'
import { cn } from '@/lib/format'
import { PageFrame, Select } from '@/components/ui'
import { allowed, SECTIONS, titleFor } from './nav'
export function SettingsShell({ children }: { children: ReactNode }) {
  const at = usePathname().split('/')[2] ?? 'profile', role = useMe().data?.role, router = useRouter(), groups = SECTIONS.map((g) => ({ ...g, links: g.links.filter((l) => allowed(l, role)) })).filter((g) => g.links.length)
  return <PageFrame title={titleFor(at) ?? 'Settings'} crumbs={[{ label: 'Settings', href: '/settings/profile' }]}><div className="grid grid-cols-[minmax(0,1fr)] gap-6 lg:grid-cols-[13rem_minmax(0,1fr)] lg:gap-10"><Select data-action="settings.shell.section" aria-label="Section" className="lg:hidden" value={at} options={groups.flatMap((g) => g.links.map((l) => ({ value: l.key, label: l.label, hint: g.title })))} onChange={(k) => k && router.push(`/settings/${k}`)} />
    <nav aria-label="Settings" className="hidden content-start gap-5 lg:grid">{groups.map((g) => <div key={g.title}><p className="mb-1 px-2 text-xs font-medium text-ink-3">{g.title}</p><ul>{g.links.map((l) => <li key={l.key} data-item={l.key}><Link data-action="settings.shell.open-settings" href={`/settings/${l.key}`} aria-current={at === l.key ? 'page' : undefined} className={cn('block rounded-md px-2 py-1.5 text-sm hover:bg-hover', at === l.key && 'bg-active font-medium')}>{l.label}</Link></li>)}</ul></div>)}</nav><div className="max-w-4xl min-w-0">{children}</div></div></PageFrame>
}
