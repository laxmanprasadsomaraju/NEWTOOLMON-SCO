'use client'
import { useMutation, useQuery } from '@tanstack/react-query'
import { LinkIcon, MailCheck } from 'lucide-react'
import { useState } from 'react'
import { api, ApiError } from '@/lib/api'
import { FormField, Input, Skeleton, Textarea } from '@/components/ui'
import { Alert, Big, Note, Shell, useWords, WordsProvider, type Org } from './words'

type Form = { org: Org; title: string; description?: string | null; values: { key: string; label: string; kind?: string; required?: boolean }[]; recipient: { role_key: string; name: string } }
/** A form anyone with the link can start. What they sign goes to the address they give, so it can only be theirs. */
export function FormPage({ token }: { token: string }) { return <WordsProvider><Body token={token} /></WordsProvider> }
function Body({ token }: { token: string }) {
  const { t, problem } = useWords(), [v, setV] = useState<Record<string, string>>({}), [who, setWho] = useState({ name: '', email: '' }), [tried, setTried] = useState(false), q = useQuery({ queryKey: ['agreement-form', token], queryFn: () => api.get<Form>(`/public/agreement-forms/${token}`), retry: false, meta: { quiet: true } })
  const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post<{ sent_to: string }>(`/public/agreement-forms/${token}`, { name: who.name.trim(), email: who.email.trim(), values: v }) }), f = q.data
  if (q.error) return <Shell><Note icon={LinkIcon} tone="warn" title={t(q.error instanceof ApiError && q.error.status === 404 ? 'gone_title' : 'err_generic')}><p className="text-ink-2">{t('gone_text')}</p></Note></Shell>
  if (!f) return <Shell><main className="mx-auto w-full max-w-xl p-4" role="status" aria-label={t('loading')}><Skeleton className="h-72" /></main></Shell>
  if (go.data) return <Shell org={f.org}><Note icon={MailCheck} tone="ok" title={t('form_sent_title')}><p role="status">{t('form_sent', { to: go.data.sent_to })}</p></Note></Shell>
  const bad: Record<string, string | undefined> = { name: who.name.trim() ? undefined : t('err_required'), email: /^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(who.email.trim()) ? undefined : t('err_email'), ...Object.fromEntries(f.values.map((x) => [x.key, x.required && !v[x.key]?.trim() ? t('err_required') : undefined])) }, err = (k: string) => (tried ? bad[k] : undefined)
  return <Shell org={f.org}><Note title={f.title}>{f.description && <p className="whitespace-pre-line text-ink-2">{f.description}</p>}<p className="text-sm text-ink-2">{t('form_text')}</p>
    <form noValidate className="mt-2 grid gap-4" onSubmit={(e) => { e.preventDefault(); setTried(true); if (Object.values(bad).some(Boolean)) { setTimeout(() => document.querySelector<HTMLElement>('[aria-invalid=true]')?.focus()); return } if (!go.isPending) go.mutate() }}>
      <FormField label={t('name')} required error={err('name')}>{(p) => <Input data-action="sign.form-page.name" {...p} className="h-11 text-base" autoComplete="name" maxLength={200} value={who.name} onChange={(e) => setWho({ ...who, name: e.target.value })} />}</FormField><FormField label={t('email')} required error={err('email')}>{(p) => <Input data-action="sign.form-page.email" {...p} className="h-11 text-base" type="email" autoComplete="email" value={who.email} onChange={(e) => setWho({ ...who, email: e.target.value })} />}</FormField>
      {f.values.map((x) => <FormField key={x.key} data-item={x.key} label={x.label} required={x.required} error={err(x.key)}>{(p) => <Textarea data-action="sign.form-page.set-v" {...p} rows={2} className="text-base" maxLength={5000} value={v[x.key] ?? ''} onChange={(e) => setV({ ...v, [x.key]: e.target.value })} />}</FormField>)}
      {go.error && <Alert>{problem(go.error)}</Alert>}<div><Big type="submit" variant="primary" loading={go.isPending}>{t('form_go')}</Big></div></form></Note></Shell>
}
