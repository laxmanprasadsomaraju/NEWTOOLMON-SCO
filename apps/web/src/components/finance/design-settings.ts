import type { JSONContent } from '@tiptap/react'
import type { Row } from '@/lib/api'
/** The settings a design may have. The server checks the same list (`business/designs.rs`). */
export type Settings = { layout?: string; color?: string | null; size?: number | null; paper?: string; language?: string | null; columns?: string[] | null; show?: Record<string, boolean>; words?: Record<string, string>; hours?: string | null; numbers?: string | null; dates?: string | null; footer?: string | null }
export type Design = Row & { name: string; settings: Settings; before: JSONContent | null; after: JSONContent | null }
export const LAYOUTS = [{ value: 'classic', label: 'Classic' }, { value: 'modern', label: 'Modern' }, { value: 'compact', label: 'Compact' }, { value: 'letter', label: 'Letter' }]
export const COLUMNS = [{ key: 'quantity', label: 'Quantity' }, { key: 'unit_price', label: 'Price' }, { key: 'discount', label: 'Discount' }, { key: 'tax', label: 'Tax' }, { key: 'amount', label: 'Amount' }]
export const SHOW: { key: string; label: string; on: boolean }[] = [
  { key: 'logo', label: 'Logo', on: true }, { key: 'contact', label: 'Name of the contact', on: true }, { key: 'tax_numbers', label: 'Tax numbers', on: true }, { key: 'reference', label: 'Reference', on: true }, { key: 'project', label: 'Project', on: false }, { key: 'hours_total', label: 'Total hours', on: false },
  { key: 'descriptions', label: 'Descriptions under lines', on: true }, { key: 'section_sums', label: 'Sum of each section', on: true }, { key: 'terms', label: 'Terms and notes', on: true }, { key: 'bank', label: 'Payment details', on: true }, { key: 'pay_code', label: 'Code to scan and pay', on: true },
]
export const LANGUAGES = [['en', 'English'], ['de', 'Deutsch'], ['fr', 'Français'], ['es', 'Español'], ['it', 'Italiano'], ['nl', 'Nederlands'], ['pt', 'Português']].map(([value, label]) => ({ value: value!, label: label! }))
export const VARIABLES = [
  ['contact.first_name', 'First name'], ['contact.name', 'Contact name'], ['company.name', 'Client'], ['kind', 'Kind of document'], ['document.number', 'Number'], ['document.total', 'Total'], ['document.balance', 'Still open'], ['document.issue_date', 'Date'], ['document.due_date', 'Due date'], ['document.hours', 'Hours'], ['document.period', 'Period worked'],
  ['document.reference', 'Reference'], ['document.title', 'Title'], ['project.name', 'Project'], ['org.name', 'Your organisation'], ['me.name', 'Your name'], ['me.email', 'Your email'],
].map(([key, label]) => ({ key: key!, label: label! }))
/** The order a design gives its columns, then the ones it leaves out. */
export const columnsOf = (s: Settings) => { const on = s.columns ?? COLUMNS.map((c) => c.key); return [...on, ...COLUMNS.map((c) => c.key).filter((c) => !on.includes(c))].map((key) => ({ key, label: COLUMNS.find((c) => c.key === key)?.label ?? key, on: on.includes(key) || key === 'amount' })) }
export const isOn = (s: Settings, key: string) => s.show?.[key] ?? SHOW.find((x) => x.key === key)?.on ?? false
/** What the preview and a new design need: nothing about who made it or when. */
export const bare = (d: Partial<Design>) => ({ name: d.name ?? '', description: d.description ?? null, kinds: d.kinds ?? [], settings: d.settings ?? {}, before: d.before ?? null, after: d.after ?? null, email_subject: d.email_subject ?? null, email_message: d.email_message ?? null, reminder_subject: d.reminder_subject ?? null, reminder_message: d.reminder_message ?? null })
