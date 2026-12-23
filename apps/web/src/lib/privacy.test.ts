import { expect, it } from 'vitest'
import { clockText, dueText, recordFromLink } from './privacy'
it('says how long is left', () => {
  const t = new Date(2026, 0, 10, 23, 30); expect([dueText('2026-01-10', t), dueText('2026-01-11', t), dueText('2026-02-09', t), dueText('2026-01-08', t)]).toEqual(['Due today', 'Due tomorrow', '30 days left', '2 days late'])
  const n = Date.parse('2026-01-01T00:00:00Z'); expect([clockText('2026-01-04T00:00:00Z', n), clockText('2026-01-01T01:30:00Z', n), clockText('2025-12-31T00:00:00Z', n)]).toEqual(['72 hours left', '1 hour left', '24 hours late'])
})
it('reads a record from its address', () => {
  const id = '3f2b8c1e-0a4d-4c7e-9b1a-2d3e4f5a6b7c'
  expect(recordFromLink(`https://x.test/boards/${id}?item=${id}`)).toEqual({ object_type: 'items', object_id: id }); expect(recordFromLink(`/r/contacts/${id}`)).toEqual({ object_type: 'contacts', object_id: id }); expect(recordFromLink(` https://x.test/documents/${id} `)).toEqual({ object_type: 'documents', object_id: id })
  for (const bad of ['', 'hello', `/settings/${id}`, '/r/contacts/new', '/boards']) expect(recordFromLink(bad)).toBeNull()
})
