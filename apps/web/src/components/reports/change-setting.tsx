'use client'
/** What the maker of a report lets people change in it: nobody, those who may edit it, or everyone who sees it, in all fields or some. */
import { useQueries } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/lib/api'
import type { Changeable, Rule, Said } from '@/lib/change'
import type { FieldDef } from '@/lib/fields'
import { Checkbox, SearchInput, Select } from '@/components/ui'

const WHO = [{ value: 'editors', label: 'People who can edit it' }, { value: 'all', label: 'Everyone who sees it' }, { value: 'nobody', label: 'Nobody' }]
export function ChangeSetting({ source, fields, shown = [], value, onChange }: { source: string; fields: FieldDef[]; /** Fields it shows now, which come first. */ shown?: string[]; value?: Rule; onChange: (r: Rule | undefined) => void }) {
  const [q, setQ] = useState(''), who = !value ? 'editors' : value.on ? 'all' : 'nobody', some = !!value?.fields?.length, first = new Set(shown), names = new Map(fields.map((f) => [f.key, f.label])), keys = [...new Set([...shown, ...fields.map((f) => f.key)])], parts = Array.from({ length: Math.ceil(keys.length / 60) }, (_, i) => keys.slice(i * 60, i * 60 + 60))
  const asked = useQueries({ queries: parts.map((p) => ({ queryKey: ['changeable', 'fields', 'setting', source, p], enabled: who === 'all', staleTime: 60_000, queryFn: () => api.post<Changeable>('/query/changeable', { source, fields: p }) })) }), said: Record<string, Said> = Object.assign({}, ...asked.map((a) => a.data?.fields ?? {}))
  const able = keys.filter((k) => said[k]?.can), flip = (k: string, on: boolean) => { const now = some ? value!.fields! : able, next = on ? [...now, k] : now.filter((x) => x !== k); onChange(next.length ? { on: true, fields: next } : { on: false }) }, list = keys.filter((k) => (names.get(k) ?? k).toLowerCase().includes(q.trim().toLowerCase())).sort((a, b) => Number(first.has(b)) - Number(first.has(a)))
  return <section data-region="reports.change-setting" className="grid gap-2"><p className="text-sm font-medium text-ink-2">Who can change values here</p><Select data-action="reports.change-setting.who" aria-label="Who can change values here" value={who} options={WHO} onChange={(v) => onChange(v === 'all' ? { on: true, fields: value?.fields } : v === 'nobody' ? { on: false } : undefined)} />
    <p className="text-xs text-ink-2">{who === 'nobody' ? 'Its lines can only be read.' : 'In its lines and in the records behind a figure. Everybody still needs the right to change the record itself, and links for people outside never allow it.'}</p>
    {who === 'all' && <><label className="flex items-center gap-2 text-sm"><Checkbox data-action="reports.change-setting.every-field" label="Every field that can be changed" checked={!some} onChange={(v) => onChange(v ? { on: true } : { on: true, fields: able })} />Every field that can be changed</label>
      {some && <div className="rounded-lg border border-line p-2">{keys.length > 10 && <SearchInput data-action="reports.change-setting.find" value={q} onChange={setQ} placeholder="Find a field" className="mb-1.5 w-full" />}<ul className="max-h-64 overflow-y-auto">{list.map((k) => { const can = !!said[k]?.can, name = names.get(k) ?? k; return <li key={k} data-item={k}><label className="flex min-h-8 items-center gap-2 rounded px-1 text-sm hover:bg-hover"><Checkbox data-action="reports.change-setting.field" data-item={k} label={name} disabled={!can} checked={can && value!.fields!.includes(k)} onChange={(v) => flip(k, v)} /><span className={can ? '' : 'text-ink-3'}>{name}</span>{!can && said[k]?.why && <span className="ml-auto pl-2 text-right text-xs text-ink-3">{said[k]!.why}</span>}</label></li> })}</ul></div>}</>}</section>
}
