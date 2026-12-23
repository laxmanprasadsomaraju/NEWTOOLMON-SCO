'use client'
import { useMutation } from '@tanstack/react-query'
import { Paperclip } from 'lucide-react'
import { api, ApiError } from '@/lib/api'
import { fault, KIND, optionsOf } from '@/lib/agreements/fields'
import type { Key } from '@/lib/i18n/sign'
import { cn } from '@/lib/format'
import { FormField, Input, Spinner, Textarea } from '@/components/ui'
import type { MyField } from './types'
import { useWords } from './words'

/** What to tell someone about an answer, or undefined when it is fine. */
export function useFault() {
  const { t } = useWords()
  return (f: MyField, v: unknown): string | undefined => {
    const e = fault(f, v), r = f.validation ?? {}; if (!e) return undefined; if (e !== 'required' && r.message) return r.message
    const chars = f.kind !== 'number', k: Record<string, [Key, number?]> = { required: [['radio', 'select', 'multi_select', 'checkbox', 'file', 'image', 'stamp'].includes(f.kind) ? 'err_choose' : 'err_required'], email: ['err_email'], phone: ['err_phone'], number: ['err_number'], min: [chars ? 'err_short' : 'err_low', r.min], max: [chars ? 'err_long' : 'err_high', r.max], pattern: ['err_pattern'] }
    const [key, n] = k[e]!; return t(key, { n })
  }
}
const TYPES: Partial<Record<MyField['kind'], React.ComponentProps<'input'>>> = { email: { type: 'email', autoComplete: 'email', inputMode: 'email' }, phone: { type: 'tel', autoComplete: 'tel' }, number: { inputMode: 'decimal' }, date: { type: 'date' }, full_name: { autoComplete: 'name' }, company: { autoComplete: 'organization' } }
export type Picked = { name: string; url?: string }
export function FieldInput({ field: f, value, onChange, error, token, picked, onPicked }: { field: MyField; value: unknown; onChange: (v: unknown) => void; error?: string; token: string; picked?: Picked; onPicked: (p: Picked | undefined) => void }) {
  const { t, problem } = useWords(), label = f.label || KIND[f.kind].label, name = `${label}${f.required ? '' : ` (${t('optional')})`}`, box = 'flex min-h-11 cursor-pointer items-center gap-3 rounded-md border border-line-strong px-3 py-2 text-base has-checked:border-accent has-checked:bg-accent-soft has-focus-visible:outline-2 has-focus-visible:outline-accent'
  const up = useMutation({ meta: { quiet: true }, mutationFn: async (file: File) => { if (file.size > 25 * 1024 * 1024) throw new ApiError(422, 'invalid', t('err_file')); const b = new FormData(); b.set('field_id', f.id); b.set('file', file); return { r: await api.post<{ file_id: string; name: string }>(`/public/sign/${token}/files`, b), file } }, onSuccess: ({ r, file }) => { onChange(r.file_id); onPicked({ name: r.name, url: /^image\/(png|jpeg)$/.test(file.type) ? URL.createObjectURL(file) : undefined }) } })
  if (f.kind === 'checkbox') return <div><label className={box}><input data-action="sign.field-input.value" type="checkbox" className="size-5 shrink-0 accent-(--accent)" checked={value === true} aria-invalid={!!error} aria-describedby={error ? `er-${f.id}` : undefined} onChange={(e) => onChange(e.target.checked)} /><span>{name}</span></label>{error && <p id={`er-${f.id}`} className="mt-1 text-sm text-danger">{error}</p>}</div>
  if (f.kind === 'radio' || f.kind === 'multi_select') {
    const many = f.kind === 'multi_select', now = (many ? (value as string[] | null) ?? [] : [value]) as unknown[]
    return <fieldset aria-describedby={error ? `er-${f.id}` : undefined}><legend className="mb-1.5 text-sm font-medium text-ink-2">{name}</legend><div className="grid gap-2">{optionsOf(f).map((o, i) => <label key={o.value} data-item={o.value} className={box}><input data-action="sign.field-input.value-2" type={many ? 'checkbox' : 'radio'} name={f.id} className="size-5 shrink-0 accent-(--accent)" checked={now.includes(o.value)} onChange={(e) => onChange(many ? (e.target.checked ? [...now, o.value] : now.filter((x) => x !== o.value)) : o.value)} />{o.label}</label>)}</div>{error && <p id={`er-${f.id}`} className="mt-1 text-sm text-danger">{error}</p>}</fieldset>
  }
  if (f.kind === 'image' || f.kind === 'stamp' || f.kind === 'file') return <FormField label={name} error={up.error ? problem(up.error) : error}>{(p) => <div className="grid gap-2">{value ? <div className="flex items-center gap-2 rounded-md border border-line px-3 py-2 text-sm">{picked?.url || f.image ? <img src={picked?.url ?? f.image!} alt="" className="max-h-16 rounded bg-white" /> : <Paperclip aria-hidden className="size-4" />}<span className="min-w-0 flex-1 truncate">{picked?.name ?? t('saved')}</span><button data-action="sign.field-input.press" type="button" className="h-9 px-2 text-accent" onClick={() => { onChange(null); onPicked(undefined) }}>{t('remove')}</button></div> : null}
    <div className="flex items-center gap-2"><input data-action="sign.field-input.file" {...p} type="file" accept={f.kind === 'file' ? 'application/pdf,image/png,image/jpeg' : 'image/png,image/jpeg'} disabled={up.isPending} className="min-w-0 flex-1 text-sm file:me-3 file:h-10 file:rounded-md file:border file:border-line-strong file:bg-surface file:px-3" onChange={(e) => { const x = e.target.files?.[0]; e.target.value = ''; if (x) up.mutate(x) }} />{up.isPending && <Spinner />}</div></div>}</FormField>
  const s = value === null || value === undefined ? '' : String(value)
  return <FormField label={name} error={error}>{(p) => f.kind === 'select' ? <select data-action="sign.field-input.open-label" {...p} className={cn('field h-11 text-base')} value={s} onChange={(e) => onChange(e.target.value || null)}><option value="">{t('choose')}</option>{optionsOf(f).map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}</select>
    : f.kind === 'long_text' ? <Textarea data-action="sign.field-input.value-3" {...p} rows={4} className="text-base" value={s} onChange={(e) => onChange(e.target.value)} /> : <Input data-action="sign.field-input.value-4" {...p} {...TYPES[f.kind]} className="h-11 text-base" value={s} onChange={(e) => onChange(f.kind === 'number' ? e.target.value.replace(',', '.') : e.target.value)} />}</FormField>
}
