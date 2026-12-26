/** What each kind of financial document is called and what can happen to it next. The server enforces the same rules. */
export type Kind = 'quote' | 'order' | 'contract' | 'invoice' | 'prepayment_invoice' | 'credit_note' | 'purchase_order' | 'bill'
export type DocStatus = 'draft' | 'pending_approval' | 'approved' | 'sent' | 'viewed' | 'accepted' | 'declined' | 'partially_paid' | 'paid' | 'overdue' | 'void' | 'received' | 'closed'
type Info = { one: string; many: string; purchase?: boolean; list: { href: string; label: string }; due?: string; converts: Kind[] }
export const KINDS: Record<Kind, Info> = {
  quote: { one: 'quote', many: 'Quotes', list: { href: '/quotes', label: 'Quotes' }, due: 'Valid until', converts: ['order', 'contract', 'prepayment_invoice', 'invoice', 'purchase_order'] },
  order: { one: 'order', many: 'Orders', list: { href: '/invoices?tab=order', label: 'Orders' }, due: 'Deliver by', converts: ['prepayment_invoice', 'invoice', 'purchase_order'] },
  contract: { one: 'contract', many: 'Contracts', list: { href: '/invoices?tab=contract', label: 'Contracts' }, due: 'Ends', converts: ['prepayment_invoice', 'invoice', 'purchase_order'] },
  invoice: { one: 'invoice', many: 'Invoices', list: { href: '/invoices', label: 'Invoices' }, due: 'Due', converts: ['credit_note'] },
  prepayment_invoice: { one: 'prepayment invoice', many: 'Prepayment invoices', list: { href: '/invoices?tab=prepayment_invoice', label: 'Prepayments' }, due: 'Due', converts: ['credit_note'] },
  credit_note: { one: 'credit note', many: 'Credit notes', list: { href: '/invoices?tab=credit_note', label: 'Credit notes' }, converts: [] },
  purchase_order: { one: 'purchase order', many: 'Purchase orders', purchase: true, list: { href: '/purchasing', label: 'Purchase orders' }, due: 'Deliver by', converts: ['bill'] },
  bill: { one: 'bill', many: 'Bills', purchase: true, list: { href: '/purchasing?tab=bill', label: 'Bills' }, due: 'Due', converts: [] },
}
export const kindInfo = (k: string): Info => KINDS[k as Kind] ?? KINDS.invoice
export type ActionKey = 'send' | 'request-approval' | 'approve' | 'reject' | 'accept' | 'decline' | 'mark-received' | 'payment' | 'remind' | 'credit' | 'convert' | 'create-project' | 'reopen' | 'close' | 'void' | 'duplicate' | 'delete'
export type Ctx = { kind: string; status: string; numbered: boolean; balance: number; paid: number; hasProject: boolean; canWrite: boolean; canProject: boolean; canApprove: boolean; /** a rule asks for an approval it doesn't have */ needsApproval?: boolean; hasLines: boolean; derived: boolean }
/** Kinds whose numbers must be gap-free and whose content is final once issued. */
export const statutory = (kind: string) => kind === 'invoice' || kind === 'prepayment_invoice' || kind === 'credit_note'
/** Valid next steps, most likely first; the first one is the primary button. Mirrors `allowed` in the server's documents module. */
export function nextActions(c: Ctx): ActionKey[] {
  const out: ActionKey[] = [], k = c.kind as Kind, is = (...x: DocStatus[]) => x.includes(c.status as DocStatus)
  // Being asked to approve is itself the permission, even for people who can only read finance.
  if (is('pending_approval') && c.canApprove) out.push('approve', 'reject')
  if (!c.canWrite) return out
  const agreement = k === 'quote' || k === 'order' || k === 'contract', offer = agreement || k === 'purchase_order', full = c.hasLines || k === 'contract'
  // What still needs somebody's yes can't go out, so asking comes first and sending isn't offered.
  if (is('draft', 'approved') && full && !c.needsApproval) out.push(k === 'bill' ? 'mark-received' : 'send')
  if ((is('draft') || (is('approved') && c.needsApproval)) && full) out.push('request-approval')
  if (agreement) {
    if (is('sent', 'viewed')) out.push('accept', 'decline')
    if (is('accepted') || (k !== 'quote' && is('approved', 'sent', 'viewed'))) out.push('convert')
    if (is('approved', 'sent', 'viewed', 'accepted') && !c.hasProject && c.canProject) out.push('create-project')
    if (is('declined')) out.push('accept')
  }
  if (k === 'purchase_order') { if (is('sent', 'viewed', 'accepted')) out.push('mark-received'); if (is('approved', 'sent', 'viewed', 'accepted', 'received')) out.push('convert') }
  if (k === 'invoice' || k === 'prepayment_invoice') { if (is('sent', 'viewed', 'overdue', 'partially_paid')) out.push('payment', 'remind', 'credit'); if (is('paid')) out.push('credit') }
  if (k === 'credit_note' && c.balance > 0 && is('sent', 'viewed', 'partially_paid')) out.push('payment')
  if (k === 'bill' && c.balance > 0 && is('approved', 'received', 'overdue', 'partially_paid')) out.push('payment')
  if (offer && is('accepted', 'received')) out.push('close')
  if (!c.derived && !c.paid && (is('approved', 'pending_approval') || (offer && is('sent', 'viewed', 'declined')) || (k === 'bill' && is('received')))) out.push('reopen')
  out.push('duplicate')
  // An invoice that already took a number has to stay in the books, so it is voided rather than deleted.
  if (is('draft')) out.push(statutory(k) && c.numbered ? 'void' : 'delete')
  else if (!c.derived && !c.paid && is('approved', 'sent', 'viewed', 'accepted', 'declined', 'received', 'overdue')) out.push('void')
  return out
}
export const editable = (status: string) => status === 'draft'
/** Lifecycle shown at the top of a document. `at` is the index reached; -1 when it left the path (declined, void). */
export function lifecycle(kind: string, status: string): { steps: string[]; at: number } {
  const steps = kind === 'bill' ? ['draft', 'received', 'paid'] : kind === 'purchase_order' ? ['draft', 'sent', 'received'] : kind === 'credit_note' ? ['draft', 'sent'] : kind === 'invoice' || kind === 'prepayment_invoice' ? ['draft', 'sent', 'paid'] : ['draft', 'sent', 'accepted']
  if (status === 'declined' || status === 'void') return { steps: [...steps.slice(0, status === 'void' ? 1 : 2), status], at: -1 }
  const near: Record<string, string> = { pending_approval: 'draft', approved: kind === 'bill' ? 'received' : 'draft', viewed: 'sent', overdue: kind === 'bill' ? 'received' : 'sent', partially_paid: kind === 'bill' ? 'received' : 'sent' }
  return { steps, at: status === 'closed' ? steps.length - 1 : Math.max(0, steps.indexOf(near[status] ?? status)) }
}
