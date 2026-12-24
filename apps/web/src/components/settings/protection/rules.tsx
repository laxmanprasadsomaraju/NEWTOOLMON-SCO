'use client'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction, type Me } from '@/lib/data'
import { fieldError } from '@/components/auth/parts'
import { Button, FormField, Input, Select, Switch, Textarea } from '@/components/ui'
import { Panel, Setting } from '../parts'
import type { Overview, Policy, Who } from '.'

const WHO: { value: Who; label: string }[] = [{ value: 'anyone', label: 'Anyone who can today' }, { value: 'admins', label: 'Owners and admins' }, { value: 'nobody', label: 'Nobody' }]
const HOURS = [['', 'Up to 30 days'], ['8', 'After 8 hours'], ['12', 'After 12 hours'], ['24', 'After a day'], ['168', 'After a week'], ['336', 'After two weeks']], IDLE = [['', 'Never early'], ['15', 'After 15 minutes'], ['30', 'After 30 minutes'], ['60', 'After an hour'], ['240', 'After 4 hours'], ['1440', 'After a day'], ['10080', 'After a week']], LIFE = [['', 'As long as people like'], ['30', '30 days'], ['90', '90 days'], ['180', '180 days'], ['365', 'A year']], LENGTH = ['10', '12', '14', '16', '20'].map((n) => [n, `At least ${n} characters`])
/** The usual choices, plus whatever was set through the API. */
const options = (l: string[][], v: number | null) => { const o = l.map(([value, label]) => ({ value: value || 'none', label: label! })); return v === null || o.some((x) => x.value === String(v)) ? o : [...o, { value: String(v), label: String(v) }] }
export const useRules = () => useAction((b: Partial<Policy>) => api.patch<{ policy: Policy; log_secret: string | null }>('/org/security', b), ['protection', 'me'])

