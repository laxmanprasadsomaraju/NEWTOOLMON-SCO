import en from './en.json'
export type Key = keyof typeof en
export type Words = Record<Key, string>
/** Languages of the public pages, by their own name. The engine sends mail in the same ones. */
export const LANGUAGES: Record<string, { name: string; dir?: 'rtl' }> = {
  en: { name: 'English' }, de: { name: 'Deutsch' }, fr: { name: 'Français' }, es: { name: 'Español' }, it: { name: 'Italiano' }, nl: { name: 'Nederlands' }, pl: { name: 'Polski' }, pt: { name: 'Português' },
  hi: { name: 'हिन्दी' }, ja: { name: '日本語' }, ko: { name: '한국어' }, zh: { name: '中文' }, id: { name: 'Bahasa Indonesia' }, ar: { name: 'العربية', dir: 'rtl' },
}
// Listed one by one so each language is its own small file and nobody downloads fourteen.
const LOAD: Record<string, () => Promise<{ default: Words }>> = {
  de: () => import('./de.json'), fr: () => import('./fr.json'), es: () => import('./es.json'), it: () => import('./it.json'), nl: () => import('./nl.json'), pl: () => import('./pl.json'), pt: () => import('./pt.json'),
  hi: () => import('./hi.json'), ja: () => import('./ja.json'), ko: () => import('./ko.json'), zh: () => import('./zh.json'), id: () => import('./id.json'), ar: () => import('./ar.json'),
}
export const ENGLISH: Words = en
export const load = async (lang: string): Promise<Words> => (LOAD[lang] ? { ...en, ...(await LOAD[lang]()).default } : en)
/** The first language we speak out of those asked for: `pt-BR` finds `pt`. */
export const choose = (...wanted: (string | null | undefined)[]) => wanted.map((w) => w?.toLowerCase().split('-')[0]).find((w): w is string => !!w && w in LANGUAGES) ?? 'en'
/** Fills `{name}` in one pass, so a value that contains braces is left alone. */
export const fill = (s: string, vars: Record<string, string | number | null | undefined> = {}) => s.replace(/\{(\w+)\}/g, (all, k: string) => (k in vars ? String(vars[k] ?? '') : all))
