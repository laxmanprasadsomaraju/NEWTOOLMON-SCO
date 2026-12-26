'use client'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { useState, type ComponentProps } from 'react'
import { WIDGETS, type Widget } from '@/lib/widgets'
import { cn } from '@/lib/format'
import type { PageLook } from '@/lib/look'
import { Page } from '@/components/charts'
import { WidgetBody } from './body'
import { Grid } from './grid'
type Shared = { dashboard: { name: string; description?: string | null; currency?: string; look?: PageLook | null; [k: string]: unknown }; widgets: (Widget & { data: unknown; note?: string; before?: unknown; slots?: unknown[] | null; trend?: ComponentProps<typeof WidgetBody>['trend'] })[]; org?: { name?: string; base_currency?: string } }
/** A dashboard for someone without an account: figures arrive with the link and nothing links back into the product. */
export function SharedDashboard({ content }: { content: Shared; token?: string }) {
  // Its own cache, seeded so that formatting never asks the server who is looking.
  const [client] = useState(() => { const c = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } }); c.setQueryData(['me'], { user: { id: '', settings: {} }, org: { base_currency: content.org?.base_currency ?? content.dashboard.currency ?? 'USD' }, modules: [], orgs: [], grants: [] }); c.setQueryData(['members'], []); c.setQueryData(['schema'], { resources: [] }); return c })
  const by = new Map(content.widgets.map((w) => [w.id, w]))
  return <QueryClientProvider client={client}><Page.Provider value={content.dashboard.look ?? {}}><div className="print-root mx-auto w-full max-w-7xl px-4 py-6 sm:px-6"><h1 className="text-2xl">{content.dashboard.name}</h1>{content.dashboard.description && <p className="mt-1 max-w-2xl text-ink-2">{content.dashboard.description}</p>}<div className="mt-5">{!content.widgets.length ? <p className="text-ink-2">This dashboard is empty.</p> : <Grid boxes={content.widgets.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }))} editable={false} onLayout={() => {}} titleOf={(id) => by.get(id)?.title ?? ''}>{(id) => { const w = by.get(id)!, title = w.title || WIDGETS[w.type]?.label || ''; return <section aria-label={title} className={cn('flex size-full flex-col overflow-hidden', w.type === 'text' && !w.title && w.h < 2 ? 'px-1' : cn('px-3 pb-3', content.dashboard.look?.frames === 'none' ? 'rounded-lg' : 'card', content.dashboard.look?.frames === 'shadow' && 'border-transparent shadow-1'))}><h2 className="flex h-9 shrink-0 items-center truncate text-sm" style={content.dashboard.look?.titles === 'center' ? { justifyContent: 'center' } : undefined}>{w.type === 'text' && !w.title ? '' : title}</h2><div className="min-h-0 flex-1">{w.note ? <p className="text-sm text-ink-3">{w.note}</p> : (w.data === null || w.data === undefined) && !['text', 'embed', 'countdown', 'image'].includes(w.type) ? <p className="text-sm text-ink-3">Not available on shared pages.</p> : <WidgetBody widget={{ ...w, title }} data={w.data} prev={w.before ?? undefined} trend={w.trend ?? undefined} slots={w.slots ?? undefined} links={false} />}</div></section> }}</Grid>}</div></div></Page.Provider></QueryClientProvider>
}
