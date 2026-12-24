'use client'
import { useMutation, useQuery } from '@tanstack/react-query'
import { CircleCheck } from 'lucide-react'
import { useEffect, type CSSProperties } from 'react'
import { api, ApiError } from '@/lib/api'
import { cn } from '@/lib/format'
import { Button, Empty, Skeleton } from '@/components/ui'
import { prefilled } from '@/lib/boards/prefill'
import { FormBody, questionsOf, type PublicForm } from './form-fields'
const HEX = /^#[0-9a-f]{6}$/i
export function PublicFormPage({ token, embed, brand }: { token: string; embed: boolean; brand: { name: string; accent: string | null; logo: string | null } }) {
  const q = useQuery({ queryKey: ['public-form', token], queryFn: () => api.get<PublicForm>(`/public/forms/${encodeURIComponent(token)}`), retry: (n, e) => n < 2 && !(e instanceof ApiError && e.status < 500) }), send = useMutation({ meta: { quiet: true }, mutationFn: (answers: Record<string, unknown>) => api.post(`/public/forms/${encodeURIComponent(token)}`, { answers }) }), f = q.data, own = f?.settings.accent, accent = own && HEX.test(own) ? own : brand.accent && HEX.test(brand.accent) ? brand.accent : null
  useEffect(() => { if (f) document.title = f.title }, [f])
  // Only a plain https page: anything else in this setting could run code or open an app.
  const next = f?.settings.redirect_url; useEffect(() => { if (!send.isSuccess || !next || !/^https:\/\//i.test(next)) return; const t = setTimeout(() => { window.location.assign(next) }, 1600); return () => clearTimeout(t) }, [send.isSuccess, next])
  const style = accent ? ({ '--accent': accent, '--accent-hover': `color-mix(in oklab, ${accent} 88%, black)`, '--accent-soft': `color-mix(in oklab, ${accent} 14%, var(--surface))` } as CSSProperties) : undefined, error = send.error as ApiError | null
  return <main style={style} className={cn('min-h-dvh', embed ? 'p-1' : 'bg-bg px-4 py-8 sm:py-14')}><div className="mx-auto max-w-xl">{!embed && <p className="flex items-center gap-2 pb-5 font-medium text-ink-2">{brand.logo && <img src={brand.logo} alt="" className="h-7 w-auto" />}{f?.org_name ?? (brand.logo ? '' : brand.name)}</p> /* eslint-disable-line @next/next/no-img-element */}
    <div className={cn(!embed && 'card p-6 sm:p-9')}>{q.isPending ? <Skeleton className="h-96" /> : !f ? <Empty title={q.error instanceof ApiError && q.error.status < 500 ? 'This form is closed' : "This form didn't load"} body={q.error instanceof ApiError && q.error.status < 500 ? 'The link may be old, or the form no longer takes answers.' : 'Check your connection and try again.'} action={<Button data-action="boards.public-form.try-again" onClick={() => void q.refetch()}>Try again</Button>} /> : send.isSuccess ? <div role="status" className="grid justify-items-center gap-3 py-10 text-center"><CircleCheck className="size-10 text-ok" /><h1 className="text-xl">Sent</h1><p className="text-sm whitespace-pre-wrap text-ink-2">{f.settings.success_message || "Thanks. We've received your answers."}</p>{next ? <p className="text-xs text-ink-3">Taking you on…</p> : <Button data-action="boards.public-form.send-another" onClick={() => send.reset()}>Send another</Button>}</div> : <FormBody start={prefilled(questionsOf(f), window.location.search)} form={f} busy={send.isPending} error={error && { field: error.field, message: error.message }} onSubmit={(a) => send.mutate(a)} />}</div></div></main>
}
