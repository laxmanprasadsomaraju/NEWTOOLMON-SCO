import { describe, expect, it } from 'vitest'
import { address, LANGUAGES, listFor, operations, snippet, type Doc } from './snippets'
const doc: Doc = { tags: [], paths: { '/r/deals/{id}': { patch: { operationId: 'x', tags: ['Deals'], parameters: [{ name: 'id', in: 'path' }, { name: 'format', in: 'query' }], requestBody: { content: { 'application/json': { example: { name: 'A' } } } } }, get: { operationId: 'y' } } } }
describe('calls in many languages', () => {
  it('reads the description', () => expect(operations(doc).map((o) => [o.id, o.tag, o.hasBody])).toEqual([['GET /r/deals/{id}', '', false], ['PATCH /r/deals/{id}', 'Deals', true]]))
  it('fills in the address and leaves open blanks readable', () => { const op = operations(doc)[1]!; expect(address(op, { id: 'a/b', format: 'csv' })).toBe('/r/deals/a%2Fb?format=csv'); expect(address(op, {})).toBe('/r/deals/{id}'); expect(listFor(op, [])).toBe('/r/deals?limit=1') })
  it('quotes what each language would trip over', () => {
    const body = JSON.stringify({ note: `it's "50 %" \\ #{x} $y \`z\` '''` })
    for (const l of LANGUAGES) { const s = snippet(l, { method: 'POST', url: 'https://x.example/api/v1/r/deals', path: '/r/deals', body }); expect(s).toContain('https://x.example/api/v1/r/deals'); expect(s).toContain('ks_pat_YOUR_TOKEN') }
    expect(snippet('curl', { method: 'POST', url: 'u', path: '/', body: `{"a":"it's"}` })).toContain(`'{"a":"it'\\''s"}'`); expect(snippet('Ruby', { method: 'POST', url: 'u', path: '/', body: '#{x}' })).toContain('\\#{x}'); expect(snippet('Go', { method: 'POST', url: 'u', path: '/', body: '`' })).toContain('NewReader("`")')
  })
})
