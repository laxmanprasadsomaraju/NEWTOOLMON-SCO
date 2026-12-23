import { expect, it } from 'vitest'
import { browseColumns, canCreateHere, csvValue, titleOf } from './browse'
import type { Field, Resource } from './data'
const f = (name: string, type: Field['type'], required = false): Field => ({ name, type, required, readonly: false })
const r = { key: 'deals', singular: 'deal', label: 'Deals', module: 'crm', icon: 'x', title: 'name', sort: 'name', can_write: true, fields: [f('notes', 'long'), f('value', 'money'), f('name', 'text', true), f('stage_id', 'ref', true), f('data', 'json')] } as Resource
it('puts the title and required fields first and leaves out long values', () => expect(browseColumns(r)).toEqual(['name', 'stage_id', 'value']))
it('refuses forms for types that need JSON', () => { expect(canCreateHere(r)).toBe(true); expect(canCreateHere({ ...r, fields: [f('measure', 'json', true)] })).toBe(false); expect(canCreateHere({ ...r, can_write: false })).toBe(false) })
it('names records and flattens values', () => { expect(titleOf(r, { id: '1', name: 'Site' })).toBe('Site'); expect(titleOf({ ...r, title: 'id' }, { id: '1' })).toBe('Deal'); expect(csvValue(r.fields[4]!, { id: '1', data: { a: 1 } })).toBe('{"a":1}'); expect(csvValue(r.fields[3]!, { id: '1', stage_id: 'x', _labels: { stage_id: 'Won' } })).toBe('Won') })
