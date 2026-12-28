'use client'
/** Fields people add themselves, used where the records are: a column added, filled in, recoloured or hidden in the list itself. */
import { useQueryClient } from '@tanstack/react-query'
import { EyeOff, Pencil, Plus, Trash2 } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useCan, useMembers, useRemove, useResource, useSave, type Field } from '@/lib/data'
import { newOptionId } from '@/lib/boards/cells'
import type { Option } from '@/lib/boards/types'
import { HUES, human, STATUS } from '@/lib/format'
import { fieldsAt, useOntology, waysFrom, type Look } from '@/lib/model'
import { slugOf } from '@/lib/ontology'
import { CustomValue, FIELD_TYPES, optionsOf, type CustomDef } from '@/components/custom-fields'
import { LookupFields } from '@/components/ontology/lookup-fields'
import { OptionsForm } from '@/components/options-form'
import { Avatar, Button, Checkbox, Confirm, Dialog, FormField, Input, Menu, OptionList, Popover, Select } from '@/components/ui'

export const coloured = (d: Pick<CustomDef, 'settings'>): Option[] => optionsOf(d).map((o, i) => ({ id: o.value, label: o.label, color: o.color ?? HUES[i % HUES.length]! }))
/** New options get a readable id made from their name; existing ones keep theirs, so records that use them follow a rename. */
export function storedOptions(list: Option[], known: Set<string>) {
  const used = new Set(list.map((o) => o.id).filter((id) => known.has(id)))
  return list.filter((o) => o.label.trim()).map((o) => { let id = o.id; if (!known.has(id)) { const base = slugOf(o.label) || 'option'; id = base; for (let i = 2; used.has(id); i++) id = `${base}_${i}`; used.add(id) } return { id, label: o.label.trim(), color: o.color } })
}
export function FieldDialog({ resource, def, at, taken, onClose }: { resource: string; def: CustomDef | null; at: number; taken: string[]; onClose: () => void }) {
  const [name, setName] = useState(def?.name ?? ''), [type, setType] = useState(def?.type ?? 'text'), [required, setReq] = useState(!!def?.required), [opts, setOpts] = useState<Option[]>(() => def ? coloured(def) : []), save = useSave('custom_fields', true), qc = useQueryClient(), [look, setLook] = useState<Look>({ through: def?.settings.through, field: def?.settings.field, agg: def?.settings.agg, filter: def?.settings.filter }), all = useOntology().data, home = all?.objects.find((o) => o.source === resource)?.key, ways = all && home ? waysFrom(all, home) : [], way = ways.find((w) => w.value === look.through), choice = type === 'select' || type === 'multi_select', base = slugOf(name).slice(0, 56), err = save.error instanceof ApiError ? save.error : null
  let key = def?.key ?? base; for (let i = 2; !def && taken.includes(key); i++) key = `${base}_${i}`
  const options = storedOptions(opts, new Set(def ? optionsOf(def).map((o) => o.value) : []))
  return <Dialog data-action="settings.custom-fields.field-dialog.edit" open onOpenChange={onClose} title={def ? `Edit ${def.name}` : 'New field'} footer={<><Button data-action="settings.custom-fields.cancel" onClick={onClose}>Cancel</Button><Button data-action="settings.custom-fields.save-changes" variant="primary" disabled={!name.trim() || !key || (choice && !options.length) || (type === 'lookup' && (!look.through || !look.field))} loading={save.isPending} onClick={() => save.mutate({ id: def?.id, name: name.trim(), required: required && type !== 'lookup', settings: choice ? { ...def?.settings, options } : type === 'lookup' ? { through: look.through, field: look.field, agg: look.agg ?? 'list', ...(look.filter ? { filter: look.filter } : {}) } : def?.settings ?? {}, ...(def ? {} : { resource, key, type, position: at }) }, { onSuccess: () => { if (type === 'lookup') void qc.invalidateQueries({ queryKey: [resource] }); onClose() } })}>{def ? 'Save changes' : 'Create field'}</Button></>}><div className="grid gap-4">{err && <p role="alert" className="text-sm text-danger">{err.message}</p>}<FormField label="Name" hint={key && <span className="font-mono">custom.{key}</span>}>{(p) => <Input data-action="settings.custom-fields.name" {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</FormField><FormField label="Type" hint={def ? "Can't change once the field exists" : undefined}>{(p) => <Select data-action="settings.custom-fields.type" {...p} disabled={!!def} value={type} options={FIELD_TYPES} onChange={(t) => { if (!t) return; setType(t); if (/select/.test(t) && !opts.length) setOpts([0, 1, 2].map((i) => ({ id: newOptionId(), label: '', color: HUES[i]! }))) }} />}</FormField>
    {choice && <div><p className="mb-1.5 text-sm font-medium text-ink-2">Options and their colours</p><OptionsForm status={false} value={opts} onChange={setOpts} /></div>}{type === 'lookup' ? <LookupFields value={look} onChange={setLook} ways={ways} fields={all && way ? fieldsAt(all, way.to) : []} /> : <label className="flex items-center gap-2 text-sm"><Checkbox data-action="settings.custom-fields.required" label="Required" checked={required} onChange={setReq} />Must be filled in</label>}</div></Dialog>
}

/** A cell that opens its editor where it stands. Clicks inside never reach the row, which would open the record. */
export function Cell({ children, label, item, editor }: { children: ReactNode; label: string; item: string; editor: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false)
  return <span className="block" onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}><Popover open={open} onOpenChange={setOpen} trigger={<button type="button" data-action="records.own-fields.edit-cell" data-item={item} aria-label={label} className="-mx-1.5 flex min-h-7 w-[calc(100%+0.75rem)] min-w-16 items-center rounded-md px-1.5 text-left hover:bg-sunken hover:ring-1 hover:ring-line-strong data-[state=open]:bg-sunken data-[state=open]:ring-1 data-[state=open]:ring-ink">{children ?? <span className="text-ink-3">–</span>}</button>}>{editor(() => setOpen(false))}</Popover></span>
}
function Typed({ kind, value, name, onSave, close }: { kind: string; value: unknown; name: string; onSave: (v: unknown) => void; close: () => void }) {
  const [v, setV] = useState(value === null || value === undefined ? '' : String(value)), done = () => { const x = v.trim() === '' ? null : kind === 'number' ? Number(v) : v.trim(); if (x !== (value ?? null)) onSave(x); close() }
  return <form className="grid gap-2" onSubmit={(e) => { e.preventDefault(); done() }}><Input data-action="records.own-fields.cell-value" aria-label={name} autoFocus type={kind === 'text' ? 'text' : kind} step="any" value={v} onChange={(e) => setV(e.target.value)} /><div className="flex justify-between"><Button data-action="records.own-fields.cell-clear" size="xs" variant="ghost" onClick={() => { onSave(null); close() }}>Clear</Button><Button data-action="records.own-fields.cell-save" size="xs" variant="primary" type="submit">Save</Button></div></form>
}
export function People({ value, onPick }: { value: unknown; onPick: (v: string | null) => void }) {
  const m = useMembers(); return <OptionList data-action="records.own-fields.person" search value={value ? [String(value)] : []} options={(m.data ?? []).filter((x) => x.active).map((x) => ({ value: x.user_id, label: x.name, icon: <Avatar name={x.name} src={x.avatar_url} color={x.color} size={20} /> }))} onPick={(v) => onPick(v === value ? null : v)} />
}
/** A built-in field edited in its cell: a choice, a date or a person. */
export function FieldCell({ resource, field, row, label, children }: { resource: string; field: Field; row: Row; label: string; children: ReactNode }) {
  const res = useResource(resource), save = useSave(resource), v = row[field.name], set = (x: unknown) => save.mutate({ id: row.id, [field.name]: x }); if (!res?.can_write || field.readonly) return <>{children}</>
  return <Cell label={`${label} of ${row[res.title] ?? 'record'}`} item={field.name} editor={(close) => field.type === 'enum' ? <OptionList data-action="records.own-fields.choice" value={v ? [String(v)] : []} options={(field.of as string[]).map((o) => ({ value: o, label: human(o), color: STATUS[o] }))} onPick={(x) => { set(x); close() }} /> : field.type === 'ref' ? <People value={v} onPick={(x) => { set(x); close() }} /> : <Typed kind={field.type === 'date' ? 'date' : 'text'} value={v} name={label} onSave={set} close={close} />}>{children}</Cell>
}
/** One of the organisation's own fields in its cell. Options can be made, renamed and coloured right there. */
export function OwnCell({ resource, def, row }: { resource: string; def: CustomDef; row: Row }) {
  const res = useResource(resource), can = !!useResource('custom_fields')?.can_write, save = useSave(resource), fields = useSave('custom_fields'), [draft, setDraft] = useState<Option[] | null>(null), v = row.custom?.[def.key], set = (x: unknown) => save.mutate({ id: row.id, custom: { [def.key]: x } }), none = v === null || v === undefined || v === ''
  const shown = none ? null : <CustomValue def={def} value={v} />; if (!res?.can_write || def.type === 'lookup') return shown
  if (def.type === 'checkbox') return <span onClick={(e) => e.stopPropagation()}><Checkbox data-action="records.own-fields.tick" label={`${def.name} of ${row[res.title] ?? 'record'}`} checked={v === true} onChange={set} /></span>
  const many = def.type === 'multi_select', list = many ? (Array.isArray(v) ? v as string[] : []) : none ? [] : [String(v)], opts = coloured(def), known = new Set(opts.map((o) => o.id))
  const keep = (l: Option[]) => { const options = storedOptions(l, known); return fields.mutateAsync({ id: def.id, settings: { ...def.settings, options } }).then(() => options) }
  const pick = (id: string, close: () => void) => { if (many) { const n = list.includes(id) ? list.filter((x) => x !== id) : [...list, id]; set(n.length ? n : null) } else { set(list[0] === id ? null : id); close() } }
  return <Cell label={`${def.name} of ${row[res.title] ?? 'record'}`} item={`custom.${def.key}`} editor={(close) => def.type === 'user' ? <People value={v} onPick={(x) => { set(x); close() }} /> : def.type !== 'select' && !many ? <Typed kind={def.type} value={v} name={def.name} onSave={set} close={close} />
    : draft ? <div><OptionsForm status={false} value={draft} onChange={setDraft} /><div className="mt-2 flex justify-end gap-2 border-t border-line pt-2"><Button data-action="records.own-fields.cancel-options" onClick={() => setDraft(null)}>Cancel</Button><Button data-action="records.own-fields.save-options" variant="primary" loading={fields.isPending} disabled={!draft.some((o) => o.label.trim())} onClick={() => void keep(draft).then(() => setDraft(null), () => {})}>Save options</Button></div></div>
    : <div><OptionList data-action="records.own-fields.option" search multiple={many} value={list} options={opts.map((o) => ({ value: o.id, label: o.label, color: o.color }))} onPick={(id) => pick(id, close)} empty="No matching option" onCreate={can ? (label) => void keep([...opts, { id: newOptionId(), label, color: HUES[opts.length % HUES.length]! }]).then((o) => pick(o[o.length - 1]!.id, close), () => {}) : undefined} />{can && <div className="mt-1 border-t border-line pt-1"><Button data-action="records.own-fields.edit-options" size="xs" variant="ghost" icon={Pencil} onClick={() => setDraft(opts)}>Edit options and colours</Button></div>}</div>}>{shown}</Cell>
}

/** Which own columns someone put away, remembered on this device. */
export function useHidden(resource: string) {
  const at = `keystead.columns.${resource}`, [hidden, set] = useState<string[]>(() => { try { return JSON.parse(localStorage.getItem(at) ?? '[]') as string[] } catch { return [] } })
  return [hidden, (n: string[]) => { set(n); try { localStorage.setItem(at, JSON.stringify(n)) } catch { /* private window */ } }] as const
}
/** The head of an own column: its menu, for those who may change fields. */
export function OwnHead({ def, defs, onHide }: { def: CustomDef; defs: CustomDef[]; onHide: () => void }) {
  const can = !!useResource('custom_fields')?.can_write, admin = useCan()('admin', true), del = useRemove('custom_fields'), [edit, setEdit] = useState(false), [gone, setGone] = useState(false), i = defs.indexOf(def)
  const move = useAction(async (by: number) => { const a = [...defs]; a.splice(i, 1); a.splice(i + by, 0, def); await api.post('/r/custom_fields/bulk', { update: a.map((f, k) => ({ id: f.id, position: k + 1 })) }) }, ['custom_fields'])
  return <><Menu trigger={<button type="button" data-action="records.own-fields.column" data-item={def.key} className="inline-flex items-center gap-1 hover:text-ink">{def.name}</button>} items={[can && { act: 'records.own-fields.edit-column', label: /select/.test(def.type) ? 'Edit column and options' : 'Edit column', icon: Pencil, onSelect: () => setEdit(true) }, can && i > 0 && { act: 'records.own-fields.move-left', label: 'Move left', onSelect: () => move.mutate(-1) }, can && i < defs.length - 1 && { act: 'records.own-fields.move-right', label: 'Move right', onSelect: () => move.mutate(1) }, { act: 'records.own-fields.hide-column', label: 'Hide for me', icon: EyeOff, onSelect: onHide }, admin && 'separator', admin && { act: 'records.own-fields.delete-column', label: 'Delete column', icon: Trash2, danger: true, onSelect: () => setGone(true) }]} />
    {edit && <FieldDialog resource={def.resource} def={def} at={def.position} taken={[]} onClose={() => setEdit(false)} />}<Confirm data-action="records.own-fields.confirm-delete" open={gone} onOpenChange={setGone} title={`Delete “${def.name}”?`} body="Its values stop showing on every record, for everyone." action="Delete column" loading={del.isPending} onConfirm={() => del.mutate(def.id, { onSuccess: () => setGone(false) })} /></>
}
/** The plus at the end of the heads: a new column, or one brought back. */
export function AddColumn({ resource, defs, hidden, onShow }: { resource: string; defs: CustomDef[]; hidden: CustomDef[]; onShow: (key: string) => void }) {
  const can = !!useResource('custom_fields')?.can_write, [add, setAdd] = useState(false); if (!can && !hidden.length) return null
  const plus = <Button data-action="records.own-fields.add-column" size="icon" variant="ghost" aria-label="Add a column" title="Add a column" onClick={hidden.length ? undefined : () => setAdd(true)}><Plus /></Button>
  return <>{hidden.length ? <Menu align="end" trigger={plus} items={[can && { act: 'records.own-fields.new-column', label: 'New column', icon: Plus, onSelect: () => setAdd(true) }, can && 'separator', { heading: 'Hidden columns' }, ...hidden.map((d) => ({ act: 'records.own-fields.show', label: `Show ${d.name}`, onSelect: () => onShow(d.key) }))]} /> : plus}{add && <FieldDialog resource={resource} def={null} at={defs.length + 1} taken={defs.map((d) => d.key)} onClose={() => setAdd(false)} />}</>
}
