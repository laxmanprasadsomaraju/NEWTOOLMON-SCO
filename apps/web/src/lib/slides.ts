import { compact, type Box } from './grid'
/** Splits a dashboard into screens: a heading starts a new one, and none is taller than `most` rows. Tiles are never cut. */
export function slides(boxes: Box[], heading: (id: string) => boolean, most = 9): Box[][] {
  const out: Box[][] = [], all = compact(boxes).sort((a, b) => a.y - b.y || a.x - b.x); let now: Box[] = []
  for (const b of all) { const top = now[0]?.y ?? b.y, fits = Math.max(...now.map((x) => x.y + x.h), b.y + b.h) - top <= most, side = now.some((x) => x.y < b.y + b.h && b.y < x.y + x.h); if (now.length && ((heading(b.id) && !side) || (!fits && !side) || (!fits && now.length > 1 && b.y > top))) { out.push(now); now = [] } now.push(b) }
  if (now.length) out.push(now)
  return out.map((s) => { const top = Math.min(...s.map((b) => b.y)); return s.map((b) => ({ ...b, y: b.y - top })) })
}
