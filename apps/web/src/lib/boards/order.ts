/** Fractional ordering: a move writes one row, unless neighbours have run out of room between them. */
export type Placed = { id: string; position: number }
/** Positions for `moving` (in order) inserted before index `at` of `rest`. Returns extra rows when the list needs renumbering. */
export function place(rest: Placed[], moving: string[], at: number): Placed[] {
  const lo = rest[at - 1]?.position, hi = rest[at]?.position, n = moving.length
  if (lo === undefined || hi === undefined) return moving.map((id, i) => ({ id, position: hi === undefined ? (lo ?? 0) + 1024 * (i + 1) : hi - 1024 * (n - i) }))
  const step = (hi - lo) / (n + 1); if (step > 1e-6) return moving.map((id, i) => ({ id, position: lo + step * (i + 1) }))
  const all = [...rest.slice(0, at).map((r) => r.id), ...moving, ...rest.slice(at).map((r) => r.id)]; return all.map((id, i) => ({ id, position: (i + 1) * 1024 }))
}
