import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { choose, fill, LANGUAGES, load } from '.'
const dir = join(__dirname), read = (l: string): Record<string, string> => JSON.parse(readFileSync(join(dir, `${l}.json`), 'utf8')), en = read('en'), holes = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()
it('has a file for every language and nothing else', () => expect(readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort()).toEqual(Object.keys(LANGUAGES).sort()))
it.each(Object.keys(LANGUAGES))('%s says everything, with the same blanks', async (l) => {
  const w = read(l); expect(Object.keys(w).sort()).toEqual(Object.keys(en).sort())
  for (const k of Object.keys(en)) { expect(w[k]!.trim(), k).not.toBe(''); expect(holes(w[k]!), `${l}.${k}`).toEqual(holes(en[k]!)) }
  expect((await load(l)).sign).toBe(w.sign)
})
it('promises nothing about the law', () => { for (const s of Object.values(en)) expect(s).not.toMatch(/legally|binding|compliant|qualified|guarantee/i) })
it('picks a language and fills blanks once', () => { expect(choose('pt-BR', 'de')).toBe('pt'); expect(choose('sv', null, 'ar')).toBe('ar'); expect(choose()).toBe('en'); expect(fill('{a} {b}', { a: '{b}', b: 2 })).toBe('{b} 2') })
