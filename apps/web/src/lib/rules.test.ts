import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { around, contrast, inkOn, linesOf, mix, painter, paletteOf, places, seats, thin, ticks, visible, written, type Look, type Mark, type PageLook } from './look'
import { arrange, byName, type TableView } from './arrange'
import { squares } from './shapes'
import { bucketLabel, fillTime, toChart, type Bucket, type Result } from './widgets'
import { halves } from '@/components/charts'

/** The rules of `docs/CHARTS.md`, as cases the engine's own drawings are held to as well (`crates/charts/tests/rules.rs`). With RULES=write the answers are written down anew. */
const FILE = join(process.cwd(), '../../crates/charts/tests/rules.json'), near = (v: unknown): unknown => (typeof v === 'number' ? +v.toPrecision(8) : Array.isArray(v) ? v.map(near) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, near(x)])) : v)
type Args = never[]
const RULES: Record<string, (...a: Args) => unknown> = {
  palette: (l: Look, dark: boolean) => paletteOf(l, dark), seats: (l: Look, dark: boolean) => seats(l, dark), contrast, ink_on: inkOn, visible: (c: string, dark: boolean) => visible(c, dark), mix,
  written: (v: unknown, f: string | null, c: string, n: Look['number'] | null, short: boolean) => written(v, f ?? undefined, c, n ?? undefined, short).replace(/\s/g, ' '),
  ticks: (a: number, b: number, n: number, f: string | null, whole: boolean) => ticks(a, b, n, f ?? undefined, whole), around: (a: number, b: number, n: number, f: string | null, whole: boolean) => around(a, b, n, f ?? undefined, whole),
  places: (raws: string[], slots: unknown[], size: number) => Object.fromEntries([...places(raws, slots, size)].sort()), lines: linesOf, squares, halves: (t: string, room: number) => halves(t, room) ?? null, bucket: bucketLabel,
  paint: (l: Look, page: PageLook, dark: boolean, byGroup: boolean, m: Mark) => painter(l, page, dark, byGroup)(m),
  chart: (d: Result, groups: string[], most: number) => { const c = toChart(d, groups, (g, v, r) => String(r[`${g}_label`] ?? v ?? 'None'), most); return { rows: c.rows.map(({ label, _raw, _color: _, _other, ...v }) => ({ label, raw: _raw, ...(_other ? { other: _other } : {}), vals: v })), series: c.series.map(({ key, label, color }) => ({ key, label, color })) } },
  arrange: (cols: { key: string; numeric?: boolean }[], rows: Record<string, unknown>[], t: TableView) => arrange(cols, rows.length, (k, i) => rows[i]![k], (k, i) => String(rows[i]![k] ?? ''), t).map((p) => [p.title, p.rows]), by_name: (a: string, b: string) => Math.sign(byName(a, b)),
  thin: (l: (number | null)[][], most: number) => thin(l[0]!.length, l, most),
  fill: (keys: string[], b: string) => fillTime(keys.map((k) => ({ _raw: k })), b as Bucket, {}).map((r) => r._raw),
}
it('answers every case the way the engine does', () => {
  const cases = JSON.parse(readFileSync(FILE, 'utf8')) as { rule: string; in: Args; out?: unknown }[]; expect(cases.length).toBeGreaterThan(60)
  if (process.env.RULES === 'write') writeFileSync(FILE, `[\n${cases.map((c) => `  ${JSON.stringify({ rule: c.rule, in: c.in, out: near(RULES[c.rule]!(...c.in)) })}`).join(',\n')}\n]\n`)
  else for (const c of cases) expect(near(RULES[c.rule]!(...c.in)), JSON.stringify(c)).toEqual(c.out)
})
