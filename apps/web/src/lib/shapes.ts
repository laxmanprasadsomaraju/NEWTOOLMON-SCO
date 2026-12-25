/** Rectangles whose areas follow the values, kept as square as they can be. Values are largest first. */
export type Cell = { x: number; y: number; w: number; h: number }
export function squares(values: number[], w: number, h: number): Cell[] {
  const sum = values.reduce((a, b) => a + b, 0), out: Cell[] = []; if (!(sum > 0) || w <= 0 || h <= 0) return values.map(() => ({ x: 0, y: 0, w: 0, h: 0 }))
  const k = (w * h) / sum; let x = 0, y = 0, i = 0
  const worst = (row: number[], side: number) => { const s = row.reduce((a, b) => a + b, 0); return Math.max(...row.map((a) => Math.max((side * side * a) / (s * s), (s * s) / (side * side * a)))) }
  while (i < values.length) {
    const side = Math.min(w, h), row = [values[i]! * k]; let n = i + 1
    while (n < values.length && values[n]! > 0 && worst([...row, values[n]! * k], side) <= worst(row, side)) row.push(values[n++]! * k)
    const thick = side > 0 ? row.reduce((a, b) => a + b, 0) / side : 0; let at = 0
    for (const a of row) { const len = thick > 0 ? a / thick : 0; out.push(w >= h ? { x, y: y + at, w: thick, h: len } : { x: x + at, y, w: len, h: thick }); at += len }
    if (w >= h) { x += thick; w -= thick } else { y += thick; h -= thick } i = n
  }
  return out
}
