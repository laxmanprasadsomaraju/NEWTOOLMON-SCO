'use client'
import { useMutation } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import { api, ApiError } from '@/lib/api'
import { safeNext } from '@/lib/next-url'
import { Button, FormField, Input } from '@/components/ui'
import { AuthForm, fieldError, PasswordInput, TextLink } from './parts'

export function Login({ next }: { next?: string }) {
  const [email, setEmail] = useState(''), [password, setPassword] = useState(''), [code, setCode] = useState(''), [second, setSecond] = useState(false), [tried, setTried] = useState(false); const codeRef = useRef<HTMLInputElement>(null)
  const go = useMutation({
    meta: { quiet: true }, mutationFn: () => api.post('/auth/login', { email, password, ...(second ? { code: code.trim() } : {}) }),
    // A full page load, so nothing cached for a previous person survives.
    onSuccess: () => location.assign(safeNext(next)), onError: (e) => { if (e instanceof ApiError && e.field === 'code') setSecond(true); else setSecond(false) },
  })
  useEffect(() => { if (second) codeRef.current?.focus() }, [second])
  if (second) {
    return <AuthForm title="Two-step verification" body="Enter the 6-digit code from your authenticator app, or one of your recovery codes." action="Verify and sign in" loading={go.isPending || go.isSuccess} error={go.error} fields={['code']} onSubmit={() => { setTried(true); go.mutate() }} foot={<Button data-action="auth.login.use-a-different-account" variant="link" onClick={() => { setSecond(false); setCode(''); setTried(false); go.reset() }}>Use a different account</Button>}>
      <FormField label="Code" error={tried ? fieldError(go.error, 'code') : undefined /* the first refusal only means a code is needed */}>{(p) => <Input data-action="auth.login.code" {...p} ref={codeRef} autoComplete="one-time-code" inputMode="text" autoCapitalize="off" spellCheck={false} value={code} onChange={(e) => setCode(e.target.value)} className="h-10 font-mono text-lg tracking-widest" />}</FormField></AuthForm>
  }
  return <AuthForm title="Sign in" action="Sign in" loading={go.isPending || go.isSuccess} error={go.error} fields={['email', 'password']} onSubmit={() => go.mutate()} foot={<div className="flex flex-wrap justify-between gap-2"><TextLink data-action="auth.login.forgot-your-password" href="/forgot">Forgot your password?</TextLink><span>New here? <TextLink data-action="auth.login.create-an-organisation" href="/signup">Create an organisation</TextLink></span></div>}>
    <FormField label="Email" error={fieldError(go.error, 'email')}>{(p) => <Input data-action="auth.login.email" {...p} type="email" autoFocus autoComplete="username" value={email} onChange={(e) => setEmail(e.target.value)} className="h-10" />}</FormField>
    <FormField label="Password" error={fieldError(go.error, 'password')}>{(p) => <PasswordInput data-action="auth.login.password" {...p} autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} className="h-10" />}</FormField></AuthForm>
}
