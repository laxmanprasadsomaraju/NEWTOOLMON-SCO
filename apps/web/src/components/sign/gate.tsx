'use client'
import { useMutation } from '@tanstack/react-query'
import { KeyRound } from 'lucide-react'
import { useState } from 'react'
import { api, ApiError } from '@/lib/api'
import { FormField, Input } from '@/components/ui'
import type { Request } from './types'
import { Alert, Big, Note, useWords } from './words'

/** Whatever the sender asked for on top of the link: a code they agreed on, a code we send, or the person's own account. */
export function Gate({ token, r, onOpen, children }: { token: string; r: Request; onOpen: (r: Request) => void; children?: React.ReactNode }) {
  const { t, problem } = useWords(), [code, setCode] = useState(''), [password, setPassword] = useState(''), [left, setLeft] = useState(r.tries_left ?? 5), org = r.org.name, auth = r.recipient.auth, sends = auth === 'email_code' || auth === 'sms_code'
  const send = useMutation({ meta: { quiet: true }, mutationFn: () => api.post<{ sent_to: string }>(`/public/sign/${token}/send-code`) })
  const open = useMutation({ meta: { quiet: true }, mutationFn: () => api.post<Request>(`/public/sign/${token}/unlock`, auth === 'account' ? { password, ...(code.trim() && { code: code.trim() }) } : { code: code.replace(/\s/g, auth === 'access_code' ? ' ' : '').trim() }), onSuccess: onOpen, onError: (e) => { if (e instanceof ApiError && e.status === 422) setLeft((n) => Math.max(0, n - 1)) } })
  const e = open.error, wrong = e instanceof ApiError && e.status === 422 ? t(left > 0 ? 'code_wrong' : 'code_locked', { n: left, org }) : undefined, shut = left <= 0
  if (auth === 'account' && !r.recipient.signed_in_as) return <Note icon={KeyRound} title={t('account_title')}><p className="text-ink-2">{t('account_text')}</p><p className="text-ink-2">{t('account_other', { email: r.recipient.email })}</p><div><a data-action="sign.gate.open-login" href={`/login?next=${encodeURIComponent(`/sign/${token}`)}`} className="inline-flex h-11 items-center rounded-md bg-accent px-5 font-medium text-on-accent hover:bg-accent-hover">{t('sign_in')}</a></div>{children}</Note>
  return <Note icon={KeyRound} title={t(auth === 'account' ? 'account_title' : 'code_title')}><p className="text-ink-2">{r.agreement.title}</p>
    <p>{auth === 'access_code' ? t('code_access', { org }) : auth === 'account' ? t('account_text') : t(auth === 'sms_code' ? 'code_sms' : 'code_email', { to: send.data?.sent_to ?? r.recipient.email ?? '' })}</p>
    {shut ? <Alert>{t('code_locked', { org })}</Alert> : <form className="grid gap-4" onSubmit={(x) => { x.preventDefault(); if (!open.isPending) open.mutate() }}>
      {sends && <div className="flex flex-wrap items-center gap-3"><Big type="button" variant={send.data ? 'secondary' : 'primary'} loading={send.isPending} onClick={() => send.mutate()}>{t(send.data ? 'code_again' : 'code_send')}</Big>{send.data && <span role="status" className="text-sm text-ok">{t('code_sent')}</span>}</div>}{send.error && <Alert>{problem(send.error)}</Alert>}
      {auth === 'account' && <FormField label={t('password')} error={wrong}>{(p) => <Input data-action="sign.gate.password" {...p} type="password" autoComplete="current-password" autoFocus className="h-11 text-base" value={password} onChange={(x) => setPassword(x.target.value)} />}</FormField>}
      {(!sends || send.data) && <FormField label={t(auth === 'account' ? 'app_code' : 'code')} error={auth === 'account' ? undefined : wrong}>{(p) => <Input data-action="sign.gate.code" {...p} autoFocus={auth !== 'account'} autoComplete="one-time-code" inputMode={sends ? 'numeric' : undefined} className="h-11 max-w-60 text-base" value={code} onChange={(x) => setCode(x.target.value)} />}</FormField>}
      {e && !wrong && <Alert>{e instanceof ApiError && e.status === 409 ? t('code_locked', { org }) : problem(e)}</Alert>}
      {(!sends || send.data) && <div><Big type="submit" variant="primary" loading={open.isPending} disabled={auth === 'account' ? !password : !code.trim()}>{t('open')}</Big></div>}</form>}{children}</Note>
}
