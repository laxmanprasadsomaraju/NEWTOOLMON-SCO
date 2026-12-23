import { describe, expect, it } from 'vitest'
import { brandVars } from './brand'
import { fileName, toCsv } from './csv'
import { localCurrency } from './regions'
describe('csv', () => {
  it('quotes, and defuses formulas but not negative numbers', () => { expect(toCsv([{ key: 'a', label: 'A' }, { key: 'b', label: 'B,"x"' }], [{ a: '=1+1', b: -5 }])).toBe('A,"B,""x"""\r\n\'=1+1,-5') })
  it('names files', () => { expect(fileName(' Q1: Plan / notes ')).toBe('q1-plan-notes'); expect(fileName('../..')).toBe('untitled') })
})
describe('brand', () => { it('picks readable text and ignores bad colours', () => { expect(brandVars('#ffee00')['--on-accent']).toBe('#000000'); expect(brandVars('#0f6b56')['--on-accent']).toBe('#ffffff'); expect(brandVars('red;}')).toEqual({}) }) })
describe('regions', () => { it('guesses currency from region', () => { expect(localCurrency('de-DE')).toBe('EUR'); expect(localCurrency('en-GB')).toBe('GBP'); expect(localCurrency('en')).toBe('USD') }) })
