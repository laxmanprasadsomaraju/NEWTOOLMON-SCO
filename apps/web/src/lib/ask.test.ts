import { describe, expect, it } from 'vitest'
import { add, begin, best, placeOf, settle, shownOf, unfit, viasOf, withShown, type AskField } from './ask'
const f = (key: string, kind: string, o: Partial<AskField> = {}): AskField => ({ key, label: key, name: key, kind, group: kind !== 'number', sum: kind === 'number', place: kind === 'number' || kind === 'text' ? 'show' : 'group', usual: kind === 'number' ? 'sum' : 'count', ...o })
const ALL = [f('name', 'text'), f('minutes', 'number'), f('cost', 'number'), f('project_id', 'record'), f('date', 'date'), f('status', 'option'), f('project_id.company_id', 'record')], find = (k?: string) => ALL.find((x) => x.key === k), [name, minutes, cost, project, date, status, client] = ALL as [AskField, AskField, AskField, AskField, AskField, AskField, AskField]
const click = (...l: AskField[]) => l.reduce((q, x) => add(q, x, placeOf(q, x, find)), begin('time_entries'))
describe('building a question by clicks', () => {
  it('puts a field where it suits', () => {
    const q = click(project, minutes); expect(q.group_by).toEqual([{ field: 'project_id' }]); expect(shownOf(q)).toEqual([{ field: 'minutes' }]); expect(click(date).group_by).toEqual([{ field: 'date', bucket: 'month' }])
    expect(shownOf(click(name, status, minutes))).toHaveLength(3); expect(click(name, status).group_by).toEqual([]); expect(click(date, project, status, client).group_by).toHaveLength(3); expect(shownOf(click(date, project, status, client))).toEqual([{ field: 'project_id.company_id' }])
  })
  it('counts until a figure is chosen', () => { const q = click(project); expect(q.measure).toEqual({ agg: 'count' }); expect(shownOf(q)).toEqual([]); expect(shownOf(add(q, 'count', 'show'))).toEqual([{ agg: 'count' }]) })
  it('adds the same number again another way, and nothing else twice', () => { const q = click(project, minutes, minutes); expect(shownOf(q)).toEqual([{ field: 'minutes' }, { field: 'minutes', agg: 'avg' }]); expect(click(project, project).group_by).toHaveLength(1) })
  it('keeps one plain figure the way it always was', () => { expect(withShown(begin('x'), [{ agg: 'sum', field: 'a' }])).toEqual({ source: 'x', measure: { agg: 'sum', field: 'a' }, group_by: [] }) })
  it('picks a picture by itself', () => { expect([click(name), add(begin('x'), 'count', 'show'), click(project, minutes), click(date, minutes), click(date, project, minutes), click(date, project, status), click(project, status, minutes, cost)].map((q) => best(q, find))).toEqual(['table', 'number', 'bar', 'line', 'stacked_bar', 'pivot', 'table']) })
  it('keeps a chosen one while it can', () => { expect(settle('pie', click(project, minutes), find)).toBe('pie'); expect(settle('pie', click(project, minutes, cost), find)).toBe('bar'); expect(settle(null, click(project, minutes), find)).toBe('bar') })
  it('says what a picture lacks', () => { const q = click(project, minutes); expect(unfit('stacked_bar', q, find)).toMatch('second field'); expect(unfit('combo', q, find)).toMatch('second figure'); expect(unfit('stacked_bar', add(q, cost, 'show'), find)).toBeNull(); expect(unfit('number', q, find)).toMatch('without groups'); expect(unfit('calendar_heat', click(date), find)).toMatch('by day'); expect(unfit('pie', click(name), find)).toMatch('number') })
  it('knows the links on the way', () => { expect(viasOf('a')).toEqual([]); expect(viasOf('a.b.c')).toEqual(['a', 'a.b']); expect(viasOf('custom.size')).toEqual([]) })
})
