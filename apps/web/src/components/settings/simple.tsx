'use client'
import Link from 'next/link'
import { ExternalLink } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { useMe } from '@/lib/data'
import { RecordTable } from '@/components/records'
import { Button, Pill } from '@/components/ui'
import { Panel, Setting } from './parts'
export const Tags = () => <Panel title="Tags" body="One shared list for deals, companies, projects and everything else that can be tagged. Renaming a tag here renames it in this list only; records keep the text they were given."><RecordTable resource="tags" sort="name" columns={['name', { key: 'color', render: (r) => <Pill color={r.color ?? undefined}>{r.name}</Pill>, label: 'Looks like', sortable: false }]} empty={{ title: 'No tags yet' }} /></Panel>
export const Holidays = () => <Panel title="Holidays" body="Days nobody is expected to work. The planner and capacity reports leave them out."><RecordTable resource="holidays" sort="date" columns={['date', 'name', 'region']} empty={{ title: 'No holidays yet', body: 'Add public holidays and company closures.' }} /></Panel>
export function Export() {
  const owner = useMe().data?.role === 'owner', [busy, setBusy] = useState(false)
  // Fetched rather than linked, so a refusal is explained here instead of replacing the page.
  const run = async () => {
    setBusy(true)
    try {
      const r = await fetch('/api/v1/org/export', { credentials: 'same-origin' }); if (!r.ok) throw new Error((await r.json().catch(() => null))?.error?.message ?? `The export failed (${r.status})`)
      const url = URL.createObjectURL(await r.blob()), a = document.createElement('a'); a.href = url; a.download = /filename="?([^";]+)/.exec(r.headers.get('content-disposition') ?? '')?.[1] ?? 'keystead-export.json'; a.click(); setTimeout(() => URL.revokeObjectURL(url), 10_000)
    } catch (e) { toast.error('Nothing was downloaded', { description: e instanceof Error ? e.message : undefined }) } finally { setBusy(false) }
  }
  return <><Panel title="Everything in one file" body="All records of the organisation as JSON, for a backup or to take elsewhere. Uploaded files are listed but not included." actions={<Button data-action="settings.simple.download-export" variant="primary" loading={busy} disabled={!owner} onClick={run}>Download export</Button>}>{!owner && <p className="text-sm text-ink-2">Only an owner can export the whole organisation.</p>}</Panel><Panel title="One table at a time" body={<>Any record type can be downloaded as a spreadsheet file under <Link data-action="settings.simple.all-records" className="text-accent-ink underline" href="/r">all records</Link>.</>} /></>
}
export function Content() {
  const L = ({ to, label, hint }: { to: string; label: string; hint: string }) => <Setting label={label} hint={hint}><a data-action="settings.simple.open-in-a-new-tab" href={to} target="_blank" rel="noreferrer" className="inline-flex h-8.5 items-center gap-1.5 rounded-md border border-line-strong px-3 text-sm font-medium hover:bg-hover">Open<ExternalLink className="size-3.5" /><span className="sr-only">{label} in a new tab</span></a></Setting>
  return <Panel title="Branding and content" body="These are edited in the content admin, which uses the account you are signed in with."><div className="divide-y divide-line">{L({ to: '/admin/globals/branding', label: 'Branding', hint: 'Name, logo and the sign-in page' })}{L({ to: '/admin/collections/articles', label: 'Help articles', hint: 'Your own guides, shown under Help' })}{L({ to: '/admin/collections/announcements', label: 'Announcements', hint: 'A message on everyone’s home page' })}{L({ to: '/admin/collections/template-gallery', label: 'Template gallery', hint: 'How templates are described when people pick one' })}{L({ to: '/admin/collections/media', label: 'Media', hint: 'Images used in the above' })}</div></Panel>
}
