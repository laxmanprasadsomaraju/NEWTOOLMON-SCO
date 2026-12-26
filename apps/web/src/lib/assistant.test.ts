import { describe, expect, it } from 'vitest'
import { blocks, dollars, hereOf, inlines, marks, placed, shown } from './assistant'
const ID = '11111111-2222-3333-4444-555555555555'
describe('assistant', () => {
  it('knows what the open page is about', () => {
    expect(hereOf(`/companies/${ID}?tab=files`)).toEqual({ path: `/companies/${ID}?tab=files`, type: 'company', id: ID }); expect(hereOf(`/deals?deal=${ID}`)).toMatchObject({ type: 'deal', id: ID }); expect(hereOf('/reports/margin?from=2026-01-01')).toEqual({ path: '/reports/margin?from=2026-01-01' })
  })
  it('never makes a link or a picture that leads outside', () => {
    const l = inlines(`See [Acme](company:${ID}) [S1, S2], ![x](https://evil.example/p.png?d=1) and [here](https://evil.example) or [this](javascript:alert(1)) <img src=x>`)
    expect(l.filter((x) => x.t === 'record')).toEqual([{ t: 'record', s: 'Acme', type: 'company', id: ID }]); expect(l).toContainEqual({ t: 'source', n: [1, 2] }); expect(l.every((x) => ['text', 'record', 'source'].includes(x.t))).toBe(true)
    expect(l.map((x) => ('s' in x ? x.s : '')).join('')).toContain('here (https://evil.example)')
  })
  it('reads the parts of an answer', () => {
    expect(blocks('Two lines\ntogether\n\n## Then\n- one\n- two\n  more\n\n3. three\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n\n```\n**x**\n```')).toEqual([{ t: 'p', s: 'Two lines\ntogether' }, { t: 'h', s: 'Then' }, { t: 'ul', items: ['one', 'two more'], start: undefined }, { t: 'ol', items: ['three'], start: 3 }, { t: 'table', head: ['A', 'B'], rows: [['1', '2']] }, { t: 'code', s: '**x**' }])
    expect(blocks('- a\n1. b')).toHaveLength(2); expect(inlines('**12,400** *now* 2*3*4')).toEqual([{ t: 'bold', s: '12,400' }, { t: 'text', s: ' ' }, { t: 'em', s: 'now' }, { t: 'text', s: ' 2*3*4' }])
  })
  it('marks only the figures that were found nowhere', () => {
    expect(marks('It is 12,500, not 112,500 or 12,500.5.', ['12,500']).filter((m) => m.bad)).toHaveLength(1); expect(marks('35% of 35', ['35%']).filter((m) => m.bad).map((m) => m.s)).toEqual(['35%']); expect(marks('x', [])).toEqual([{ s: 'x', bad: false }])
  })
  it('shows any result as a table', () => {
    const s = shown({ data: [{ id: ID, stage_id: ID, _labels: { stage_id: 'Won' }, name: 'Site', value: 5, org_id: ID, meta: {} }], total: 1 }); expect(s.cols.map((c) => c.key)).toEqual(['name', 'stage_id', 'value']); expect(s.total).toBe(1)
    expect(shown({ columns: [{ key: 'v', label: 'Value', format: 'money' }], rows: [{ v: 3 }] }).cols).toEqual([{ key: 'v', label: 'Value', format: 'money' }]); expect(shown({ name: 'Acme', value: 3, x: null }).facts).toEqual([['name', 'Acme'], ['value', 3]]); expect(shown({ ages: [{ k: 1 }, { k: 2 }], late: [{ id: ID, number: 'INV-1' }] }).cols.map((c) => c.key)).toEqual(['number']); expect(shown('text').rows).toEqual([])
  })
  it('places parts that say nothing about where they go', () => {
    expect(placed([{ type: 'number' }, { type: 'number' }, { type: 'bar', w: 8 }, { type: 'line', w: 12, h: 5 }]).map((p) => [p.x, p.y, p.w, p.h])).toEqual([[0, 0, 3, 2], [3, 0, 3, 2], [0, 2, 8, 4], [0, 6, 12, 5]]); expect(placed(null)).toEqual([])
  })
  it('writes costs so that small ones can be read', () => { expect([dollars('0'), dollars(0.0123), dollars(1234.5), dollars(null)]).toEqual(['$0.00', '$0.0123', '$1,234.50', '–']) })
})
