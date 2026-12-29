import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from './api'
import { Autosaver, type SaveState } from './autosave'
type D = { title: string; body: string }
beforeEach(() => { vi.useFakeTimers() }); afterEach(() => { vi.useRealTimers() })
function setup(send: (p: Partial<D>, v: number) => Promise<{ version: number }>) { const seen: SaveState[] = []; const s = new Autosaver<D>(1, vi.fn(send), (x) => seen.push(x), 100); return { s, seen } }
describe('autosave', () => {
  it('merges quick edits into one save and moves to the new version', async () => {
    const calls: unknown[] = []; const { s, seen } = setup(async (p, v) => { calls.push([p, v]); return { version: v + 1 } })
    s.change({ title: 'a' }); s.change({ title: 'ab', body: 'x' }); await vi.advanceTimersByTimeAsync(100)
    expect(calls).toEqual([[{ title: 'ab', body: 'x' }, 1]]); expect(s.version).toBe(2); expect(seen.at(-1)).toBe('saved'); expect(s.dirty).toBe(false)
  })
  it('never has two saves in flight, and still sends edits made meanwhile', async () => {
    const done: ((v: { version: number }) => void)[] = [], calls: unknown[] = []; const { s } = setup((p, v) => { calls.push([p, v]); return new Promise((r) => done.push(r)) })
    s.change({ title: 'a' }); await vi.advanceTimersByTimeAsync(100); s.change({ title: 'b' }); await vi.advanceTimersByTimeAsync(500); expect(calls).toHaveLength(1)
    done[0]!({ version: 2 }); await vi.advanceTimersByTimeAsync(500); expect(calls[1]).toEqual([{ title: 'b' }, 2]); done[1]!({ version: 3 }); await vi.advanceTimersByTimeAsync(0); expect(s.state).toBe('saved')
  })
  it('stops on conflict, keeps later edits, then saves over the newer version on request', async () => {
    const calls: unknown[] = []; let fail = true; const { s } = setup(async (p, v) => { calls.push([p, v]); if (fail) throw new ApiError(409, 'conflict', 'x'); return { version: v + 1 } })
    s.change({ title: 'mine' }); await vi.advanceTimersByTimeAsync(100); expect(s.state).toBe('conflict'); s.change({ body: 'more' }); await vi.advanceTimersByTimeAsync(1000); expect(calls).toHaveLength(1)
    fail = false; await s.keepMine(7); expect(calls[1]).toEqual([{ title: 'mine', body: 'more' }, 7]); expect(s.version).toBe(8)
  })
  it('can take the server version instead', async () => { const { s } = setup(async () => { throw new ApiError(409, 'conflict', 'x') }); s.change({ title: 'mine' }); await vi.advanceTimersByTimeAsync(100); s.takeTheirs(9); expect(s.dirty).toBe(false); expect(s.version).toBe(9) })
  it('retries outages but not refusals', async () => {
    let n = 0; const a = setup(async (_p, v) => { if (!n++) throw new ApiError(0, 'offline', 'offline'); return { version: v + 1 } }); a.s.change({ title: 'a' }); await vi.advanceTimersByTimeAsync(100); expect(a.s.state).toBe('error'); await vi.advanceTimersByTimeAsync(8000); expect(a.s.state).toBe('saved')
    let m = 0; const b = setup(async () => { m++; throw new ApiError(403, 'forbidden', 'locked') }); b.s.change({ title: 'a' }); await vi.advanceTimersByTimeAsync(60_000); expect(m).toBe(1); expect(b.s.dirty).toBe(true)
  })
  it('goes on by itself when others saved first and their text can be joined', async () => {
    const calls: unknown[] = []; const { s } = setup(async (p, v) => { calls.push([p, v]); if (v < 4) throw new ApiError(409, 'conflict', 'x'); return { version: v + 1 } }); s.onStale = async () => ({ version: 4, patch: { body: 'theirs and mine' } })
    s.change({ body: 'mine' }); await vi.advanceTimersByTimeAsync(300); expect(calls).toEqual([[{ body: 'mine' }, 1], [{ body: 'theirs and mine' }, 4]]); expect(s.state).toBe('saved'); expect(s.version).toBe(5)
    s.onStale = async () => null; s.version = 2; s.change({ body: 'x' }); await vi.advanceTimersByTimeAsync(100); expect(s.state).toBe('conflict')
  })
  it('with others around, saves while somebody keeps typing', async () => {
    let n = 0; const { s } = setup(async (_p, v) => { n++; return { version: v + 1 } }); const type = async () => { for (let i = 0; i < 30; i++) { s.change({ body: String(i) }); await vi.advanceTimersByTimeAsync(20) } }
    await type(); expect(n).toBe(0); s.live = true; await type(); expect(n).toBeGreaterThan(3)
  })
})
