'use client'
import { useMutation, useQuery } from '@tanstack/react-query'
import { KeyRound } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/lib/api'
import { askPasskey, hasPasskeys } from '@/lib/passkey'
import { Button, FormField, Input, Skeleton } from '@/components/ui'
import { AuthForm, fieldError, PasswordInput, TextLink } from './parts'

const Note = ({ title, body, href, link }: { title: string; body: string; href: string; link: string }) => <div role="status" className="grid gap-3"><h1 className="text-2xl">{title}</h1><p className="text-ink-2">{body}</p><p><TextLink data-action="auth.recover.link" href={href}>{link}</TextLink></p></div>
export function Forgot() {
  const [email, setEmail] = useState(''); const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post('/auth/forgot', { email }) })
  if (go.isSuccess) return <Note title="Check your email" body={`If ${email} has an account, a link to choose a new password is on its way. It can take a minute, and it may land in spam.`} href="/login" link="Back to sign in" />
  return <AuthForm title="Reset your password" body="We'll email you a link to choose a new one." action="Email me a link" loading={go.isPending} error={go.error} fields={['email']} onSubmit={() => go.mutate()} foot={<TextLink data-action="auth.recover.back-to-sign-in" href="/login">Back to sign in</TextLink>}>
    <FormField label="Email" error={fieldError(go.error, 'email')}>{(p) => <Input data-action="auth.recover.email" {...p} type="email" required autoFocus autoComplete="username" value={email} onChange={(e) => setEmail(e.target.value)} className="h-10" />}</FormField></AuthForm>
}
export function Reset({ token }: { token: string }) {
  const [password, set] = useState(''); const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post('/auth/reset', { token, password }) })
  if (go.isSuccess) return <Note title="Password changed" body="Sign in with your new password." href="/login" link="Sign in" />
  return <AuthForm title="Choose a new password" action="Change password" loading={go.isPending} error={go.error} fields={['password']} onSubmit={() => go.mutate()} foot={go.error ? <TextLink data-action="auth.recover.request-a-new-link" href="/forgot">Request a new link</TextLink> : undefined}>
    <FormField label="New password" error={fieldError(go.error, 'password')} hint="At least 10 characters.">{(p) => <PasswordInput data-action="auth.recover.new-password" {...p} autoFocus autoComplete="new-password" value={password} onChange={(e) => set(e.target.value)} className="h-10" />}</FormField></AuthForm>
}
export function Invite({ token }: { token: string }) {
  const inv = useQuery({ queryKey: ['invite', token], queryFn: () => api.get<{ email: string; org_name: string; existing: boolean }>(`/auth/invite/${encodeURIComponent(token)}`), retry: false }); const [name, setName] = useState(''), [password, setPassword] = useState('')
  const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post(`/auth/invite/${encodeURIComponent(token)}`, { name, password }), onSuccess: () => location.assign('/home') }), key = useMutation({ meta: { quiet: true }, mutationFn: async () => api.post(`/auth/invite/${encodeURIComponent(token)}`, { passkey: await askPasskey() }), onSuccess: () => location.assign('/home') })
  if (inv.isPending) return <div className="grid gap-4"><Skeleton className="h-8 w-2/3" /><Skeleton className="h-10" /><Skeleton className="h-10" /></div>
  if (inv.error) return <Note title="This invitation doesn't work" body={`${inv.error.message}. It may have expired or been used already. Ask whoever invited you to send a new one.`} href="/login" link="Go to sign in" />
  return <AuthForm title={`Join ${inv.data.org_name}`} body={<>You were invited as <strong className="font-medium text-ink">{inv.data.email}</strong>. If you already have an account with that email, enter its password.</>} action={`Join ${inv.data.org_name}`} loading={go.isPending || go.isSuccess} error={key.error ?? go.error} fields={['name', 'password']} onSubmit={() => { key.reset(); go.mutate() }} or={inv.data.existing && hasPasskeys() && <Button data-action="auth.recover.join-with-a-passkey" size="lg" icon={KeyRound} loading={key.isPending} onClick={() => key.mutate()}>Join with a passkey</Button>}>
    <input type="hidden" autoComplete="username" value={inv.data.email} readOnly /><FormField label="Your name" error={fieldError(go.error, 'name')}>{(p) => <Input data-action="auth.recover.your-name" {...p} autoFocus autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} className="h-10" />}</FormField>
    <FormField label="Password" error={fieldError(go.error, 'password')} hint="At least 10 characters.">{(p) => <PasswordInput data-action="auth.recover.password" {...p} autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} className="h-10" />}</FormField></AuthForm>
}
