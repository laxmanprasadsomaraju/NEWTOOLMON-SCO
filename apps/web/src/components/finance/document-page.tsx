'use client'
import { useQueryClient } from '@tanstack/react-query'
import { AlertCircle, Check, Download, Eye, Loader2, MoreHorizontal, ReceiptText, Share2 } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api, type Row } from '@/lib/api'
import { toPayload, totals } from '@/lib/billing'
import { useAction, useCan, useList, useMe, useRemove, useSave } from '@/lib/data'
import { editable, kindInfo, nextActions, type ActionKey } from '@/lib/documents'
import { Button, buttonClass, Confirm, Dialog, Drawer, ErrorState, FormField, IconButton, Input, Menu, PageFrame, Select, StatusPill, TabPanel, Tabs, type MenuItem } from '@/components/ui'
import { UpdatesThread } from '@/components/updates'
import { Connections, EventFeed, FilesPanel, Rows, Section, useFinance, useManages } from '@/components/business'
import { InlineFields } from '@/components/inline-fields'
import { useStored } from '@/components/shell'
import { OrderPick } from './client-orders'
import { Checks } from './doc-checks'
import { DocDialog, type DialogKey } from './doc-dialogs'
import { Approvals, Lineage, MarginPanel, Payments, Progress, TotalsBlock } from './doc-side'
import { docName } from './document-table'
import { HoursGrid } from './hours-grid'
import { LineGrid, LineView } from './line-grid'
import { NumCell } from './num-cell'
import { PaperPreview, saveFile } from './paper-preview'
import { EInvoiceCard, hasEInvoice } from './e-invoice'
import { RecurringDialog } from './recurring'
import { useCatalog } from './use-catalog'
import { useDocAction, useFull, useLines, type Full, type SaveState } from './use-document'

