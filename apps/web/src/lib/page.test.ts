import { expect, it } from 'vitest'
import { pattern } from './page'
it('names a page by its pattern', () => { expect(pattern('/projects/0b1c', { id: '0b1c' })).toBe('/projects/[id]'); expect(pattern('/home', {})).toBe('/home'); expect(pattern('/ontology/deals/7', { type: 'deals', id: '7' })).toBe('/ontology/[type]/[id]') })
