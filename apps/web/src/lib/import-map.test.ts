import { describe, expect, it } from 'vitest'
import type { Resource } from './data'
import { ambiguousDates, setColumn, start, tableProblem, toMapping, type Job } from './import-map'
const job = { id: '1', source: 'csv', status: 'draft', tables: [{ name: 'Tasks', rows: 2, suggested_target: 'board', columns: [{ name: 'Title', suggested_target: 'name' }, { name: 'State', suggested_target: 'new', suggested_type: 'status' }] }, { name: 'Notes', rows: 1, suggested_target: 'skip', columns: [] }], people: [{ value: 'Ana', user_id: null }] } as Job
describe('import mapping', () => {
  it('starts from the suggestions and sends only what is on', () => { const p = start(job); expect(p.tables.Notes!.on).toBe(false); expect(toMapping(p)).toEqual({ people: { Ana: null }, tables: { Tasks: { target: 'board', board_name: 'Tasks', columns: { Title: { target: 'name' }, State: { target: 'new', type: 'status' } } } } }) })
  it('keeps single-use targets single', () => { const t = setColumn(start(job).tables.Tasks!, 'State', { target: 'name' }); expect(t.columns.Title).toEqual({ target: 'skip' }) })
  it('says what blocks a table', () => { const t = start(job).tables.Tasks!; expect(tableProblem('Tasks', t)).toBeNull(); expect(tableProblem('Tasks', setColumn(t, 'Title', { target: 'skip' }))).toMatch(/item name/); expect(tableProblem('Tasks', { ...t, target: 'companies' }, { singular: 'company', fields: [{ name: 'industry', type: 'text', required: true, readonly: false }] } as Resource)).toMatch(/Industry.*company/) })
  it('spots dates that could be read two ways', () => { const t = (s: string) => ({ name: '', rows: 1, suggested_target: 'board', columns: [{ name: 'd', suggested_target: 'new', sample: [s] }] }); expect(ambiguousDates(t('03/04/2025'))).toBe(true); expect(ambiguousDates(t('23/04/2025'))).toBe(false); expect(ambiguousDates(t('2025-03-04'))).toBe(false) })
})