function label(a: ActionKey, d: Row): string {
  const one = kindInfo(d.kind).one
  const names: Record<ActionKey, string> = { send: `Send ${one}`, 'request-approval': 'Request approval', approve: 'Approve', reject: 'Send back', accept: 'Mark as accepted', decline: 'Mark as declined', 'mark-received': 'Mark as received', payment: d.kind === 'credit_note' ? 'Record refund' : 'Record payment', remind: 'Send reminder', credit: 'Credit', convert: d.kind === 'purchase_order' ? 'Create bill' : d.kind === 'quote' ? 'Convert' : 'Create invoice', 'create-project': 'Create project', reopen: 'Back to draft', close: `Close ${one}`, void: `Void ${one}`, duplicate: 'Duplicate', delete: `Delete ${one}` }
  return names[a]
}
function Saved({ state, retry }: { state: SaveState; retry: () => void }) {
  return <span role="status" className="flex items-center gap-1.5 text-xs text-ink-3">{state === 'saved' ? <><Check className="size-3.5" />Saved</> : state === 'error' ? <><AlertCircle className="size-3.5 text-danger" /><span className="text-danger">Not saved</span><Button data-action="finance.document-page.try-again" variant="link" size="sm" onClick={retry}>Try again</Button></> : state === 'invalid' ? <><AlertCircle className="size-3.5 text-warn" />Not saved yet</> : <><Loader2 className="size-3.5 animate-spin" />Saving</>}</span>
}
function SaveTemplate({ full, lines, onClose }: { full: Full; lines: object[]; onClose: () => void }) {
  const d = full.document; const [name, setName] = useState(d.title || ''); const save = useSave('templates', true)
  const go = () => name.trim() && save.mutate({ kind: 'document', name: name.trim(), category: kindInfo(d.kind).many, content: { kind: d.kind, intro: d.intro, terms: d.terms, discount_pct: d.discount_pct, lines } }, { onSuccess: () => { toast.success('Template saved'); onClose() } })
  return <Dialog data-action="finance.document-page.save-as-template" open onOpenChange={(v) => !v && onClose()} title="Save as template" description="Lines, prices, introduction and terms are kept. The client is not." footer={<><Button data-action="finance.document-page.cancel" onClick={onClose}>Cancel</Button><Button data-action="finance.document-page.save-template" variant="primary" disabled={!name.trim()} loading={save.isPending} onClick={go}>Save template</Button></>}><form onSubmit={(e) => { e.preventDefault(); go() }}><FormField label="Name" error={save.error?.message}>{(p) => <Input data-action="finance.document-page.name" {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</FormField></form></Dialog>
}
const FILES = [['pdf', 'PDF'], ['docx', 'Word file'], ['html', 'Web page']] as const
/** The document as the client gets it, and the choice of its design while it is still a draft. */
function Look({ d, onClose }: { d: Row; onClose: () => void }) {
  const draft = editable(d.status), designs = useList('document_designs', { limit: 100, sort: 'created_at' }), save = useSave('documents'), [pick, setPick] = useState<string | null>(d.design_id ?? null), fin = useFinance()
  return <Drawer data-action="finance.document-page.look" open onOpenChange={(o) => !o && onClose()} title="What the client gets" width="w-[min(900px,100vw)]"><div className="grid gap-4 p-4">
    <div className="flex flex-wrap items-end gap-2"><FormField label="Design" className="w-64" hint={draft ? undefined : 'Fixed when it was sent'}>{(p) => <Select data-action="finance.document-page.design" {...p} disabled={!draft || !fin.edit} value={pick} placeholder="Your default" clearable options={(designs.data?.data ?? []).map((x) => ({ value: x.id, label: x.name }))} onChange={(v) => { setPick(v); save.mutate({ id: d.id, design_id: v }, { onError: () => setPick(d.design_id ?? null) }) }} />}</FormField>{fin.edit && <Link data-action="finance.document-page.edit-design" href={pick ? `/designs/${pick}` : '/invoices?tab=designs'} className={buttonClass({ variant: 'ghost' })}>{pick ? 'Change this design' : 'See all designs'}</Link>}</div>
    <div className="rounded-lg bg-sunken p-3 sm:p-5"><PaperPreview label="What the client gets" path={`/documents/${d.id}/file${pick && draft ? `?design_id=${pick}` : ''}`} /></div></div></Drawer>
}
function Editor({ full }: { full: Full }) {
  const [look, setLook] = useState(false)
  const d = full.document, id = d.id as string, info = kindInfo(d.kind); const router = useRouter(); const me = useMe().data; const can = useCan(); const fin = useFinance(); const manages = useManages(); const draft = editable(d.status) && fin.edit; const base = full.org.base_currency ?? me?.org.base_currency ?? 'USD'
  const ed = useLines(id, full, draft); const cat = useCatalog({ company: d.company_id, currency: d.currency, base, fx: Number(d.fx_rate ?? 1), purchase: !!info.purchase, enabled: draft }); const [showCosts, setShowCosts] = useStored('ks-doc-costs', true); const costs = fin.see && !info.purchase && showCosts
  const qc = useQueryClient(); const save = useSave('documents'); const act = useDocAction(id); const del = useRemove('documents'); const dup = useAction(() => api.post<Row>(`/documents/${id}/duplicate`, {}), ['documents']); const sign = useAction(() => api.post<{ agreement: Row }>(`/agreements/from-document/${id}`), ['agreements']); const [dialog, setDialog] = useState<DialogKey | null>(null); const [ask, setAsk] = useState(false); const [tpl, setTpl] = useState(false); const [repeat, setRepeat] = useState(false); const [tab, setTab] = useState('discussion'); const [disc, setDisc] = useState<number | null>(null)
  const discount = disc ?? Number(d.discount_pct ?? 0); const t = useMemo(() => totals(ed.lines, discount), [ed.lines, discount]); const mine = full.approvals.some((a) => a.approver_id === me?.user.id && a.status === 'pending')
  const settled = ed.state === 'saved' && disc === null; const shown = settled ? { ...t, subtotal: Number(d.subtotal), total: Number(d.total), ...(d.cost_total !== undefined && { cost_total: Number(d.cost_total), margin: Number(d.subtotal) - Number(d.cost_total), margin_pct: Number(d.subtotal) ? ((Number(d.subtotal) - Number(d.cost_total)) / Number(d.subtotal)) * 100 : null }) } : t
  const steps = nextActions({ kind: d.kind, status: d.status, numbered: !!d.number, balance: Number(d.balance ?? 0), paid: Number(d.paid_total ?? 0), hasProject: !!d.project_id, canWrite: fin.edit, canProject: can('projects', true), canApprove: mine || (!full.approvals.some((a) => a.status === 'pending') && manages), hasLines: toPayload(ed.lines).length > 0, derived: full.derived.some((x) => x.status !== 'void'), needsApproval: !!full.approval?.needed })
  /** Every action works on what is stored, so pending edits are written first. */
  const ready = async () => { if (await ed.flush()) return true; toast.error(ed.problem?.message ?? 'Fix the highlighted line first'); return false }
  const download = async (format: string) => { if (await ready()) await saveFile(`/documents/${id}/file?download=1&format=${format}`).catch((e: Error) => { toast.error(e.message) }) }
  const print = async () => { const w = window.open('', '_blank'); if (await ready()) { if (w) w.location.href = `/documents/${id}/print`; else router.push(`/documents/${id}/print`) } else w?.close() }
  const run = async (a: ActionKey) => {
    if (a === 'delete') return setAsk(true); if (!(await ready())) return
    if (a === 'duplicate') dup.mutate(undefined, { onSuccess: (r) => router.push(`/documents/${r.id}`) }); else if (a === 'mark-received') act.mutate({ path: 'mark-received' }); else if (a === 'reopen' || a === 'close') save.mutate({ id, status: a === 'close' ? 'closed' : 'draft' })
    else if (a === 'send' && !d.company_id) toast.error(`Choose a ${info.purchase ? 'supplier' : 'client'} first`); else setDialog(a)
  }
  const main: ActionKey[] = steps.filter((s) => s !== 'duplicate' && s !== 'delete' && s !== 'void').slice(0, 2); const rest: ActionKey[] = steps.filter((s) => !main.includes(s)); const danger: ActionKey[] = rest.filter((s) => s === 'void' || s === 'delete')
  const more: MenuItem[] = [...rest.filter((s) => !danger.includes(s)).map((s) => ({ act: 'finance.document-page.option', label: label(s, d), onSelect: () => void run(s) })), ['quote', 'order', 'contract'].includes(d.kind) && !['accepted', 'closed', 'void', 'pending_approval'].includes(d.status) && can('agreements', true) && { act: 'finance.document-page.get-it-signed', label: 'Get it signed', onSelect: () => void ready().then((ok) => ok && sign.mutate(undefined, { onSuccess: (r) => router.push(`/agreements/${r.agreement.id}`) })) }, { act: 'finance.document-page.editor.save-as-template', label: 'Save as template', onSelect: () => setTpl(true) }, ['invoice', 'bill', 'quote', 'order', 'purchase_order'].includes(d.kind) && { act: 'finance.document-page.repeat-on-a-schedule', label: 'Repeat on a schedule', onSelect: () => void ready().then((ok) => ok && setRepeat(true)) }, fin.see && !info.purchase && { act: 'finance.document-page.show-cost-and-margin', label: 'Show cost and margin', checked: showCosts, onSelect: () => setShowCosts(!showCosts) }, danger.length > 0 && 'separator', ...danger.map((s) => ({ act: 'finance.document-page.editor.option', label: label(s, d), danger: true, onSelect: () => void run(s) }))]
  const fixed = draft ? [] : ['title', 'company_id', 'contact_id', 'project_id', 'issue_date', 'currency', 'reference', 'fx_rate', 'intro', 'terms', 'number', ...(d.status === 'void' ? ['due_date', 'owner_id', 'deal_id'] : [])]
  const fields: (string | [string, string])[] = ['title', ['company_id', info.purchase ? 'Supplier' : 'Client'], 'contact_id', 'project_id', ['issue_date', 'Date'], ...(info.due ? [['due_date', info.due] as [string, string]] : []), 'currency', ...(d.currency !== base ? [['fx_rate', `Rate to ${base}`] as [string, string]] : []), ...(d.kind === 'bill' ? [['number', 'Supplier’s invoice number'] as [string, string]] : []), 'reference', ['owner_id', 'Owner'], ...(info.purchase ? [] : ['deal_id'])]
  const ofCompany = d.company_id ? { field: 'company_id', op: 'eq' as const, value: d.company_id } : undefined
  const asking = d.status === 'pending_approval' || !!full.approval?.needed // while it holds things up, it stands on top
  return <PageFrame title={<span className="flex min-w-0 items-center gap-2.5"><span className="truncate">{docName(d)}</span><StatusPill status={d.status} /></span>} icon={ReceiptText} crumbs={[info.list]} actions={<>{draft && <Saved state={ed.state} retry={() => void ed.flush()} />}<Button data-action="finance.document-page.preview" icon={Eye} onClick={async () => { if (await ready()) setLook(true) }}>Preview</Button><Menu align="end" trigger={<Button data-action="finance.document-page.download" variant="ghost" size="icon" aria-label="Download"><Download /></Button>} items={[...FILES.map(([format, name]) => ({ act: 'finance.document-page.download-as', label: name, onSelect: () => void download(format) })), 'separator', { act: 'finance.document-page.print-or-save-as-pdf', label: 'Print', onSelect: () => void print() }]} />{fin.edit && <IconButton data-action="finance.document-page.share-link" label="Share link" icon={Share2} onClick={async () => { if (await ready()) setDialog('share') }} />}{main.slice(1).map((s) => <Button data-action="finance.document-page.run" key={s} data-item={s} size="md" onClick={() => void run(s)}>{label(s, d)}</Button>)}{main[0] && <Button data-action="finance.document-page.editor.run" size="md" variant="primary" loading={act.isPending || save.isPending} onClick={() => void run(main[0]!)}>{label(main[0], d)}</Button>}{fin.edit && <Menu align="end" trigger={<Button data-action="finance.document-page.more-actions" variant="ghost" size="icon" aria-label="More actions"><MoreHorizontal /></Button>} items={more} />}</>}>
    <div className="mb-4"><Progress kind={d.kind} status={d.status} /></div>
    <Checks doc={d} checks={full.checks ?? []} canEdit={fin.edit} />{asking && <div className="mb-6"><Approvals full={full} /></div>}
    <div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_300px]"><div className="grid min-w-0 content-start gap-6">
      <div className="card p-4"><InlineFields resource="documents" row={d} fields={fields} readOnly={fixed} className="sm:grid-cols-3 lg:grid-cols-4" filters={{ contact_id: ofCompany, project_id: info.purchase ? undefined : ofCompany, deal_id: ofCompany, company_id: info.purchase ? { field: 'kind', op: 'in', value: ['supplier', 'partner'] } : undefined }} /></div>
      {(draft || d.intro) && <InlineFields resource="documents" row={d} fields={[['intro', 'Introduction']]} readOnly={!draft} />}
      {fin.see && ['quote', 'order', 'contract'].includes(d.kind) && <HoursGrid full={full} flush={ed.flush} costs={costs} />}
      <section aria-label="Lines" className="min-w-0">{ed.problem && <p role="alert" className="mb-2 rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{ed.problem.message}{ed.problem.index !== undefined && ` (line ${ed.problem.index + 1})`}</p>}
        {draft ? <LineGrid lines={ed.lines} change={ed.change} totals={t} catalog={cat.catalog} taxes={cat.taxes} currency={d.currency} purchase={!!info.purchase} costs={costs} projectId={d.project_id} badLine={ed.problem?.index} onPick={cat.pick} /> : <LineView lines={full.lines} currency={d.currency} costs={costs} />}
        <div className="mt-4"><TotalsBlock t={shown} doc={d} discount={draft ? <span className="flex w-20 items-center gap-1 rounded-md border border-line-strong bg-surface pr-2" onBlur={() => { if (disc !== null && disc !== Number(d.discount_pct)) save.mutate({ id, discount_pct: disc }, { onSettled: () => { void qc.invalidateQueries({ queryKey: ['documents'] }).then(() => setDisc(null)) } }); else setDisc(null) }}><NumCell label="Document discount, percent" value={discount} max={100} blankZero className="h-7" onChange={setDisc} />%</span> : undefined} /></div></section>
      {(draft || d.terms) && <InlineFields resource="documents" row={d} fields={[['terms', 'Terms and notes']]} readOnly={!draft} />}
      <Tabs data-action="finance.document-page.tabs" value={tab} onChange={setTab} tabs={[{ value: 'discussion', label: 'Discussion' }, { value: 'files', label: 'Files' }, { value: 'history', label: 'History' }, { value: 'links', label: 'Connections' }]}><div className="pt-4"><TabPanel value="discussion"><UpdatesThread objectType="document" objectId={id} /></TabPanel><TabPanel value="files"><FilesPanel type="document" id={id} canWrite={fin.edit} /></TabPanel><TabPanel value="history"><EventFeed type="document" id={id} /></TabPanel><TabPanel value="links"><Connections type="document" id={id} /></TabPanel></div></Tabs></div>
      <aside className="grid content-start gap-6" aria-label="Summary">{d.accepted_by_name && <Section title={d.status === 'declined' ? 'Declined' : 'Accepted'}><p className="text-sm text-ink-2">By {d.accepted_by_name}</p></Section>}{costs && <MarginPanel t={shown} currency={d.currency} />}{!asking && <Approvals full={full} />}{['invoice', 'prepayment_invoice', 'credit_note'].includes(d.kind) && <OrderPick doc={d} current={full.client_order} canEdit={fin.edit} />}<Payments full={full} canEdit={fin.edit} />{hasEInvoice(d.kind) && d.company_id && d.status !== 'void' && <EInvoiceCard key={String(full.company?.e_invoice)} doc={d} canEdit={fin.edit} wanted={!!full.company?.e_invoice} />}<Lineage full={full} /></aside></div>
    {dialog && <DocDialog which={dialog} full={full} onClose={() => setDialog(null)} />}{look && <Look d={d} onClose={() => setLook(false)} />}{tpl && <SaveTemplate full={full} lines={toPayload(ed.lines).map(({ id: _i, phase_id: _p, ...l }) => l)} onClose={() => setTpl(false)} />}
    <RecurringDialog open={repeat} onOpenChange={setRepeat} source={d} />
    <Confirm data-action="finance.document-page.delete-this" open={ask} onOpenChange={setAsk} title={`Delete this ${info.one}?`} body="It moves to the trash and can be restored." action={label('delete', d)} loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => router.push(info.list.href) })} /></PageFrame>
}
export function DocumentPage({ id }: { id: string }) {
  const q = useFull(id); if (q.error && !q.data) return <PageFrame title="Document"><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>
  if (!q.data) return <PageFrame title={<span className="sr-only">Loading document</span>}><Rows n={8} /></PageFrame>
  return <Editor key={id} full={q.data} />
}