export function Rules({ v, me }: { v: Overview; me: Me }) {
  const p = v.policy, off = !v.can_change, set = useRules(), two = useAction((require_2fa: boolean) => api.patch('/org', { require_2fa }), ['me', 'protection']), own = me.user.totp_enabled || !!me.user.has_passkey
  const pick = (k: 'password_min' | 'session_hours' | 'idle_minutes' | 'token_max_days', l: string[][], label: string, action: string) => <Select data-action={action} aria-label={label} className="w-52" disabled={off} value={String(p[k] ?? 'none')} options={options(l, p[k])} onChange={(x) => x && set.mutate({ [k]: x === 'none' ? null : Number(x) })} />
  const may = (k: 'tokens' | 'links' | 'guests' | 'exports', label: string, action: string) => <Select data-action={action} aria-label={label} className="w-52" disabled={off} value={p[k]} options={WHO} onChange={(x) => x && set.mutate({ [k]: x as Who })} />
  return <><Panel title="Signing in"><Setting label="Require two-factor authentication" hint={own || me.org.require_2fa ? 'An authenticator app or a passkey. People without one are asked to set it up before they can work here.' : 'Turn it on for yourself first, so you are not locked out.'}><Switch data-action="settings.protection.rules.require-two-factor" label="Require two-factor authentication" checked={me.org.require_2fa} disabled={two.isPending || (!me.org.require_2fa && !own)} onChange={(x) => two.mutate(x)} /></Setting>
      <Setting label="Password length" hint="Applies the next time somebody chooses a password. Common passwords are always refused.">{pick('password_min', LENGTH, 'Password length', 'settings.protection.rules.password-length')}</Setting>
      <Setting label="Sign people out" hint="Counted from when they signed in.">{pick('session_hours', HOURS, 'Sign people out', 'settings.protection.rules.session-length')}</Setting>
      <Setting label="Sign out when nothing happens" hint="A page left open doesn't count as using it.">{pick('idle_minutes', IDLE, 'Sign out when nothing happens', 'settings.protection.rules.idle-time')}</Setting></Panel>
    <Ranges key={p.ip_ranges.join()} v={v} />
    <Panel title="What people may hand out" body="Rules for what can carry data out of here. They limit what is made from now on; what exists is under Open access.">
      <Setting label="Access tokens" hint="Let scripts and AI tools act as the person who made them.">{may('tokens', 'Who may make access tokens', 'settings.protection.rules.tokens')}</Setting>
      <Setting label="Longest life of a token" hint="Tokens older than this stop working, those made before the rule included.">{pick('token_max_days', LIFE, 'Longest life of a token', 'settings.protection.rules.token-life')}</Setting>
      <Setting label="Public links" hint="Boards, documents and rooms anyone with the address can open.">{may('links', 'Who may make public links', 'settings.protection.rules.links')}</Setting>
      <Setting label="Guests" hint="Inviting people from outside.">{may('guests', 'Who may invite guests', 'settings.protection.rules.guests')}</Setting>
      <Setting label="Exports" hint="Downloading lists as files, and the export of everything.">{may('exports', 'Who may export', 'settings.protection.rules.exports')}</Setting></Panel></>
}
function Ranges({ v }: { v: Overview }) {
  const [text, setText] = useState(v.policy.ip_ranges.join('\n')), save = useAction((ip_ranges: string[]) => api.patch('/org/security', { ip_ranges }), ['protection'], true), list = text.split(/[\s,;]+/).filter(Boolean), dirty = list.join() !== v.policy.ip_ranges.join()
  return <Panel title="Allowed networks" body="Only let people in from these addresses, on the web, with access tokens and through AI tools. Leave it empty to allow every network. Guests are not affected.">
    {!v.knows_addresses ? <p className="text-sm text-warn">This server can&apos;t tell where visitors come from, so this can&apos;t be used yet. Whoever runs it needs to set PROXY_SECRET.</p> : <form className="grid max-w-md gap-3" onSubmit={(e) => { e.preventDefault(); save.mutate(list) }}>
      <FormField label="Addresses and ranges" hint={<>One on each line, such as 203.0.113.0/24. You are at <span className="font-mono text-xs">{v.your_ip}</span>, which has to be among them.</>} error={fieldError(save.error, 'ip_ranges') ?? save.error?.message}>{(p) => <Textarea data-action="settings.protection.rules.networks" {...p} readOnly={!v.can_change} spellCheck={false} className="font-mono text-sm" value={text} onChange={(e) => setText(e.target.value)} />}</FormField>
      {v.can_change && <div className="flex flex-wrap gap-2"><Button data-action="settings.protection.rules.save-networks" type="submit" variant="primary" disabled={!dirty} loading={save.isPending}>Save networks</Button>{!list.includes(v.your_ip) && <Button data-action="settings.protection.rules.add-my-address" onClick={() => setText([...list, v.your_ip].join('\n'))}>Add my address</Button>}</div>}</form>}</Panel>
}
export function LogRules({ v }: { v: Overview }) {
  const p = v.policy, [url, setUrl] = useState(p.log_url ?? ''), [secret, setSecret] = useState<string | null>(null), set = useRules(), save = useAction((log_url: string | null) => api.patch<{ log_secret: string | null }>('/org/security', { log_url }), ['protection'], true)
  return <Panel title="Keeping and copying it"><Setting label="Keep entries for" hint="Older ones are removed, and the log says how many."><Select data-action="settings.protection.log.keep" aria-label="Keep entries for" className="w-52" disabled={!v.can_change} value={String(p.log_keep_days ?? 'none')} options={options([['', 'Always'], ['90', '90 days'], ['365', 'A year'], ['730', 'Two years'], ['2555', 'Seven years']], p.log_keep_days)} onChange={(x) => x && set.mutate({ log_keep_days: x === 'none' ? null : Number(x) })} /></Setting>
    <form className="mt-2 grid max-w-md gap-3" onSubmit={(e) => { e.preventDefault(); save.mutate(url.trim() || null, { onSuccess: (r) => setSecret(r.log_secret) }) }}><FormField label="Send a copy to" hint="An https address of your log or monitoring system. New entries arrive within seconds, signed." error={fieldError(save.error, 'log_url') ?? save.error?.message}>{(f) => <Input data-action="settings.protection.log.copy-to" {...f} type="url" readOnly={!v.can_change} placeholder="https://logs.example.com/keystead" value={url} onChange={(e) => setUrl(e.target.value)} />}</FormField>
      {v.counts.log?.error && p.log_url && <p role="alert" className="text-sm text-danger">The last delivery failed: {v.counts.log.error}. It is tried again.</p>}{secret && <div role="status" className="rounded-md bg-sunken p-3 text-sm"><p className="mb-1">Shown once. Check the <span className="font-mono text-xs">x-keystead-signature</span> of each delivery with it:</p><p className="font-mono text-xs break-all select-all" data-value="secret">{secret}</p></div>}
      {v.can_change && <div><Button data-action="settings.protection.log.save-copy" type="submit" disabled={url.trim() === (p.log_url ?? '')} loading={save.isPending}>Save</Button></div>}</form></Panel>
}
