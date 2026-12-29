'use client'
import dynamic from 'next/dynamic'
import type { ComponentType } from 'react'
import { useMe } from '@/lib/data'
import { Empty, Skeleton } from '@/components/ui'
import { allowed, SECTIONS } from './nav'
const load = (f: () => Promise<ComponentType>) => dynamic(f, { loading: () => <Skeleton className="h-80" /> })
const PAGES: Record<string, ComponentType> = {
  profile: load(() => import('./profile').then((m) => m.Profile)), security: load(() => import('./security').then((m) => m.Security)), notifications: load(() => import('./notifications').then((m) => m.NotificationSettings)), api: load(() => import('./api-access').then((m) => m.ApiAccess)),
  mailboxes: load(() => import('../mail/settings').then((m) => m.Mailboxes)), assistant: load(() => import('../assistant/settings').then((m) => m.AssistantSettings)), agents: load(() => import('../agents').then((m) => m.Agents)), 'try-api': load(() => import('./try-api').then((m) => m.TryApi)),
  organisation: load(() => import('./organisation').then((m) => m.Organisation)), company: load(() => import('./company').then((m) => m.CompanyDetails)), members: load(() => import('./members').then((m) => m.Members)), bundles: load(() => import('./bundles').then((m) => m.Bundles)), teams: load(() => import('./teams').then((m) => m.Teams)), people: load(() => import('./people').then((m) => m.People)), targets: load(() => import('./targets').then((m) => m.Targets)),
  fields: load(() => import('./custom-fields').then((m) => m.CustomFieldSettings)), tags: load(() => import('./simple').then((m) => m.Tags)), holidays: load(() => import('./simple').then((m) => m.Holidays)), rooms: load(() => import('./simple').then((m) => m.Rooms)), approvals: load(() => import('./approvals').then((m) => m.ApprovalRules)), recurring: load(() => import('./recurring').then((m) => m.Recurring)), templates: load(() => import('./templates').then((m) => m.Templates)),
  server: load(() => import('./server').then((m) => m.Server)), emergency: load(() => import('./emergency').then((m) => m.Emergency)), protection: load(() => import('./protection').then((m) => m.Protection)), signing: load(() => import('./signing').then((m) => m.Signing)), privacy: load(() => import('../privacy').then((m) => m.Privacy)), email: load(() => import('./logs').then((m) => m.Outbox)), audit: load(() => import('./logs').then((m) => m.Audit)), export: load(() => import('./simple').then((m) => m.Export)), content: load(() => import('./simple').then((m) => m.Content)),
}
export function SettingsPage({ section }: { section: string }) {
  const me = useMe().data, s = SECTIONS.flatMap((g) => g.links).find((l) => l.key === section), Page = PAGES[section]
  if (!s || !Page) return <Empty title="There is no such setting" body="Pick one from the list." />; if (!me) return <Skeleton className="h-80" />
  return allowed(s, me.role) ? <Page /> : <Empty title="You can't change this" body="Ask an administrator of your organisation." />
}
