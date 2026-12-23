/** Reads CSV as people save it: quoted cells, either line ending, comma, semicolon or tab. */
export function parseCsv(text: string): { head: string[]; rows: string[][] } {
  const src = text.replace(/^\uFEFF/, ''), first = src.slice(0, src.search(/\r?\n|$/)), sep = [',', ';', '\t'].map((c) => [c, first.split(c).length] as const).sort((a, b) => b[1] - a[1])[0]![0]
  const all: string[][] = []; let row: string[] = [], cell = '', q = false
  for (let i = 0; i < src.length; i++) {
    const c = src[i]!
    if (q) { if (c === '"') { if (src[i + 1] === '"') { cell += '"'; i++ } else q = false } else cell += c }
    else if (c === '"' && !cell) q = true; else if (c === sep) { row.push(cell); cell = '' } else if (c === '\n' || c === '\r') { if (c === '\r' && src[i + 1] === '\n') i++; row.push(cell); all.push(row); row = []; cell = '' } else cell += c
  }
  if (cell || row.length) { row.push(cell); all.push(row) }
  const good = all.map((r) => r.map((c) => c.trim())).filter((r) => r.some(Boolean)); return { head: good[0] ?? [], rows: good.slice(1) }
}
export type Target = { key: string; label: string; required?: boolean }
const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '')
/** Matches columns to targets by name, so a sensible sheet needs no work. */
export function guess(head: string[], targets: Target[]): Record<string, number | null> {
  const taken = new Set<number>(), out: Record<string, number | null> = {}
  for (const exact of [true, false]) for (const t of targets) { if (out[t.key] != null) continue; const names = [norm(t.label), norm(t.key.replace(/^(role|value):/, ''))]; const i = head.findIndex((h, n) => !taken.has(n) && !!norm(h) && (exact ? names.includes(norm(h)) : names.some((x) => x.endsWith(norm(h)) && norm(h).length > 3))); if (i >= 0) { taken.add(i); out[t.key] = i } else out[t.key] ??= null }
  return out
}
export type BulkRow = { recipients: { role_key: string; name: string; email: string }[]; values: Record<string, string> }
export function toRows(rows: string[][], map: Record<string, number | null>, roles: { key: string }[]): BulkRow[] {
  const at = (r: string[], k: string) => (map[k] == null ? '' : r[map[k]!] ?? '')
  return rows.map((r) => ({ recipients: roles.map((x) => ({ role_key: x.key, name: at(r, `role:${x.key}.name`), email: at(r, `role:${x.key}.email`) })), values: Object.fromEntries(Object.keys(map).filter((k) => k.startsWith('value:') && at(r, k)).map((k) => [k.slice(6), at(r, k)])) }))
}
