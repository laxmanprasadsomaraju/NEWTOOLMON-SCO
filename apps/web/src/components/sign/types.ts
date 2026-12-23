import type { JSONContent } from '@tiptap/react'
import type { Auth, Field, Quote, Role } from '@/lib/agreements/types'
import type { Org } from './words'
export type State = 'locked' | 'open' | 'waiting' | 'signed' | 'completed' | 'declined' | 'voided' | 'expired' | 'withdrawn'
export type MyField = Field & { image?: string | null; text?: string | null }
/** What someone who already finished filled in. */
export type Other = Pick<Field, 'id' | 'kind' | 'label' | 'page' | 'x' | 'y' | 'w' | 'h' | 'node_id'> & { by?: string | null; value?: string | null; signature_image?: string | null; text?: string | null }
export type Mark = { method: 'typed'; text: string } | { method: 'drawn' | 'uploaded'; image: string }
/** `GET /public/sign/{token}`. Everything after `agreement.title` is there only once the door is open. */
export type Request = {
  state: State; org: Org; sender?: { name: string; email: string } | null; tries_left?: number | null
  recipient: { id: string; name: string; email?: string | null; role: Role; meaning?: string | null; auth: Auth; language?: string | null; in_person?: boolean; signed_in_as?: boolean | null }
  agreement: { title: string; number?: string | null; message?: string | null; format?: 'rich' | 'pdf'; content?: JSONContent | null; language?: string | null; expires_at?: string | null; signature_level?: string; redirect_url?: string | null; signed_copy_ready?: boolean }
  recipients?: { name: string; role: Role; status: string; sign_order: number; me?: boolean }[]; fields?: MyField[]; others?: Other[]; document?: Quote | null
  disclosure?: { version: number; language: string; text: string }; privacy_url?: string | null; provider?: { name: string } | null
}
