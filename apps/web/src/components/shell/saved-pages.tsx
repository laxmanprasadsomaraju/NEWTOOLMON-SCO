'use client'
import { Bookmark, X } from 'lucide-react'
import Link from 'next/link'
import { usePathname, useSearchParams } from 'next/navigation'
import { useState } from 'react'
import { cn } from '@/lib/format'
import { uuid } from '@/lib/uuid'
import { useUserSetting, type SavedPage } from '@/lib/user-settings'
import { Button, Dialog, FormField, Input, Tip } from '@/components/ui'

/** Keeps the page as it is now, filters and tab included, under a name in the sidebar. */
export function SavePage() {
  const [{ pages = [] }, save] = useUserSetting<{ pages?: SavedPage[] }>('saved'), [name, setName] = useState<string | null>(null)
  const go = () => { if (!name?.trim()) return; save({ pages: [...pages, { id: uuid(), name: name.trim(), href: location.pathname + location.search }].slice(-50) }); setName(null) }
  return <><Tip label="Save this page as it is now"><Button data-action="shell.save-page" variant="ghost" size="icon" aria-label="Save this page as it is now" onClick={() => setName(document.title.replace(/ · Keystead$/, '').replace(/^Keystead$/, ''))}><Bookmark /></Button></Tip>
    <Dialog data-action="shell.save-page-dialog" open={name !== null} onOpenChange={(v) => !v && setName(null)} title="Save this page" description="It goes into your sidebar with the filters and tab you have open now." footer={<><Button data-action="shell.save-page-cancel" onClick={() => setName(null)}>Cancel</Button><Button data-action="shell.save-page-confirm" variant="primary" disabled={!name?.trim()} onClick={go}>Save</Button></>}><form onSubmit={(e) => { e.preventDefault(); go() }}><FormField label="Name">{(p) => <Input data-action="shell.save-page-name" {...p} autoFocus maxLength={60} value={name ?? ''} placeholder="My projects at risk" onChange={(e) => setName(e.target.value)} />}</FormField></form></Dialog></>
}
export function SavedPages({ linkCls }: { linkCls: (on: boolean) => string }) {
  const [{ pages = [] }, save] = useUserSetting<{ pages?: SavedPage[] }>('saved'), path = usePathname(), sp = useSearchParams(), here = `${path}${sp.size ? `?${sp}` : ''}`
  return <>{pages.map((p) => <div key={p.id} data-item={p.id} className="group relative"><Link data-action="nav.saved-page" href={p.href} aria-current={here === p.href ? 'page' : undefined} className={cn(linkCls(here === p.href), 'pr-7')}><Bookmark /><span className="truncate">{p.name}</span></Link><button data-action="nav.remove-saved-page" aria-label={`Remove ${p.name}`} onClick={() => save({ pages: pages.filter((x) => x.id !== p.id) })} className="absolute top-1.5 right-1 grid size-5 place-items-center rounded text-rail-ink-2 opacity-0 group-hover:opacity-100 hover:bg-rail-hover focus-visible:opacity-100"><X className="size-3.5" /></button></div>)}</>
}
export const useSavedCount = () => (useUserSetting<{ pages?: SavedPage[] }>('saved')[0].pages ?? []).length
