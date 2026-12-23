'use client'
import { useMutation } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'
import { api } from '@/lib/api'
import { currencies, localCurrency, localTimezone, timezones } from '@/lib/regions'
import { FormField, Input, Select } from '@/components/ui'
import { AuthForm, fieldError, PasswordInput, TextLink } from './parts'

export function Signup() {
  const [v, setV] = useState({ name: '', email: '', password: '', org_name: '', currency: 'USD', timezone: 'UTC' }); const set = (k: keyof typeof v) => (x: string | null) => setV((s) => ({ ...s, [k]: x ?? '' }))
  // Read after mount: the server doesn't know the visitor's region.
  const [ready, setReady] = useState(false); useEffect(() => { setV((s) => ({ ...s, currency: localCurrency(), timezone: localTimezone() })); setReady(true) }, [])
  const lists = useMemo(() => (ready ? { c: currencies(), t: timezones() } : { c: [], t: [] }), [ready])
  const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post('/auth/register', v), onSuccess: () => location.assign('/home') }); const err = (k: string) => fieldError(go.error, k)
  return <AuthForm title="Create your organisation" body="You'll be its owner. Invite others once you're in." action="Create organisation" loading={go.isPending || go.isSuccess} error={go.error} fields={Object.keys(v)} onSubmit={() => go.mutate()} foot={<>Already have an account? <TextLink data-action="auth.signup.sign-in" href="/login">Sign in</TextLink></>}>
    <FormField label="Organisation name" error={err('org_name')}>{(p) => <Input data-action="auth.signup.organisation-name" {...p} autoFocus autoComplete="organization" value={v.org_name} onChange={(e) => set('org_name')(e.target.value)} className="h-10" />}</FormField>
    <FormField label="Your name" error={err('name')}>{(p) => <Input data-action="auth.signup.your-name" {...p} autoComplete="name" value={v.name} onChange={(e) => set('name')(e.target.value)} className="h-10" />}</FormField>
    <FormField label="Work email" error={err('email')}>{(p) => <Input data-action="auth.signup.work-email" {...p} type="email" autoComplete="username" value={v.email} onChange={(e) => set('email')(e.target.value)} className="h-10" />}</FormField>
    <FormField label="Password" error={err('password')} hint="At least 10 characters. A few unrelated words work well.">{(p) => <PasswordInput data-action="auth.signup.password" {...p} autoComplete="new-password" value={v.password} onChange={(e) => set('password')(e.target.value)} className="h-10" />}</FormField>
    <div className="grid grid-cols-2 gap-3"><FormField label="Currency" error={err('currency')} hint="Used for all totals">{(p) => <Select data-action="auth.signup.currency" {...p} value={v.currency} options={lists.c} placeholder={v.currency} onChange={set('currency')} className="h-10" />}</FormField><FormField label="Timezone" error={err('timezone')}>{(p) => <Select data-action="auth.signup.timezone" {...p} value={v.timezone} options={lists.t} placeholder={v.timezone} onChange={set('timezone')} className="h-10" />}</FormField></div></AuthForm>
}
