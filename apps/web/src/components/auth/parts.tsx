'use client'
import { Eye, EyeOff } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useRef, useState, type ComponentProps, type FormEvent, type ReactNode } from 'react'
import { ApiError } from '@/lib/api'
import { Button, Input } from '@/components/ui'
import { cn } from '@/lib/format'

export function AuthForm({ title, body, action, loading, error, fields, onSubmit, children, foot, or }: { title: string; body?: ReactNode; action: string; loading: boolean; error: unknown; fields: string[]; onSubmit: () => void; children: ReactNode; foot?: ReactNode; /** Other ways to do the same, below the button. */ or?: ReactNode }) {
  const e = error instanceof Error ? error : null; const beside = e instanceof ApiError && e.field && fields.includes(e.field)
  const form = useRef<HTMLFormElement>(null), [ready, setReady] = useState(false)
  // Someone quick, or a password manager, may fill the fields before the page is alive. What they typed counts, and Enter waits until it can do something.
  useEffect(() => { for (const el of form.current?.querySelectorAll('input') ?? []) if (el.value && el.type !== 'checkbox') { (el as HTMLInputElement & { _valueTracker?: { setValue(v: string): void } })._valueTracker?.setValue(''); el.dispatchEvent(new Event('input', { bubbles: true })) } setReady(true) }, [])
  return <form ref={form} noValidate onSubmit={(ev: FormEvent) => { ev.preventDefault(); onSubmit() }} className="grid gap-4">
    <div><h1 className="text-2xl">{title}</h1>{body && <p className="mt-1.5 text-ink-2">{body}</p>}</div>
    {e && !beside && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{e.message}</p>}
    {children}<Button data-action="auth.parts.submit" type="submit" variant="primary" size="lg" disabled={!ready} loading={loading}>{action}</Button>{or}{foot && <div className="text-sm text-ink-2">{foot}</div>}
  </form>
}
/** Message for one field, when the server blamed that field. */
export const fieldError = (error: unknown, name: string) => (error instanceof ApiError && error.field === name ? error.message : undefined)
export function PasswordInput({ className, ...p }: ComponentProps<'input'>) {
  const [show, setShow] = useState(false)
  return <div className="relative"><Input data-action="auth.parts.show-text-password" {...p} type={show ? 'text' : 'password'} className={cn('pr-9', className)} /><button data-action="auth.parts.hide-password" type="button" onClick={() => setShow(!show)} aria-pressed={show} aria-label={show ? 'Hide password' : 'Show password'} className="absolute inset-y-0 right-0 grid w-9 place-items-center text-ink-3 hover:text-ink">{show ? <EyeOff className="size-4" /> : <Eye className="size-4" />}</button></div>
}
export const TextLink = ({ href, children, ...a }: { 'data-action'?: string; href: string; children: ReactNode }) => <Link data-action="auth.parts.link" {...a} href={href} className="font-medium link">{children}</Link>
