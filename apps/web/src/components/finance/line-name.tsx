'use client'
import { Package, UserRound } from 'lucide-react'
import { Popover as RPopover } from 'radix-ui'
import { useId, useMemo, useState } from 'react'
import type { Row } from '@/lib/api'
import type { Line } from '@/lib/billing'
import { cn, money } from '@/lib/format'

export type Catalog = { products: Row[]; roles: Row[]; price: (r: Row, role: boolean) => number }
export type Pick = { product: Row } | { role: Row }
/** Line name with catalogue suggestions. Free text always wins: Enter only picks a suggestion you moved to. */
export function LineName({ line, onChange, onPick, catalog, currency, invalid, cell }: { line: Line; onChange: (name: string) => void; onPick: (p: Pick) => void; catalog: Catalog; currency: string; invalid: boolean; cell: Record<string, unknown> }) {
  const [open, setOpen] = useState(false); const [at, setAt] = useState(-1); const id = useId(); const q = line.name.trim().toLowerCase()
  const hits = useMemo(() => { if (!open) return []; const match = (r: Row) => !q || `${r.name} ${r.code ?? ''} ${r.category ?? ''}`.toLowerCase().includes(q); return [...catalog.products.filter(match).slice(0, 8).map((product) => ({ product })), ...catalog.roles.filter(match).slice(0, q ? 5 : 4).map((role) => ({ role }))] as Pick[] }, [open, q, catalog])
  const shown = open && hits.length > 0; const pick = (p: Pick) => { setOpen(false); setAt(-1); onPick(p) }
  return <RPopover.Root open={shown} onOpenChange={setOpen}><RPopover.Anchor asChild><input data-action="finance.line-name.item" {...cell} role="combobox" aria-label="Item" aria-expanded={shown} aria-controls={id} aria-autocomplete="list" aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined} aria-invalid={invalid || undefined} value={line.name} placeholder="Product, role or description" autoComplete="off" className="cell font-medium"
    onChange={(e) => { onChange(e.target.value); setOpen(true); setAt(-1) }} onFocus={() => { if (!line.name) setOpen(true) }} onBlur={() => setOpen(false)}
    onKeyDown={(e) => { if (!shown || e.altKey || e.metaKey || e.ctrlKey) return; if (e.key === 'ArrowDown') { e.preventDefault(); e.stopPropagation(); setAt((a) => Math.min(a + 1, hits.length - 1)) } else if (e.key === 'ArrowUp' && at >= 0) { e.preventDefault(); e.stopPropagation(); setAt((a) => a - 1) } else if (e.key === 'Enter' && at >= 0) { e.preventDefault(); e.stopPropagation(); pick(hits[at]!) } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setOpen(false) } else if (e.key === 'Enter') setOpen(false) }} /></RPopover.Anchor>
    <RPopover.Portal><RPopover.Content align="start" sideOffset={4} collisionPadding={8} onOpenAutoFocus={(e) => e.preventDefault()} onCloseAutoFocus={(e) => e.preventDefault()} className="z-[60] max-h-72 w-[min(420px,calc(100vw-24px))] overflow-y-auto rounded-lg border border-line bg-raised p-1 shadow-2 animate-in"><div id={id} role="listbox" aria-label="Products and roles">{hits.map((h, i) => { const role = 'role' in h, r = role ? h.role : h.product, bundle = !role && Array.isArray(r.components) && r.components.length > 0; return <button data-action="finance.line-name.bundle-of-h" type="button" tabIndex={-1} key={r.id} data-item={r.id} id={`${id}-${i}`} role="option" aria-selected={i === at} onMouseDown={(e) => e.preventDefault()} onClick={() => pick(h)} onMouseMove={() => setAt(i)} className={cn('flex min-h-8 w-full items-center gap-2 rounded-md px-2 text-left text-sm', i === at && 'bg-hover')}>{role ? <UserRound className="size-4 shrink-0 text-ink-3" /> : <Package className="size-4 shrink-0 text-ink-3" />}<span className="min-w-0 flex-1 truncate">{r.name}{bundle && <span className="text-ink-3"> · bundle of {r.components.length}</span>}</span><span className="shrink-0 text-xs text-ink-3">{money(catalog.price(r, role), currency)}{role ? ' / h' : r.unit ? ` / ${r.unit}` : ''}</span></button> })}</div></RPopover.Content></RPopover.Portal></RPopover.Root>
}
