'use client'
/** Schema-driven list and form for any registry resource. Bespoke screens reuse the parts they need. */
import { CustomInputs, takesFields, useCustomFields } from '@/components/custom-fields'
import { AddColumn, FieldCell, OwnCell, OwnHead, useHidden } from './own-fields'
import { Similar, useSimilar } from '@/components/duplicates/similar'
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react'
import { useDeferredValue, useEffect, useState, type ReactNode } from 'react'
import { ApiError, qs, api, type Filter, type Page, type Row } from '@/lib/api'
import { useCan, useList, useMe, useMembers, useRemove, useResource, useSave, type Field } from '@/lib/data'
import { useQuery } from '@tanstack/react-query'
import { cn, date, human, money, num, pct, STATUS } from '@/lib/format'
import { Avatar, Button, Checkbox, Confirm, Dialog, Empty, ErrorState, FormField, Input, Pill, SearchInput, Select, Skeleton, StatusPill, Textarea, UserAvatar } from '@/components/ui'

/** Read-only rendering of one field value. */
export function Value({ field, row }: { field: Field; row: Row }) {
  const v = row[field.name]; const { data: me } = useMe()
  if (v === null || v === undefined || v === '') return null
  switch (field.type) {
    case 'money': return <>{money(v, row.currency ?? me?.org.base_currency)}</>
    case 'pct': return <>{pct(v)}</>
    case 'num': case 'int': return <>{num(v)}</>
    case 'date': return <>{date(v)}</>
    case 'datetime': return <>{date(v, 'd MMM yyyy HH:mm')}</>
    case 'bool': return <>{v ? 'Yes' : 'No'}</>
    case 'enum': return STATUS[v] ? <StatusPill status={v} /> : <>{human(v)}</>
    case 'tags': case 'refs': return <span className="flex gap-1 overflow-hidden">{(v as string[]).map((t) => <Pill key={t}>{t}</Pill>)}</span>
    case 'ref': return field.of === 'users' ? <UserAvatar id={v} size={20} withName /> : <>{row._labels?.[field.name] ?? ''}</>
    case 'json': return null
    default: return <>{String(v)}</>
  }
}
/** Async picker for a referenced record. Searches server-side; keeps showing the current label while loading. */
export function RefPicker({ resource, value, label, onChange, filter, create, ...a }: { resource: string; value?: string | null; label?: string; onChange: (id: string | null, row?: Row) => void; filter?: Filter; create?: (name: string) => void; id?: string; disabled?: boolean; className?: string; placeholder?: string; 'aria-label'?: string; 'aria-invalid'?: boolean; 'aria-describedby'?: string }) {
  const [q, setQ] = useState(''); const dq = useDeferredValue(q); const members = useMembers(); const users = resource === 'users'; const special = resource === 'boards' || resource === 'items'; const res = useResource(resource)
  const list = useQuery({ queryKey: [resource, 'pick', dq, filter], enabled: !users, queryFn: async () => special ? { data: (await api.get<{ results: { id: string; title: string }[] }>(`/search${qs({ q: dq || ' ', types: resource === 'boards' ? 'board' : 'item' })}`)).results.map((r) => ({ id: r.id, name: r.title }) as Row), total: 0 } : api.get<Page>(`/r/${resource}${qs({ q: dq, limit: 50, filter })}`) })
  const title = res?.title ?? 'name'; const rows = list.data?.data ?? []
  const options = users ? (members.data ?? []).filter((m) => m.active).map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> })) : rows.map((r) => ({ value: r.id, label: String(r[title] ?? 'Untitled') }))
  if (value && label && !options.some((o) => o.value === value)) options.unshift({ value, label } as never)
  return <Select data-action="records.value" {...a} value={value} options={options} clearable onSearch={users ? undefined : setQ} onCreate={create} onChange={(v) => onChange(v, rows.find((r) => r.id === v))} />
}
const CURRENCIES = Intl.supportedValuesOf('currency').map((c) => ({ value: c, label: c, hint: new Intl.DisplayNames(undefined, { type: 'currency' }).of(c) }))
export function FieldInput({ field, value, label, onChange, ...a }: { field: Field; value: unknown; label?: string; onChange: (v: unknown) => void; id?: string; 'aria-invalid'?: boolean; 'aria-describedby'?: string }) {
  const s = value === null || value === undefined ? '' : String(value)
  if (field.name === 'currency') return <Select data-action="records.field-input.value" {...a} value={s || null} clearable options={CURRENCIES} onChange={onChange} />
  switch (field.type) {
    case 'long': return <Textarea data-action="records.field-input.value-2" {...a} value={s} onChange={(e) => onChange(e.target.value)} />
    case 'int': case 'num': case 'money': case 'pct': return <Input data-action="records.field-input.value-3" {...a} type="number" step={field.type === 'int' ? 1 : 'any'} inputMode="decimal" value={s} onChange={(e) => onChange(e.target.value === '' ? null : Number(e.target.value))} />
    case 'date': return <Input data-action="records.field-input.value-4" {...a} type="date" value={s} onChange={(e) => onChange(e.target.value || null)} />
    case 'datetime': { const d = s ? new Date(s) : null; const local = d ? new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16) : ''; return <Input data-action="records.field-input.value-5" {...a} type="datetime-local" value={local} onChange={(e) => onChange(e.target.value ? new Date(e.target.value).toISOString() : null)} /> }
    case 'bool': return <div className="flex h-8.5 items-center"><Checkbox data-action="records.on" checked={!!value} onChange={onChange} label={human(field.name)} /></div>
    case 'enum': return <Select data-action="records.field-input.value-6" {...a} value={s || null} options={(field.of as string[]).map((v) => ({ value: v, label: human(v), color: STATUS[v] }))} onChange={onChange} />
    case 'ref': return <RefPicker data-action="records.field-input.value-7" {...a} resource={field.of as string} value={s || null} label={label} onChange={(v) => onChange(v)} />
    case 'tags': case 'refs': return <TagInput {...a} value={(value as string[]) ?? []} onChange={onChange} />
    default: return <Input data-action="records.field-input.value-8" {...a} value={s} onChange={(e) => onChange(e.target.value)} />
  }
}
export function TagInput({ value, onChange, ...a }: { value: string[]; onChange: (v: string[]) => void; id?: string }) {
  const [t, setT] = useState(''); const add = () => { const x = t.trim(); if (x && !value.includes(x)) onChange([...value, x]); setT('') }
  return <div className="field flex h-auto min-h-8.5 flex-wrap items-center gap-1 py-1">{value.map((v) => <button data-action="records.remove" type="button" key={v} data-item={v} onClick={() => onChange(value.filter((x) => x !== v))} className="pill hover:line-through" aria-label={`Remove ${v}`}>{v}</button>)}<input data-action="records.type-and-press-enter" {...a} value={t} onChange={(e) => setT(e.target.value)} onBlur={add} onKeyDown={(e) => { if ((e.key === 'Enter' || e.key === ',') && t.trim()) { e.preventDefault(); add() } else if (e.key === 'Backspace' && !t && value.length) onChange(value.slice(0, -1)) }} placeholder={value.length ? '' : 'Type and press Enter'} className="min-w-24 flex-1 bg-transparent outline-none placeholder:text-ink-3" /></div>
}
/** Create/edit dialog. Server field errors land beside their field. `fields` limits and orders what is shown. */
export function RecordDialog({ resource, open, onOpenChange, row, defaults, fields, onSaved, title, names, below }: { resource: string; open: boolean; onOpenChange: (v: boolean) => void; row?: Row | null; defaults?: Record<string, unknown>; fields?: string[]; onSaved?: (r: Row) => void; title?: string; /** Other words for some fields. */ names?: Record<string, string>; /** Shown under the fields, from what is typed so far. */ below?: (v: Record<string, unknown>) => ReactNode }) {
  const res = useResource(resource); const save = useSave(resource, true); const [v, setV] = useState<Record<string, unknown>>({})
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { if (open) { setV(row ? { ...row } : { ...defaults }); save.reset() } }, [open, row?.id])
  const found = useSimilar(resource, v, open && !row), near = !row && !!found?.matches.some((m) => m.level !== 'possible')
  if (!res) return null
  const shown = (fields ? fields.map((n) => res.fields.find((f) => f.name === n)).filter((f): f is Field => !!f) : res.fields.filter((f) => f.type !== 'json' && f.type !== 'uuid' && f.name !== 'position' || (f.name === 'position' && f.type === 'text'))).filter((f) => !f.readonly)
  const err = save.error instanceof ApiError ? save.error : null; const inline = err?.field && (err.field.startsWith('custom.') || shown.some((f) => f.name === err.field))
  const submit = () => { const body: Record<string, unknown> = {}; for (const [k, x] of Object.entries(v)) if (!row || x !== row[k]) body[k] = x === '' ? null : x; save.mutate(row ? { id: row.id, ...body } : body, { onSuccess: (r) => { onOpenChange(false); onSaved?.(r) } }) }
  return <Dialog data-action="records.open-name" open={open} onOpenChange={onOpenChange} title={title ?? `${row ? 'Edit' : 'New'} ${human(res.singular).toLowerCase()}`} footer={<><Button data-action="records.cancel" onClick={() => onOpenChange(false)}>Cancel</Button><Button data-action="records.save-changes" variant="primary" loading={save.isPending} onClick={submit}>{row ? 'Save changes' : near && !found!.blocked ? 'Create anyway' : `Create ${human(res.singular).toLowerCase()}`}</Button></>}>
    <form onSubmit={(e) => { e.preventDefault(); submit() }} className="grid gap-3 sm:grid-cols-2">{save.error && !inline && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger sm:col-span-2">{save.error.message}</p>}
      {shown.map((f, i) => <FormField key={f.name} label={names?.[f.name] ?? human(f.name)} required={f.required} error={err?.field === f.name ? err.message : undefined} className={f.type === 'long' || f.type === 'tags' || (i === 0 && f.type === 'text') ? 'sm:col-span-2' : ''}>{(p) => <FieldInput {...p} field={f} value={v[f.name]} label={v[f.name] === row?.[f.name] ? row?._labels?.[f.name] : undefined} onChange={(x) => setV((s) => ({ ...s, [f.name]: x }))} />}</FormField>)}<CustomInputs resource={resource} value={v.custom as Record<string, unknown> | undefined} onChange={(custom) => setV((s) => ({ ...s, custom }))} error={err} />{below && <div className="empty:hidden sm:col-span-2">{below(v)}</div>}{near && <Similar found={found} noun={human(res.singular).toLowerCase()} onLeave={() => onOpenChange(false)} />}<button data-action="records.submit" type="submit" className="hidden" /></form>
  </Dialog>
}
export type Col = { key: string; label?: string; align?: 'right'; render?: (r: Row) => ReactNode; width?: number; sortable?: boolean; /** Edited in its cell: choices, dates and people. */ edit?: boolean }
const right = new Set(['money', 'num', 'int', 'pct'])
/** Sortable, searchable, paged table over a resource. `onOpen` handles row clicks; otherwise it opens the edit dialog. */
const plural = (s: string) => (/[^aeiou]y$/.test(s) ? `${s.slice(0, -1)}ies` : `${s}s`)
export function RecordTable({ resource, columns, filter, defaults, formFields, onOpen, toolbar, empty, sort: sort0, canCreate = true, footer, pageSize = 50, onCreate, noun: ownNoun, chosen }: { /** Buttons for the rows somebody ticked. */ chosen?: (ids: string[], clear: () => void) => ReactNode; resource: string; columns: (string | Col)[]; filter?: Filter; defaults?: Record<string, unknown>; formFields?: string[]; onOpen?: (r: Row) => void; toolbar?: ReactNode; empty?: { title: string; body?: string }; sort?: string; canCreate?: boolean; footer?: (rows: Row[]) => ReactNode; pageSize?: number; onCreate?: () => void; noun?: string }) {
  const res = useResource(resource), may = useCan(); const [q, setQ] = useState(''); const dq = useDeferredValue(q); const [sort, setSort] = useState(sort0); const [page, setPage] = useState(0); const [edit, setEdit] = useState<Row | 'new' | null>(null); const [sel, setSel] = useState<Set<string>>(new Set()); const [ask, setAsk] = useState(false); const del = useRemove(resource)
  const defs = useCustomFields(res && takesFields(res) ? resource : undefined), [hidden, setHidden] = useHidden(resource), own = defs.filter((d) => !hidden.includes(d.key))
  const list = useList(resource, { q: dq, sort, filter, limit: pageSize, offset: page * pageSize }); const rows = list.data?.data ?? []
  useEffect(() => { setPage(0); setSel(new Set()) }, [dq, JSON.stringify(filter)]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!res) return <Skeleton className="h-64" />
  const cols: (Col & { f?: Field })[] = columns.map((c) => { const o = typeof c === 'string' ? { key: c } : c; const f = res.fields.find((x) => x.name === o.key); return { ...o, f, align: o.align ?? (f && right.has(f.type) ? 'right' : undefined) } })
  const noun = ownNoun ?? human(res.singular).toLowerCase(); const openNew = onCreate ?? (() => setEdit('new')); const create = canCreate && res.can_write, remove = res.can_write && may(res.module, 'delete')
  return <div><div className="mb-3 flex flex-wrap items-center gap-2"><SearchInput data-action="records.search" value={q} onChange={setQ} placeholder={`Search ${ownNoun ? plural(ownNoun) : res.label.toLowerCase()}`} />{toolbar}<div className="ml-auto flex gap-2">{sel.size > 0 && chosen?.([...sel], () => setSel(new Set()))}{sel.size > 0 && remove && <Button data-action="records.delete" icon={Trash2} onClick={() => setAsk(true)}>Delete {sel.size}</Button>}{create && <Button data-action="records.new" variant="primary" icon={Plus} onClick={openNew}>New {noun}</Button>}</div></div>
    {list.error ? <ErrorState error={list.error} retry={() => list.refetch()} /> : list.isPending ? <div className="grid gap-1.5">{Array.from({ length: 8 }, (_, i) => <Skeleton key={i} className="h-9" />)}</div> : !rows.length ? <Empty title={dq ? `Nothing matches “${dq}”` : empty?.title ?? `No ${res.label.toLowerCase()} yet`} body={dq ? 'Try a different search.' : empty?.body} action={create && !dq && <Button data-action="records.record-table.new" variant="primary" icon={Plus} onClick={openNew}>New {noun}</Button>} /> :
      <div className="card overflow-x-auto"><table className="w-full text-sm"><thead><tr className="border-b border-line text-left text-xs text-ink-3">{res.can_write && <th className="w-9 pl-3"><Checkbox data-action="records.select-all" label="Select all" checked={sel.size === rows.length ? true : sel.size ? 'indeterminate' : false} onChange={(v) => setSel(new Set(v ? rows.map((r) => r.id) : []))} /></th>}{cols.map((c) => <th key={c.key} data-item={c.key} style={{ width: c.width }} aria-sort={sort?.replace('-', '') === c.key ? sort.startsWith('-') ? 'descending' : 'ascending' : undefined} className={cn('h-9 px-3 font-medium whitespace-nowrap', c.align === 'right' && 'text-right')}>{c.f && c.f.type !== 'json' && c.sortable !== false && c.label !== '' ? <button data-action="records.open-label" className="inline-flex items-center gap-1 hover:text-ink" onClick={() => setSort(sort === c.key ? `-${c.key}` : c.key)}>{c.label ?? human(c.key)}{sort === c.key ? <ArrowUp className="size-3" /> : sort === `-${c.key}` && <ArrowDown className="size-3" />}</button> : c.label ?? human(c.key)}</th>)}{own.map((d) => <th key={d.key} data-item={d.key} className="h-9 px-3 font-medium whitespace-nowrap"><OwnHead def={d} defs={defs} onHide={() => setHidden([...hidden, d.key])} /></th>)}{takesFields(res) && <th className="w-10 px-1 text-right"><AddColumn resource={resource} defs={defs} hidden={defs.filter((d) => hidden.includes(d.key))} onShow={(k) => setHidden(hidden.filter((x) => x !== k))} /></th>}</tr></thead>
        <tbody>{rows.map((r) => <tr data-action="records.open-key" key={r.id} data-item={r.id} onClick={() => (onOpen ? onOpen(r) : setEdit(r))} className={cn('group h-10 cursor-pointer border-b border-line last:border-0 hover:bg-hover', sel.has(r.id) && 'bg-accent-soft')}>{res.can_write && <td className="pl-3" onClick={(e) => e.stopPropagation()}><Checkbox data-action="records.select-row" label="Select row" checked={sel.has(r.id)} onChange={(v) => setSel((s) => { const n = new Set(s); if (v) n.add(r.id); else n.delete(r.id); return n })} /></td>}{cols.map((c, i) => <td key={c.key} data-item={c.key} className={cn('max-w-80 truncate px-3', c.align === 'right' && 'text-right', i === 0 ? 'font-medium' : 'text-ink-2')}>{i === 0 ? <button data-action="records.edit" className="max-w-full truncate text-left hover:underline" onClick={(e) => { e.stopPropagation(); if (onOpen) onOpen(r); else setEdit(r) }}>{c.render ? c.render(r) : c.f ? <Value field={c.f} row={r} /> : null}</button> : c.edit && c.f ? <FieldCell resource={resource} field={c.f} row={r} label={c.label ?? human(c.key)}>{c.render ? c.render(r) : r[c.key] ? <Value field={c.f} row={r} /> : null}</FieldCell> : c.render ? c.render(r) : c.f && <Value field={c.f} row={r} />}</td>)}{own.map((d) => <td key={d.key} data-item={d.key} className="max-w-80 px-3 text-ink-2"><OwnCell resource={resource} def={d} row={r} /></td>)}{takesFields(res) && <td />}</tr>)}</tbody>{footer && <tfoot>{footer(rows)}</tfoot>}</table></div>}
    {(list.data?.total ?? 0) > pageSize && <div className="mt-3 flex items-center justify-end gap-2 text-sm text-ink-2">{page * pageSize + 1}–{page * pageSize + rows.length} of {list.data!.total}<Button data-action="records.previous" disabled={!page} onClick={() => setPage(page - 1)}>Previous</Button><Button data-action="records.next" disabled={(page + 1) * pageSize >= list.data!.total} onClick={() => setPage(page + 1)}>Next</Button></div>}
    <RecordDialog resource={resource} open={!!edit} onOpenChange={(v) => !v && setEdit(null)} row={edit === 'new' ? null : edit} defaults={defaults} fields={formFields} />
    <Confirm data-action="records.record-table.delete" open={ask} onOpenChange={setAsk} title={`Delete ${sel.size} ${sel.size === 1 ? noun : ownNoun ? plural(ownNoun) : res.label.toLowerCase()}?`} body="They move to the trash and can be restored." action="Delete" loading={del.isPending} onConfirm={async () => { for (const id of sel) await del.mutateAsync(id).catch(() => {}); setSel(new Set()); setAsk(false) }} /></div>
}
