'use client'
import { useQuery } from '@tanstack/react-query'
import { FileUp, Landmark, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, type Row } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago, money, shortDate } from '@/lib/format'
import { Button, Confirm, Empty, ErrorState, IconButton, PageFrame, Select, Switch, TabPanel, Tabs } from '@/components/ui'
import { RecordDialog, RecordTable } from '@/components/records'
import { Gate, Rows, Section, useFinance, useParam } from '@/components/business'
import { Lines } from './bank-lines'
import { Upload, type Account } from './bank-upload'
import { PayRuns } from './pay-runs'

export const useAccounts = (enabled = true) => useQuery({ queryKey: ['bank', 'accounts'], enabled, queryFn: () => api.get<{ data: Account[] }>('/bank/accounts').then((r) => r.data) })
const FIELDS = ['name', 'iban', 'bic', 'holder', 'currency', 'is_default', 'active', 'note']

function Statements({ onOpen }: { onOpen: (id: string) => void }) {
  const q = useQuery({ queryKey: ['bank', 'imports'], queryFn: () => api.get<{ data: Row[] }>('/bank/imports') }), edit = useFinance().edit, [ask, setAsk] = useState<Row | null>(null), del = useAction((id: string) => api.del(`/bank/imports/${id}`), ['bank'])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Rows />; if (!q.data.data.length) return <Empty icon={Landmark} title="No statements yet" />
  return <><ul className="card divide-y divide-line">{q.data.data.map((r) => <li key={r.id} data-item={r.id} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2.5 text-sm"><div className="min-w-0 flex-1 basis-52"><button data-action="finance.bank-page.open-statement" type="button" className="max-w-full truncate font-medium hover:underline" onClick={() => onOpen(r.id)}>{r.file_name || 'Statement'}</button><p className="text-xs text-ink-3">{r.account} · {shortDate(r.from)} to {shortDate(r.to)} · {r.by}, {ago(r.created_at)}</p></div><p className="w-44 text-xs text-ink-2">{r.taken} taken in{r.known > 0 && `, ${r.known} left out`}<span className="block">{r.open ? `${r.open} still open` : 'All done'}</span></p><p className="w-28 text-right tabular-nums">{r.closing !== null && money(r.closing, r.currency)}</p>{edit && <IconButton data-action="finance.bank-page.remove-statement" label={r.booked ? 'Undo its bookings first' : 'Remove'} disabled={r.booked > 0} icon={Trash2} onClick={() => setAsk(r)} />}</li>)}</ul>
    <Confirm data-action="finance.bank-page.remove-dialog" open={!!ask} onOpenChange={() => setAsk(null)} title="Remove this statement?" body="Its lines go with it. You can take the file in again." action="Remove" loading={del.isPending} onConfirm={() => del.mutate(ask!.id, { onSuccess: () => setAsk(null) })} /></>
}
function Accounts() {
  const s = useQuery({ queryKey: ['bank', 'settings'], queryFn: () => api.get<{ second_approver: boolean; can_change: boolean }>('/bank/settings') }), set = useAction((second_approver: boolean) => api.put('/bank/settings', { second_approver }), ['bank', 'payment-runs'])
  return <div className="grid gap-8"><Section title="Your bank accounts"><RecordTable resource="bank_accounts" formFields={FIELDS} columns={['name', 'iban', 'currency', { key: 'is_default', label: 'Used first' }, 'active']} empty={{ title: 'No account yet' }} /></Section>
    <Section title="Saved texts"><p className="mb-3 text-sm text-ink-2">What a text on a statement means, saved by one of you. It only makes a proposal: every line is still confirmed by a person.</p><RecordTable resource="bank_rules" columns={['contains', 'direction', { key: 'company_id', label: 'Company' }, 'category', { key: 'project_id', label: 'Project' }]} empty={{ title: 'No saved texts', body: 'Tick “Remember this text” when you book a line.' }} /></Section>
    {s.data && <Section title="Approval of payments"><div className="card flex items-center gap-4 px-4 py-3"><div className="flex-1 text-sm"><p className="font-medium">A second person approves payment runs</p><p className="text-ink-2">Whoever prepares a run can’t approve it.{!s.data.can_change && ' An admin can change this.'}</p></div><Switch data-action="finance.bank-page.second-approver" label="A second person approves payment runs" checked={s.data.second_approver} disabled={!s.data.can_change || set.isPending} onChange={(x) => set.mutate(x)} /></div></Section>}</div>
}
function Bank() {
  const [tab, setTab] = useParam('tab', 'lines'), [at, setAt] = useParam('account'), [imp, setImp] = useParam('statement'), q = useAccounts(), edit = useFinance().edit, [up, setUp] = useState<File | true | null>(null), [add, setAdd] = useState(false), accounts = q.data, open = accounts?.reduce((s, a) => s + (at && a.id !== at ? 0 : a.open), 0), cur = accounts?.find((a) => a.id === at) ?? (accounts?.length === 1 ? accounts[0] : undefined)
  const go = (t: string) => setTab(t === 'lines' ? null : t), fresh = accounts?.every((a) => !a.last_line)
  return <PageFrame title="Bank" icon={Landmark} actions={edit && !!accounts?.length && <Button data-action="finance.bank-page.upload" variant="primary" icon={FileUp} onClick={() => setUp(true)}>Upload statement</Button>}>
    <div onDragOver={(e) => { if (edit && accounts?.length && e.dataTransfer.types.includes('Files')) e.preventDefault() }} onDrop={(e) => { const f = e.dataTransfer.files[0]; if (f && edit && accounts?.length && !up) { e.preventDefault(); setUp(f) } }} className="min-h-full">
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !accounts ? <Rows n={8} /> : <Tabs data-action="finance.bank-page.tabs" value={tab} onChange={go} tabs={[{ value: 'lines', label: 'To match', count: open }, { value: 'pay', label: 'To pay' }, { value: 'statements', label: 'Statements' }, { value: 'accounts', label: 'Accounts' }]}><div className="pt-5">
      <TabPanel value="lines">{!accounts.length ? <Empty icon={Landmark} title="Add your bank account" body="Then upload its statement. Keystead finds the invoices and bills each line pays for, and you confirm." action={edit && <Button data-action="finance.bank-page.add-account" variant="primary" onClick={() => setAdd(true)}>Add bank account</Button>} /> : fresh && !accounts.some((a) => a.open) ? <Empty icon={FileUp} title="Upload your first statement" body="Download it from your bank as CSV, camt.053, MT940 or OFX. You see what is in it before anything is taken in." action={edit && <Button data-action="finance.bank-page.first-upload" variant="primary" icon={FileUp} onClick={() => setUp(true)}>Upload statement</Button>} /> : <>
        <div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">{accounts.length > 1 && <Select data-action="finance.bank-page.account" aria-label="Account" className="h-7.5 w-48" clearable placeholder="All accounts" value={at || null} onChange={setAt} options={accounts.map((a) => ({ value: a.id, label: a.name, hint: a.open ? `${a.open} open` : '' }))} />}{cur?.balance && <p className="text-ink-2">Balance <span className="font-medium text-ink tabular-nums">{money(cur.balance, cur.currency)}</span> on {shortDate(cur.balance_on)}</p>}</div><Lines account={at} importId={imp} clearImport={() => setImp(null)} /></>}</TabPanel>
      <TabPanel value="pay"><PayRuns accounts={accounts} /></TabPanel><TabPanel value="statements"><Statements onOpen={(id) => { setImp(id); setTimeout(() => go('lines')) }} /></TabPanel><TabPanel value="accounts"><Accounts /></TabPanel></div></Tabs>}</div>
    {up && accounts && <Upload accounts={accounts} account={at} first={up === true ? null : up} onClose={() => setUp(null)} onDone={(_, n) => { setUp(null); go('lines'); toast.success(`${n} ${n === 1 ? 'line' : 'lines'} taken in`, { description: 'Confirm what they pay for.' }) }} />}
    <RecordDialog resource="bank_accounts" open={add} onOpenChange={setAdd} fields={['name', 'iban', 'currency', 'holder', 'bic']} defaults={{ is_default: true, active: true }} title="Add bank account" onSaved={() => { q.refetch(); setUp(true) }} /></PageFrame>
}
export function BankPage() { return <Gate module="finance" title="Bank"><Bank /></Gate> }
