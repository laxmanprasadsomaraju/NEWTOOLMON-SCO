import type { JSONContent } from '@tiptap/react'
import type { Row } from '@/lib/api'
/** Shapes from docs/AGREEMENTS.md. The engine decides; these only describe. */
export type Kind = 'proposal' | 'contract' | 'nda' | 'form' | 'other'
export type Status = 'draft' | 'pending_approval' | 'approved' | 'sent' | 'viewed' | 'partially_signed' | 'completed' | 'declined' | 'expired' | 'voided'
export type Role = 'signer' | 'approver' | 'viewer' | 'cc'
export type Auth = 'link' | 'access_code' | 'email_code' | 'sms_code' | 'account'
export type FieldKind = 'signature' | 'initials' | 'date' | 'full_name' | 'email' | 'company' | 'text' | 'long_text' | 'number' | 'phone' | 'checkbox' | 'radio' | 'select' | 'multi_select' | 'image' | 'stamp' | 'file'
export type Condition = { field_id: string; op: 'equals' | 'not_equals' | 'contains' | 'filled' | 'empty' | 'greater' | 'less'; value?: unknown }
export type Field = {
  id: string; recipient_id: string | null; /** templates name a role instead of a person */ role_key?: string | null; kind: FieldKind; label: string; required: boolean; options?: (string | { id: string; label?: string })[] | null; default_value?: unknown; value?: unknown
  page?: number | null; x?: number | null; y?: number | null; w?: number | null; h?: number | null; node_id?: string | null; condition?: Condition | null; validation?: { pattern?: string; min?: number; max?: number; message?: string } | null; position?: number
}
export type Recipient = Row & { role: Role; role_key?: string | null; name: string; email: string; phone?: string | null; contact_id?: string | null; user_id?: string | null; sign_order: number; auth: Auth; country?: string | null; language?: string | null; meaning?: string | null; status: string }
export type Agreement = Row & { kind: Kind; title: string; number?: string | null; status: Status; format: 'rich' | 'pdf'; content?: JSONContent | null; file_id?: string | null; ordered: boolean; signature_level: 'simple' | 'advanced' | 'qualified'; document_type: string; governing_law?: string | null; language?: string | null }
export type AgreementEvent = { id: string | number; at: string; kind: string; recipient_id?: string | null; actor_name?: string | null; recipient_name?: string | null; name?: string | null; reason?: string | null; seq?: number; erased?: boolean; ip?: string | null; user_agent?: string | null; auth?: string | null; data?: Record<string, unknown> | null; hash?: string | null; prev_hash?: string | null; email?: string | null }
export type Can = Partial<Record<'edit' | 'send' | 'sign' | 'approve' | 'request_approval' | 'remind' | 'void' | 'extend' | 'revise' | 'delete' | 'override', boolean>>
/** A linked quote as it is printed. */
export type Quote = Omit<Row, 'id'> & { lines: Row[] }
export type Full = {
  agreement: Agreement; recipients: Recipient[]; fields: Field[]; document?: Quote | null; approvals?: Row[]; events: AgreementEvent[]
  versions: { version: number; sent_at?: string | null; created_at?: string | null; content_hash?: string | null }[]; views: { recipient_id: string; at: string; pages: Record<string, number> }[]; can: Can
}
export type Problem = { code: string; message: string; field_id?: string | null; recipient_id?: string | null }
export type Fit = { place: string; severity: 'info' | 'caution' | 'stop'; text: string; reference?: string | null; url?: string | null; basis?: string | null; checked?: string | null }
export type Check = { ready: boolean; problems: Problem[]; fit: Fit[] }
export type Seal = { ok: boolean; self_made?: boolean; covers_whole_file?: boolean; note?: string; problems?: string[]; certificate?: { subject?: string; issuer?: string; valid_to?: string } | string | null; signatures?: Record<string, unknown>[] }
export type Verify = { valid: boolean; problems?: string[]; broken_at?: number | null; events?: number; evidence_hash?: string | null; content_hash?: string | null; content_hash_ok?: boolean | null; signed_file_ok?: boolean | null; seal?: Seal | null; timestamp?: { ok: boolean; at?: string; authority?: string } | null; sealed?: boolean; sha256?: string }
export type Summary = { by_status: Partial<Record<Status, number>>; waiting_on_me: { agreement_id: string; title: string; number?: string | null; recipient_id: string; role: Role; sent_at?: string | null; expires_at?: string | null }[]; to_approve: { agreement_id: string; title: string; number?: string | null }[]; waiting_on_others: number; expiring: number; median_hours: number | null }
