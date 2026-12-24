'use client'
import { useMutation } from '@tanstack/react-query'
import { Building2, KeyRound } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, ApiError } from '@/lib/api'
import { safeNext } from '@/lib/next-url'
import { askPasskey, hasPasskeys } from '@/lib/passkey'
import { leave, ssoProblem } from '@/lib/sso'
import { Button, FormField, Input } from '@/components/ui'
import { AuthForm, fieldError, PasswordInput, TextLink } from './parts'

type Found = { for: string; name: string | null }
export function Login({ next, org, problem }: { next?: string; /** Short name of an organisation that signs people in itself. */ org?: string; problem?: string }) {
  const [email, setEmail] = useState(''), [password, setPassword] = useState(''), [code, setCode] = useState(''), [second, setSecond] = useState(false), [tried, setTried] = useState(false), [found, setFound] = useState<Found | null>(null), [byPassword, setByPassword] = useState(false), [keys, setKeys] = useState(false); const codeRef = useRef<HTMLInputElement>(null)
  // A full page load, so nothing cached for a previous person survives.
  const done = () => location.assign(safeNext(next)), domain = email.split('@')[1]?.trim().toLowerCase() ?? '', theirs = found && found.for === domain ? found.name : null
  const wall = (e: unknown) => { if (e instanceof ApiError && e.code === 'sso_required') setByPassword(false) }
  const go = useMutation({
    meta: { quiet: true }, mutationFn: () => api.post('/auth/login', { email, password, ...(second ? { code: code.trim() } : {}) }), onSuccess: done, onError: (e) => { wall(e); if (e instanceof ApiError && e.field === 'code') setSecond(true); else setSecond(false) },
  })
  const key = useMutation({ meta: { quiet: true }, mutationFn: async () => api.post('/auth/passkey', await askPasskey()), onSuccess: done, onError: wall })
  const sso = useMutation({ meta: { quiet: true }, mutationFn: (slug?: string) => leave('/auth/sso/start', { next: safeNext(next), ...(slug ? { org: slug } : { email }) }) })
  const look = async () => { if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim()) || found?.for === domain) return; const r = await api.post<{ name: string | null }>('/auth/sso/discover', { email: email.trim() }).catch(() => null); if (r) setFound({ for: domain, name: r.name }) }
  useEffect(() => { if (second) codeRef.current?.focus() }, [second]); useEffect(() => setKeys(hasPasskeys()), [])
  // The password was right, but this organisation wants its own provider to say so.
  const must = go.error instanceof ApiError && go.error.code === 'sso_required' ? go.error : null, blocked = key.error instanceof ApiError && key.error.code === 'sso_required' ? key.error : null, slug = must?.field ?? blocked?.field ?? org
  const passkey = keys && <Button data-action="auth.login.passkey" size="lg" icon={KeyRound} loading={key.isPending || key.isSuccess} onClick={() => { go.reset(); key.mutate() }}>Use a passkey</Button>
  if (slug && !byPassword) {
    return <AuthForm title={must || blocked ? 'One more step' : 'Sign in'} body={must || blocked ? 'Your organisation asks everyone to sign in through its own provider.' : 'Your organisation signs people in through its own provider.'} action="Continue with single sign-on" loading={sso.isPending} error={sso.error ?? (problem ? new Error(ssoProblem(problem)!) : null)} fields={[]} onSubmit={() => sso.mutate(slug)} foot={<Button data-action="auth.login.another-way" variant="link" onClick={() => { go.reset(); key.reset(); sso.reset(); setByPassword(true) }}>Sign in another way</Button>}>{null}</AuthForm>
  }
  if (second) {
    return <AuthForm title="Two-step verification" body="Enter the 6-digit code from your authenticator app, or one of your recovery codes." action="Verify and sign in" loading={go.isPending || go.isSuccess} error={key.error ?? go.error} fields={['code']} onSubmit={() => { setTried(true); key.reset(); go.mutate() }} or={passkey} foot={<Button data-action="auth.login.use-a-different-account" variant="link" onClick={() => { setSecond(false); setCode(''); setTried(false); go.reset() }}>Use a different account</Button>}>
      <FormField label="Code" error={tried ? fieldError(go.error, 'code') : undefined /* the first refusal only means a code is needed */}>{(p) => <Input data-action="auth.login.code" {...p} ref={codeRef} autoComplete="one-time-code" inputMode="text" autoCapitalize="off" spellCheck={false} value={code} onChange={(e) => setCode(e.target.value)} className="h-10 font-mono text-lg tracking-widest" />}</FormField></AuthForm>
  }
  // A password already typed stays where it is; the provider is then offered beside it.
  const viaSso = !!theirs && !byPassword && !password
  return <AuthForm title="Sign in" action={viaSso ? `Continue with ${theirs}` : 'Sign in'} loading={go.isPending || go.isSuccess || sso.isPending} error={sso.error ?? key.error ?? go.error ?? (problem ? new Error(ssoProblem(problem)!) : null)} fields={['email', 'password']} onSubmit={() => { key.reset(); if (viaSso) sso.mutate(undefined); else go.mutate() }}
    or={<>{viaSso ? <Button data-action="auth.login.password-instead" size="lg" onClick={() => setByPassword(true)}>Use a password instead</Button> : theirs && <Button data-action="auth.login.sso" size="lg" icon={Building2} loading={sso.isPending} onClick={() => sso.mutate(undefined)}>Continue with {theirs}</Button>}{passkey}</>}
    foot={<div className="flex flex-wrap justify-between gap-2"><TextLink data-action="auth.login.forgot-your-password" href="/forgot">Forgot your password?</TextLink><span>New here? <TextLink data-action="auth.login.create-an-organisation" href="/signup">Create an organisation</TextLink></span></div>}>
    <FormField label="Email" error={fieldError(go.error, 'email') ?? fieldError(sso.error, 'email')}>{(p) => <Input data-action="auth.login.email" {...p} type="email" autoFocus autoComplete="username webauthn" value={email} onChange={(e) => setEmail(e.target.value)} onBlur={look} className="h-10" />}</FormField>
    {!viaSso && <FormField label="Password" error={fieldError(go.error, 'password')}>{(p) => <PasswordInput data-action="auth.login.password" {...p} autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} className="h-10" />}</FormField>}</AuthForm>
}
