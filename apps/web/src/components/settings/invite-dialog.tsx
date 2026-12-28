'use client'
import { Copy } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { MultiSelect } from '@/components/filter-builder'
import { useBundles } from './bundles'
import { Button, Dialog, FormField, Input, Select, Textarea } from '@/components/ui'

export const ROLES = [
  { value: 'admin', label: 'Admin', hint: 'Everything, including settings and people' }, { value: 'manager', label: 'Manager', hint: 'All work and business areas, plus approvals' }, { value: 'member', label: 'Member', hint: 'Work, contacts, deals and their own time' },
  { value: 'viewer', label: 'Viewer', hint: 'Reads boards, contacts and projects' }, { value: 'custom', label: 'Bundles only', hint: 'Nothing except what their bundles give' }, { value: 'guest', label: 'Guest', hint: 'Only what is shared with them' },
]
export async function copy(text: string, what = 'Copied') { try { await navigator.clipboard.writeText(text); toast.success(what) } catch { toast.error("Your browser didn't allow copying. Select the text and copy it yourself.") } }
export function CopyField({ value, label }: { value: string; label: string }) { return <div className="flex gap-2"><Input data-action="settings.invite-dialog.value" readOnly aria-label={label} value={value} onFocus={(e) => e.target.select()} className="font-mono text-xs" /><Button data-action="settings.invite-dialog.copy" size="md" icon={Copy} onClick={() => copy(value)}>Copy</Button></div> }
/** Invites several addresses at once and shows each link, because email delivery may not be set up yet. */
export function InviteDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (v: boolean) => void }) {
  const me = useMe().data; const [text, setText] = useState(''), [role, setRole] = useState('member'), [given, setGiven] = useState<string[]>([]), bundles = useBundles(open).data ?? [], [sent, setSent] = useState<{ email: string; url?: string; error?: string }[]>([])
  const emails = [...new Set(text.split(/[\s,;]+/).map((e) => e.trim().toLowerCase()).filter(Boolean))], bad = emails.filter((e) => !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(e))
  const go = useAction(async () => { const out: typeof sent = []; for (const email of emails) { try { out.push({ email, url: (await api.post<{ url: string }>('/org/invites', { email, role, bundle_ids: given })).url }) } catch (e) { out.push({ email, error: e instanceof Error ? e.message : 'Failed' }) } } return out }, ['invites'], true)
  const close = (v: boolean) => { if (!v) { setText(''); setSent([]); go.reset() } onOpenChange(v) }; const submit = () => go.mutate(undefined, { onSuccess: (r) => { setSent(r); setText(r.filter((x) => x.error).map((x) => x.email).join('\n')) } })
  const abs = (u: string) => (u.startsWith('http') || typeof location === 'undefined' ? u : location.origin + u); const ok = sent.filter((s) => s.url), failed = sent.filter((s) => s.error)
  return <Dialog data-action="settings.invite-dialog.invite-people-to" open={open} onOpenChange={close} title={`Invite people to ${me?.org.name ?? 'your organisation'}`} footer={<><Button data-action="settings.invite-dialog.done" onClick={() => close(false)}>{ok.length ? 'Done' : 'Cancel'}</Button>{(!ok.length || failed.length > 0) && <Button data-action="settings.invite-dialog.send-invitations" variant="primary" loading={go.isPending} disabled={!emails.length || !!bad.length} onClick={submit}>{emails.length > 1 ? `Send ${emails.length} invitations` : 'Send invitation'}</Button>}</>}>
    <div className="grid gap-4">{ok.length > 0 && <div role="status" className="grid gap-2"><p className="text-sm text-ink-2">Invited. You can also share the links yourself; each works once and expires after 14 days.</p>{ok.map((s) => <div key={s.email}><p className="mb-1 text-sm font-medium">{s.email}</p><CopyField label={`Invitation link for ${s.email}`} value={abs(s.url!)} /></div>)}{me?.modules.some((x) => x.key === 'onboarding' && x.write) && <p className="text-sm"><Link data-action="settings.invite-dialog.onboarding" className="link" href={`/onboarding?invited=${ok.map((s) => encodeURIComponent(s.email)).join(',')}`} onClick={() => close(false)}>Prepare their first weeks</Link></p>}</div>}
      {failed.map((s) => <p key={s.email} role="alert" className="text-sm text-danger">{s.email}: {s.error}</p>)}
      {(!ok.length || failed.length > 0) && <><FormField label="Email addresses" hint="Separate several with commas or new lines" error={bad.length && /[\s,;]$/.test(text) ? `Check ${bad.join(', ')}` : undefined}>{(p) => <Textarea data-action="settings.invite-dialog.email-addresses" {...p} autoFocus value={text} onChange={(e) => setText(e.target.value)} placeholder="ana@example.com, ben@example.com" />}</FormField><FormField label="Role" hint={ROLES.find((r) => r.value === role)?.hint}>{(p) => <Select data-action="settings.invite-dialog.role" {...p} value={role} options={ROLES} onChange={(v) => v && setRole(v)} />}</FormField>{role !== 'admin' && bundles.length > 0 && <FormField label="Bundles" hint={role === 'custom' && !given.length ? 'Choose at least one, or they will see nothing' : 'Extra rights, and whose records they see'}>{(p) => <MultiSelect data-action="settings.invite-dialog.bundles" id={p.id} label="Bundles" placeholder="Choose bundles" value={given} onChange={setGiven} options={bundles.map((b) => ({ value: b.id, label: b.name }))} />}</FormField>}</>}</div></Dialog>
}
