import { beforeEach, expect, it } from 'vitest'
import { addLocal, dropLocal, hide, keepFresh, overlay, pend, show, useOverlay } from './overlay'
import type { Item } from './types'
const row = (o: Partial<Item> = {}): Item => ({ id: 'a', board_id: 'b', group_id: 'g', parent_id: null, name: 'A', key: 'T-1', seq: 1, cells: { x: 1, y: 2 }, computed: {}, position: 1, version: 1, update_count: 0, file_count: 0, subitem_count: 0, created_at: '', created_by: null, updated_at: '1', ...o })
const see = (l: Item[], at = 0) => overlay(l, useOverlay.getState(), at, (i) => i.board_id === 'b')
beforeEach(() => useOverlay.setState({ ops: [], fresh: new Map(), added: new Map(), gone: new Set(), labels: new Map() }))
it('shows an edit at once, clears nulls, and rolls back when dropped', () => { const base = row(), done = pend([{ id: 'a', patch: { cells: { x: 9, y: null }, name: 'B' } }]); expect(see([base])[0]).toMatchObject({ name: 'B', cells: { x: 9 } }); expect('y' in see([base])[0]!.cells).toBe(false); done(); expect(see([base])[0]).toBe(base) })
it('keeps our newer copy over a stale refetch, but yields to newer server data', () => { keepFresh([row({ version: 3, name: 'mine' })]); expect(see([row({ version: 2 })])[0]!.name).toBe('mine'); expect(see([row({ version: 4, name: 'theirs' })])[0]!.name).toBe('theirs') })
it('shows created rows until the server list includes or postdates them', () => { addLocal(row({ id: 'n' })); expect(see([row()])).toHaveLength(2); expect(see([row(), row({ id: 'n' })])).toHaveLength(2); expect(see([row()], Date.now() + 1000)).toHaveLength(1); dropLocal('n'); expect(see([row()])).toHaveLength(1) })
it('hides deleted rows and brings them back', () => { hide(['a']); expect(see([row()])).toHaveLength(0); show(['a']); expect(see([row()])).toHaveLength(1) })
