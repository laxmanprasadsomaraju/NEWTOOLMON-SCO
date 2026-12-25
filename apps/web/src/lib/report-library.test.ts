import { expect, it } from 'vitest'
import { AREAS, LIBRARY, ready, search } from './report-library'
import { missing } from './widgets'
it('every ready-made report is complete, unique and in an area', () => { for (const r of LIBRARY) { expect(AREAS).toContain(r.area); if (r.settings) { expect(missing(r.type, r.settings), r.key).toBeNull(); expect(r.how, r.key).toMatch(/^[A-Z].{20,}\.$/) } } expect(new Set(LIBRARY.map((r) => r.href)).size).toBe(LIBRARY.length); expect(AREAS.every((a) => LIBRARY.some((r) => r.area === a))).toBe(true) })
it('dated reports say which date they go by', () => { for (const r of LIBRARY) if (r.settings?.filters?.period) expect(r.settings.date_field, r.key).toBeTruthy() })
it('finds by any words, in any order', () => { expect(search(LIBRARY, 'person overdue').map((r) => r.key)).toEqual(['overdue-by-person']); expect(search(LIBRARY, 'zzz')).toEqual([]); expect(ready('nope')).toBeUndefined() })
