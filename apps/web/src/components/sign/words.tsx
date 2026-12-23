'use client'
import { Dialog as RDialog } from 'radix-ui'
import { Globe, X } from 'lucide-react'
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { ApiError } from '@/lib/api'
import { cn } from '@/lib/format'
import { choose, ENGLISH, fill, LANGUAGES, load, type Key, type Words } from '@/lib/i18n/sign'
import { Button } from '@/components/ui'

type Vars = Record<string, string | number | null | undefined>
type Ctx = { t: (k: Key, v?: Vars) => string; lang: string; dir: 'ltr' | 'rtl'; pick: (l: string) => void; /** The sender's choice, used until the reader makes their own. */ suggest: (l?: string | null) => void; date: (v?: string | null, time?: boolean) => string; money: (v: unknown, currency?: string) => string; /** What went wrong, in the reader's language where we have words for it. */ problem: (e: unknown) => string }
const Context = createContext<Ctx | null>(null)
export const useWords = () => useContext(Context)!
const KEEP = 'ks-sign-lang'
const kept = () => { try { return sessionStorage.getItem(KEEP) } catch { return null } }

/** Language and direction for the pages people open without an account. */
export function WordsProvider({ children }: { children: ReactNode }) {
  const [w, setW] = useState<{ lang: string; words: Words }>({ lang: 'en', words: ENGLISH }), [own, setOwn] = useState<string | null>(null), [asked, setAsked] = useState<string | null>(null)
  useEffect(() => { setOwn(kept()); setAsked((a) => a ?? choose(...navigator.languages)) }, [])
  const lang = choose(own, asked), dir = LANGUAGES[w.lang]?.dir ?? 'ltr'
  useEffect(() => { let on = true; void load(lang).then((words) => on && setW({ lang, words }), () => {}); return () => { on = false } }, [lang])
  useEffect(() => { const h = document.documentElement, was = [h.lang, h.dir]; h.lang = w.lang; h.dir = dir; return () => { h.lang = was[0]!; h.dir = was[1]! } }, [w.lang, dir])
  const suggest = useCallback((l?: string | null) => { if (l) setAsked(choose(l)) }, [])
  const x = useMemo<Ctx>(() => {
    const t: Ctx['t'] = (k, v) => fill(w.words[k] ?? ENGLISH[k], v), loc = w.lang === 'ar' ? 'ar-u-nu-latn' : w.lang
    return {
      t, lang: w.lang, dir, suggest, pick: (l) => { try { sessionStorage.setItem(KEEP, l) } catch { /* private mode */ } setOwn(l) },
      date: (v, time) => { if (!v) return ''; const plain = /^\d{4}-\d\d-\d\d$/.test(v), d = new Date(plain ? `${v}T00:00:00` : v); return Number.isNaN(+d) ? v : new Intl.DateTimeFormat(loc, { dateStyle: 'long', ...(time && !plain && { timeStyle: 'short' }) }).format(d) },
      money: (v, c = 'USD') => { try { return new Intl.NumberFormat(loc, { style: 'currency', currency: c }).format(Number(v ?? 0)) } catch { return `${v} ${c}` } },
      problem: (e) => { const a = e instanceof ApiError ? e : null; if (a?.status === 429) return t('too_many'); return a && w.lang === 'en' && a.status && a.status < 500 ? a.message : t('err_generic') },
    }
  }, [w, dir, suggest])
  return <Context.Provider value={x}><div lang={w.lang} dir={dir} className="contents">{children}</div></Context.Provider>
}

export type Org = { name: string; logo?: string | null; color?: string | null }
/** Only pictures served from here: a remote logo would tell someone else that this page was opened. */
const ours = (u?: string | null) => (u && (/^\/(?!\/)/.test(u) || u.startsWith('data:image/')) ? u : null)
export function Shell({ org, children, wide }: { org?: Org | null; children: ReactNode; wide?: boolean }) {
  const { t, lang, pick } = useWords(), logo = ours(org?.logo)
  return <div className="flex min-h-dvh flex-col bg-bg"><header className="border-b border-line bg-surface"><div className={cn('mx-auto flex h-14 items-center gap-3 px-4', wide ? 'max-w-[1280px]' : 'max-w-xl')}>{logo && <img src={logo} alt="" className="max-h-8 max-w-28 object-contain" />}<span className="min-w-0 flex-1 truncate font-semibold">{org?.name}</span>
    <label className="relative flex h-9 items-center gap-1.5 rounded-md border border-line-strong ps-2.5 pe-1 text-sm focus-within:outline-2 focus-within:outline-accent"><Globe aria-hidden className="size-4 text-ink-2" /><span className="sr-only">{t('language')}</span><select data-action="sign.words.open-name" value={lang} onChange={(e) => pick(e.target.value)} className="h-full max-w-32 bg-surface pe-1 outline-none">{Object.entries(LANGUAGES).map(([k, l]) => <option key={k} value={k} lang={k}>{l.name}</option>)}</select></label></div></header>{children}</div>
}
/** One calm message in the middle: finished, expired, not your turn. */
export function Note({ icon: Icon, tone = 'plain', title, children }: { icon?: React.ComponentType<{ className?: string; 'aria-hidden'?: boolean }>; tone?: 'plain' | 'ok' | 'warn'; title: string; children?: ReactNode }) {
  return <main className="mx-auto w-full max-w-xl flex-1 px-4 py-10 sm:py-16"><div className="card grid gap-3 p-6 sm:p-8">{Icon && <span className={cn('grid size-11 place-items-center rounded-full', tone === 'ok' ? 'bg-ok-soft text-ok' : tone === 'warn' ? 'bg-warn-soft text-warn' : 'bg-sunken text-ink-2')}><Icon aria-hidden className="size-5.5" /></span>}<h1 className="text-xl">{title}</h1>{children}</div></main>
}
export const Alert = ({ children }: { children: ReactNode }) => <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{children}</p>
export function Modal({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const { t, lang, dir } = useWords()
  return <RDialog.Root open onOpenChange={(o) => !o && onClose()}><RDialog.Portal><RDialog.Overlay className="fixed inset-0 z-50 bg-black/40" /><RDialog.Content lang={lang} dir={dir} aria-describedby={undefined} className="fixed inset-x-0 bottom-0 z-50 max-h-[92dvh] overflow-y-auto rounded-t-xl border border-line bg-raised p-5 shadow-2 sm:inset-x-auto sm:top-[12vh] sm:bottom-auto sm:left-1/2 sm:max-h-[80vh] sm:w-[480px] sm:-translate-x-1/2 sm:rounded-xl"><div className="mb-3 flex items-start gap-3"><RDialog.Title className="flex-1 text-lg">{title}</RDialog.Title><RDialog.Close asChild><Button data-action="sign.words.press" variant="ghost" size="icon" aria-label={t('close')}><X className="size-4" /></Button></RDialog.Close></div>{children}</RDialog.Content></RDialog.Portal></RDialog.Root>
}
/** Buttons on these pages are larger than in the app: they are pressed with a thumb. */
export const Big = ({ className, ...p }: React.ComponentProps<typeof Button>) => <Button data-action="sign.words.big.press" {...p} className={cn('h-11 px-4 text-base', className)} />
