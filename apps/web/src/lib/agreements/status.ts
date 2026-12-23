import { STATUS } from '@/lib/format'
import type { Auth, Kind, Role, Status } from './types'
Object.assign(STATUS, { partially_signed: '#8a4fd0', voided: '#8b8d98', expired: '#b98900', expiring: '#b98900', ended: '#6f7872', signed: '#1f9d57', waiting: '#6f7872', withdrawn: '#c4342d', untested: '#8b8d98', connected: '#1f9d57', failed: '#c4342d', reviewed: '#1f9d57' })
export const KIND_NAME: Record<Kind, { one: string; label: string }> = { proposal: { one: 'proposal', label: 'Proposal' }, contract: { one: 'contract', label: 'Contract' }, nda: { one: 'NDA', label: 'NDA' }, form: { one: 'form', label: 'Form' }, other: { one: 'agreement', label: 'Other' } }
export const DOCUMENT_TYPES = ['general', 'employment', 'nda', 'sales', 'consumer', 'lease', 'real_estate', 'guarantee', 'power_of_attorney', 'will', 'family', 'loan', 'government', 'health', 'other']
export const ROLE_NAME: Record<Role, { label: string; hint: string }> = { signer: { label: 'Signs', hint: 'Fills in fields and signs' }, approver: { label: 'Approves', hint: 'Agrees without a signature field' }, viewer: { label: 'Reads', hint: 'Can open it, nothing to do' }, cc: { label: 'Gets a copy', hint: 'Receives the finished document' } }
export const AUTH_NAME: Record<Auth, { label: string; hint: string }> = {
  link: { label: 'Link only', hint: 'Whoever has the link can open it' }, access_code: { label: 'Access code', hint: 'You agree on a code and tell them yourself' }, email_code: { label: 'Code by email', hint: 'A code is sent to their address when they open the link' },
  sms_code: { label: 'Code by text message', hint: 'Needs their phone number and your SMS service' }, account: { label: 'Signed-in account', hint: 'For members: password, and the app code if they use one' },
}
export const MEANINGS = ['signed', 'approved', 'witnessed', 'reviewed', 'acknowledged']
export const OPEN: Status[] = ['sent', 'viewed', 'partially_signed']
/** The steps shown at the top. `at` is -1 when it left the path. */
export function progress(s: Status): { steps: string[]; at: number } {
  if (s === 'declined' || s === 'voided' || s === 'expired') return { steps: ['draft', 'sent', s], at: -1 }
  const steps = ['draft', 'sent', 'partially_signed', 'completed'], near: Record<string, string> = { pending_approval: 'draft', approved: 'draft', viewed: 'sent' }
  return { steps, at: steps.indexOf(near[s] ?? s) }
}
const V: Record<string, string> = {
  sent: 'sent it', asked: 'was asked to sign', viewed: 'opened it', signed: 'signed', approved: 'approved it', rejected: 'sent it back', declined: 'declined', completed: 'Everyone has finished', voided: 'stopped it', expired: 'It expired', reminded: 'was reminded',
  consent_withdrawn: 'withdrew their consent to sign electronically', delegated: 'handed it to someone else', reassigned: 'was replaced by someone else', another_way_requested: 'asked to sign another way', code_sent: 'was sent a code', unlock_failed: 'entered something wrong to get in', unlocked: 'confirmed who they are',
  sealed: 'The signed file was sealed', approval_requested: 'asked for approval', extended: 'changed the last day to sign', revised: 'started a new version', link_created: 'got a new link', fit_overridden: 'sent it despite a warning', in_person_started: 'started signing in person', downloaded: 'downloaded a copy', provider_started: 'went to the signing provider', provider_refused: 'did not approve at the provider',
}
export const eventText = (kind: string) => V[kind.replace(/^(agreement|recipient)[._]/, '')] ?? kind.replace(/[._]/g, ' ')
/** Sentences that already have a subject don't get a name in front. */
export const standalone = (kind: string) => /^[A-Z]/.test(eventText(kind))
