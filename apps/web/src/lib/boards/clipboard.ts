/** Spreadsheet clipboard format: tab-separated, quotes around cells that contain tabs, quotes or line breaks. */
export function parseTsv(text: string): string[][] {
  const rows: string[][] = [[]]; let cell = '', quoted = false; const s = text.replace(/\r\n?/g, '\n')
  for (let i = 0; i < s.length; i++) {
    const ch = s[i]!
    if (quoted) { if (ch === '"') { if (s[i + 1] === '"') { cell += '"'; i++ } else quoted = false } else cell += ch }
    else if (ch === '"' && cell === '' && closes(s, i)) quoted = true
    else if (ch === '\t') { rows.at(-1)!.push(cell); cell = '' }
    else if (ch === '\n') { rows.at(-1)!.push(cell); cell = ''; rows.push([]) }
    else cell += ch
  }
  rows.at(-1)!.push(cell)
  if (rows.length > 1 && rows.at(-1)!.length === 1 && rows.at(-1)![0] === '') rows.pop()
  return rows
}
/** A leading quote only opens a quoted cell if a matching quote ends one; `"Hello" she said` is plain text. */
function closes(s: string, i: number) { for (let j = i + 1; j < s.length; j++) if (s[j] === '"') { if (s[j + 1] === '"') j++; else return j + 1 === s.length || s[j + 1] === '\t' || s[j + 1] === '\n' } return false }
export const toTsv = (rows: string[][]) => rows.map((r) => r.map((c) => (/[\t\n"]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join('\t')).join('\n')
/**
 * Where each pasted cell lands. A single copied value fills the whole selection; a smaller block tiles when the
 * selection is an exact multiple of it; otherwise the block is written once from the top-left corner.
 */
export function pasteTargets(data: string[][], sel: { row: number; col: number; rows: number; cols: number }, limit: { rows: number; cols: number }): { row: number; col: number; text: string }[] {
  const h = data.length, w = Math.max(...data.map((r) => r.length)), out: { row: number; col: number; text: string }[] = []
  const tile = sel.rows % h === 0 && sel.cols % w === 0, H = tile ? sel.rows : h, W = tile ? sel.cols : w
  for (let r = 0; r < H && sel.row + r < limit.rows; r++) for (let c = 0; c < W && sel.col + c < limit.cols; c++) { const t = data[r % h]![c % w]; if (t !== undefined) out.push({ row: sel.row + r, col: sel.col + c, text: t }) }
  return out
}
