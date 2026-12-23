'use client'
import { useMemo } from 'react'
import type { Row } from '@/lib/api'
import { blankLine, edit, roleRate, toCurrency, type Line } from '@/lib/billing'
import { useList } from '@/lib/data'
import type { Catalog, Pick } from './line-name'

const ALL = { limit: 1000 }
/** Products, roles and prices in the document's currency. Catalogue prices are kept in the base currency. */
export function useCatalog({ company, currency, base, fx, purchase, enabled }: { company: string | null; currency: string; base: string; fx: number; purchase: boolean; enabled: boolean }) {
  const products = useList('products', { ...ALL, filter: { field: 'active', op: 'eq', value: true }, sort: 'name' }, enabled).data?.data, roles = useList('job_roles', ALL, enabled).data?.data, taxes = useList('taxes', ALL, enabled).data?.data, cards = useList('rate_cards', ALL, enabled && !purchase).data?.data, rates = useList('rates', ALL, enabled && !purchase).data?.data
  return useMemo(() => {
    const conv = (v: unknown) => toCurrency(Number(v ?? 0), currency, base, fx); const list = products ?? [], byId = new Map(list.map((p) => [p.id, p])), tax = taxes ?? [], std = Number(tax.find((t) => t.is_default)?.rate ?? 0)
    const price = (r: Row, role: boolean) => (purchase ? conv(role ? r.cost_rate : r.cost) : role ? roleRate(r as never, (cards ?? []) as never, (rates ?? []) as never, company, currency, base, fx) : conv(r.price))
    const catalog: Catalog = { products: list, roles: roles ?? [], price }
    const fill = (l: Line, p: Row): Line => { const t = tax.find((x) => x.id === p.tax_id); return edit(l, { product_id: p.id, name: p.name, description: p.description ?? null, unit: p.unit || 'pc', unit_price: price(p, false), unit_cost: conv(p.cost), tax_rate: t ? Number(t.rate) : std, job_role_id: p.job_role_id ?? null, ledger_account_id: p.ledger_account_id ?? null, _labels: { ...(p._labels?.job_role_id && { job_role_id: p._labels.job_role_id }), ...(p._labels?.ledger_account_id && { ledger_account_id: p._labels.ledger_account_id }) } }) }
    const pick = (l: Line, p: Pick): Line[] => {
      if ('role' in p) return [edit(l, { job_role_id: p.role.id, product_id: null, name: p.role.name, unit: 'h', unit_price: price(p.role, true), unit_cost: conv(p.role.cost_rate), _labels: { job_role_id: p.role.name } })]
      const parts = (Array.isArray(p.product.components) ? p.product.components : []) as { product_id: string; quantity: number }[]
      // A bundle with its own price is one line. Without one, it is shorthand for its parts.
      if (!parts.length || Number(p.product.price) > 0) return [fill(l, p.product)]
      const made = parts.flatMap((c) => { const x = byId.get(c.product_id); return x ? [fill(blankLine({ section: p.product.name, quantity: Number(c.quantity) * (l.quantity || 1) }), x)] : [] })
      return made.length ? made : [fill(l, p.product)]
    }
    return { catalog, pick, taxes: tax, std }
  }, [products, roles, taxes, cards, rates, company, currency, base, fx, purchase])
}
