'use client'
import type { ComponentProps, ReactNode } from 'react'
import { Checkbox } from '@/components/ui'
import { cn } from '@/lib/format'
export function Panel({ title, body, children, actions, className }: { title: string; body?: ReactNode; children?: ReactNode; actions?: ReactNode; className?: string }) { return <section className={cn('border-b border-line py-6 first:pt-0 last:border-0', className)}><div className="mb-4 flex flex-wrap items-start gap-3"><div className="min-w-48 flex-1"><h2 className="text-base">{title}</h2>{body && <p className="mt-0.5 max-w-prose text-sm text-ink-2">{body}</p>}</div>{actions}</div>{children}</section> }
/** A tick box with its words beside it. */
export const Tick = (p: ComponentProps<typeof Checkbox>) => <label className="flex w-fit items-center gap-2 text-sm"><Checkbox data-action="settings.parts.checkbox" {...p} /><span aria-hidden>{p.label}</span></label>
/** Label and explanation beside a switch or a small control. */
export function Setting({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) { return <div className="flex items-center gap-4 py-2.5"><div className="min-w-0 flex-1"><p className="text-sm font-medium">{label}</p>{hint && <p className="text-sm text-ink-2">{hint}</p>}</div>{children}</div> }
