'use client'
import { useMutation } from '@tanstack/react-query'
import { CircleCheckBig, FileSearch, FileWarning, Info } from 'lucide-react'
import { useRef, useState } from 'react'
import { api } from '@/lib/api'
import type { Verify } from '@/lib/agreements/types'
import { cn } from '@/lib/format'
import type { Key } from '@/lib/i18n/sign'
import { Spinner } from '@/components/ui'
import { Alert, Big, Shell, useWords, WordsProvider } from './words'

export function VerifyPage() { return <WordsProvider><Shell><Check /></Shell></WordsProvider> }
/** What the answer comes down to. Only an intact seal over the whole file counts as unchanged. */
export const outcome = (v: Verify): 'ok' | 'changed' | 'partial' | 'none' => (v.sealed === false || !v.seal ? 'none' : v.valid && v.seal.ok ? 'ok' : v.seal.covers_whole_file === false && (v.seal.signatures ?? []).every((s) => (s as { ok?: boolean }).ok !== false) ? 'partial' : 'changed')
/** Certificate names come as "CN=Acme, O=…"; the common name is what people know. */
export const nameOf = (s?: string | null) => s?.match(/(?:^|,\s*)CN\s*=\s*([^,]+)/i)?.[1]?.trim() ?? s ?? ''
function Check() {
  const { t, date, problem } = useWords(), input = useRef<HTMLInputElement>(null), [name, setName] = useState(''), [over, setOver] = useState(false)
  const go = useMutation({ meta: { quiet: true }, mutationFn: (f: File) => { const b = new FormData(); b.set('file', f); return api.post<Verify>('/public/verify', b) } }), take = (f?: File) => { if (f) { setName(f.name); go.mutate(f) } }
  const v = go.data, o = v && outcome(v), cert = v?.seal?.certificate, c = typeof cert === 'string' ? { subject: cert } : cert, Icon = o === 'ok' ? CircleCheckBig : o === 'none' ? Info : FileWarning
  return <main className="mx-auto w-full max-w-xl flex-1 px-4 py-10"><h1 className="text-2xl">{t('v_title')}</h1><p className="mt-2 mb-6 text-ink-2">{t('v_text')}</p>
    {v && o ? <section aria-live="polite" className="card grid gap-4 p-6"><div className="flex gap-3"><Icon aria-hidden className={cn('mt-0.5 size-7 shrink-0', o === 'ok' ? 'text-ok' : o === 'none' ? 'text-ink-2' : 'text-danger')} /><div className="min-w-0"><h2 className="text-lg">{t(`v_${o}` as Key)}</h2><p className="text-ink-2">{t(`v_${o}_text` as Key)}</p><p className="mt-1 truncate text-sm text-ink-3">{name}</p></div></div>
      {v.seal && <dl className="grid gap-3 border-t border-line pt-4 text-sm"><div><dt className="text-ink-2">{t('v_seal')}</dt><dd className="font-medium break-words">{nameOf(c?.subject)}</dd>{v.seal.self_made && <dd className="mt-1 text-ink-2">{t('v_self')}</dd>}</div><div><dt className="text-ink-2">{t('v_time')}</dt><dd className="font-medium">{v.timestamp?.ok && v.timestamp.at ? t('v_time_by', { date: date(v.timestamp.at, true), name: nameOf(v.timestamp.authority) }) : t('v_no_time')}</dd></div></dl>}
      {v.sha256 && <p className="text-xs break-all text-ink-3">SHA-256 <span className="font-mono">{v.sha256}</span></p>}<div><Big onClick={() => { go.reset(); setTimeout(() => input.current?.focus()) }}>{t('v_more')}</Big></div></section>
      : <div onDragOver={(e) => { e.preventDefault(); setOver(true) }} onDragLeave={() => setOver(false)} onDrop={(e) => { e.preventDefault(); setOver(false); take(e.dataTransfer.files[0]) }} className={cn('grid justify-items-center gap-3 rounded-xl border-2 border-dashed border-line-strong bg-surface px-4 py-14 text-center', over && 'border-accent bg-accent-soft')}>
        {go.isPending ? <div role="status" className="grid justify-items-center gap-3"><Spinner /><p>{t('v_checking')}</p></div> : <><FileSearch aria-hidden className="size-8 text-ink-3" /><p className="font-medium">{t('v_drop')}</p><label className="inline-flex h-11 cursor-pointer items-center rounded-md bg-accent px-5 font-medium text-on-accent hover:bg-accent-hover has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent">{t('choose_file')}<input data-action="sign.verify-page.file" ref={input} type="file" accept="application/pdf" className="sr-only" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; take(f) }} /></label></>}</div>}
    {go.error && <div className="mt-4"><Alert>{problem(go.error)}</Alert></div>}</main>
}
