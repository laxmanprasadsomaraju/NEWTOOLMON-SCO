import type { JSONContent } from '@tiptap/react'
import type { Row } from '@/lib/api'
/** Shapes from docs/AGREEMENTS.md. The engine decides; these only describe. */
export type Kind = 'proposal' | 'contract' | 'nda' | 'form' | 'other'
export type Status = 'draft' | 'pending_approval' | 'approved' | 'sent' | 'viewed' | 'partially_signed' | 'completed' | 'declined' | 'expired' | 'voided'
export type Role = 'signer' | 'approver' | 'viewer' | 'cc'
export type Auth = 'link' | 'access_code' | 'email_code' | 'sms_code' | 'account'
export type FieldKind = 'signature' | 'initials' | 'date' | 'full_name' | 'email' | 'company' | 'text' | 'long_text' | 'number' | 'phone' | 'checkbox' | 'radio' | 'select' | 'multi_select' | 'image' | 'stamp' | 'file'
export type Condition = { field_id: string; op: 'eq' | 'ne' | 'empty' | 'not_empty' | 'contains'; value?: unknown }
export type Field = {
  id: string; recipient_id: string | null; /** templates name a role instead of a person */ role_key?: string | null; kind: FieldKind; label: string; required: boolean; options?: string[] | null; default_value?: unknown; value?: unknown
  page?: number | null; x?: number | null; y?: number | null; w?: number | null; h?: number | null; node_id?: string | null; condition?: Condition | null; validation?: { pattern?: string; min?: number; max?: number; message?: string } | null; position?: number
}
export type Recipient = Row & { role: Role; role_key?: string | null; name: string; email: string; phone?: string | null; contact_id?: string | null; user_id?: string | null; sign_order: number; auth: Auth; country?: string | null; language?: string | null; meaning?: string | null; status: string }
export type Agreement = Row & { kind: Kind; title: string; number?: string | null; status: Status; format: 'rich' | 'pdf'; content?: JSONContent | null; file_id?: string | null; ordered: boolean; signature_level: 'simple' | 'advanced' | 'qualified'; document_type: string; governing_law?: string | null; language?: string | null }
export type AgreementEvent = { id: string | number; at: string; kind: string; recipient_id?: string | null; actor_name?: string | null; ip?: string | null; user_agent?: string | null; auth?: string | null; data?: Record<string, unknown> | null; hash?: string | null }
export type Can = Partial<Record<'edit' | 'send' | 'approve' | 'request_approval' | 'remind' | 'void' | 'extend' | 'revise' | 'delete' | 'override', boolean>>
export type Full = {
  agreement: Agreement; recipients: Recipient[]; fields: Field[]; document?: { document: Row; lines: Row[] } | null; approvals?: Row[]; events: AgreementEvent[]
  versions: { version: number; sent_at?: string | null; created_at?: string | null; content_hash?: string | null }[]; views: { recipient_id: string; at: string; pages: Record<string, number> }[]; can: Can
}
export type Problem = { code: string; message: string; field_id?: string | null; recipient_id?: string | null }
export type Fit = { place: string; severity: 'info' | 'caution' | 'stop'; text: string; reference?: string | null; url?: string | null; basis?: string | null; checked?: string | null }
export type Check = { ready: boolean; problems: Problem[]; fit: Fit[] }
export type Verify = { valid: boolean; broken_at?: string | number | null; content_hash_ok?: boolean | null; signed_file_ok?: boolean | null; seal?: { ok: boolean; certificate?: string | { subject?: string; issuer?: string } | null; self_made?: boolean; covers_whole_file?: boolean } | null; timestamp?: { ok: boolean; at?: string; authority?: string } | null }
