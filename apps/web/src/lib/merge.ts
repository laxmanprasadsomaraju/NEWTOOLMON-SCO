/**
 * Several people in one text. Each save is made on a version, so two people may start from the same `base`.
 * `merge` brings both results together: blocks first, then letters inside a block that both changed.
 * Whatever somebody wrote stays, also when somebody else removed the block around it.
 * `steps` turns one text into another with the smallest changes, so that a cursor stays where it was.
 */
import { Fragment, Mark, Node, Slice, type NodeType } from '@tiptap/pm/model'
import { ReplaceStep, type Transform } from '@tiptap/pm/transform'

/** For each entry of `a`, its partner in `b`, or -1. Partners never cross. */
export function lcs<T>(a: T[], b: T[], same: (x: T, y: T) => boolean): number[] {
  const out = new Array<number>(a.length).fill(-1); let s = 0, e = 0
  while (s < a.length && s < b.length && same(a[s]!, b[s]!)) { out[s] = s; s++ }
  while (e < a.length - s && e < b.length - s && same(a[a.length - 1 - e]!, b[b.length - 1 - e]!)) { out[a.length - 1 - e] = b.length - 1 - e; e++ }
  const n = a.length - s - e, m = b.length - s - e; if (!n || !m || n * m > 4_000_000) return out // too much at once counts as rewritten
  const w = m + 1, t = new Uint32Array((n + 1) * w)
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) t[i * w + j] = same(a[s + i]!, b[s + j]!) ? t[(i + 1) * w + j + 1]! + 1 : Math.max(t[(i + 1) * w + j]!, t[i * w + j + 1]!)
  for (let i = 0, j = 0; i < n && j < m;) if (same(a[s + i]!, b[s + j]!)) { out[s + i] = s + j; i++; j++ } else if (t[(i + 1) * w + j]! >= t[i * w + j + 1]!) i++; else j++
  return out
}
const list = (n: Node): Node[] => { const out: Node[] = []; n.forEach((c) => { out.push(c) }); return out }
/** Could `b` be `a` after some editing? */
function akin(a: Node, b: Node): boolean {
  if (a.isLeaf || b.isLeaf ? a.type !== b.type : a.isTextblock ? !b.isTextblock : a.type !== b.type) return false
  const x = a.textContent, y = b.textContent; if (!x && !y) return true; if (!x || !y) return false
  let s = 0, e = 0; const least = Math.min(x.length, y.length); while (s < least && x[s] === y[s]) s++; while (e < least - s && x[x.length - 1 - e] === y[y.length - 1 - e]) e++
  if ((s + e) * 2 >= least) return true
  const pairs = (t: string) => { const m = new Map<string, number>(); for (let i = 0; i < t.length - 1; i++) { const k = t.slice(i, i + 2); m.set(k, (m.get(k) ?? 0) + 1) } return m }
  const p = pairs(x), q = pairs(y); let both = 0; for (const [k, n] of p) both += Math.min(n, q.get(k) ?? 0); return (2 * both) / (x.length + y.length - 2) > 0.5
}
/** Partners among blocks: the unchanged ones first, then between them those that were edited. */
function blocks(a: Node[], b: Node[]): number[] {
  const out = lcs(a, b, (x, y) => x.eq(y)); let i = 0, j = 0
  while (i <= a.length) {
    let k = i; while (k < a.length && out[k] === -1) k++; const end = k < a.length ? out[k]! : b.length
    if (k > i && end > j) { const part = lcs(a.slice(i, k), b.slice(j, end), akin); part.forEach((p, x) => { if (p >= 0) out[i + x] = j + p }) }
    i = k + 1; j = end + 1
  }
  return out
}
/** What was put in before entry 0, after entry 0, and so on. */
function added<T>(b: T[], at: number[]): T[][] { const out: T[][] = at.map(() => []); out.push([]); let j = 0; at.forEach((p, i) => { if (p < 0) return; while (j < p) out[i]!.push(b[j++]!); j = p + 1 }); while (j < b.length) out[at.length]!.push(b[j++]!); return out }
/** Walks along `base` and joins what two people did. `both` decides about an entry both still have, `gone` about one that somebody removed. */
function join<T>(base: T[], mine: T[], theirs: T[], find: (a: T[], b: T[]) => number[], eq: (x: T, y: T) => boolean, both: (b: T, m: T, t: T) => T[], gone: (b: T, left: T) => T[]): T[] {
  const m = find(base, mine), t = find(base, theirs), im = added(mine, m), it = added(theirs, t), out: T[] = []
  for (let i = 0; i <= base.length; i++) {
    const x = im[i]!, y = it[i]!; let s = 0; while (s < x.length && s < y.length && eq(x[s]!, y[s]!)) s++ // the same twice is meant once
    out.push(...y, ...x.slice(s)); if (i === base.length) break
    const b = base[i]!, mi = m[i]!, ti = t[i]!; if (mi >= 0 && ti >= 0) out.push(...both(b, mine[mi]!, theirs[ti]!)); else if (mi >= 0) out.push(...gone(b, mine[mi]!)); else if (ti >= 0) out.push(...gone(b, theirs[ti]!))
  }
  return out
}

/** A letter with its marks, or something inside a line such as a mention. */
type Bit = { c: string; node?: Node; marks: readonly Mark[] }
function bits(n: Node): Bit[] { const out: Bit[] = []; n.forEach((c) => { if (c.isText) for (const ch of c.text!) out.push({ c: ch, marks: c.marks }); else out.push({ c: '', node: c, marks: c.marks }) }); return out }
const alike = (a: Bit, b: Bit) => (a.node && b.node ? a.node.mark([]).eq(b.node.mark([])) : !a.node && !b.node && a.c === b.c)
/** Letters that stand in both by chance, between two changes, say nothing. */
function letters(a: Bit[], b: Bit[]): number[] {
  const out = lcs(a, b, alike); let s = 0
  while (s < a.length) {
    if (out[s] === -1) { s++; continue } let e = s + 1; while (e < a.length && out[e] === out[e - 1]! + 1) e++
    const before = s > 0 || out[s]! > 0, after = e < a.length || out[e - 1]! < b.length - 1; if (before && after && e - s < 3 && a.slice(s, e).every((x) => !x.node)) out.fill(-1, s, e); s = e
  }
  return out
}
const three = <T>(b: T, m: T, t: T, eq: (x: T, y: T) => boolean) => (eq(m, b) ? t : m)
function marks(b: readonly Mark[], m: readonly Mark[], t: readonly Mark[]): readonly Mark[] {
  if (Mark.sameSet(m, b)) return t; if (Mark.sameSet(t, b)) return m
  let out: readonly Mark[] = Mark.none; for (const x of t) if (x.isInSet(m) || !x.isInSet(b)) out = x.addToSet(out); for (const x of m) if (!x.isInSet(b)) out = x.addToSet(out); return out
}
function inline(l: Bit[], type: NodeType): Fragment {
  const out: Node[] = []; let text = '', on: readonly Mark[] = Mark.none; const put = () => { if (text) out.push(type.schema.text(text, on)); text = '' }
  for (const x of l) { const ms = type.allowedMarks(x.marks); if (x.node) { put(); out.push(x.node.mark(ms)); continue } if (!Mark.sameSet(ms, on)) { put(); on = ms } text += x.c } put(); return Fragment.fromArray(out)
}
function one(base: Node, mine: Node, theirs: Node): Node[] {
  if (mine.eq(theirs) || theirs.eq(base)) return [mine]; if (mine.eq(base)) return [theirs]
  const type = three(base.type, mine.type, theirs.type, (x, y) => x === y), from = type === mine.type ? mine : theirs, attrs: Record<string, unknown> = { ...from.attrs }
  if (mine.type === theirs.type) for (const k of Object.keys(attrs)) attrs[k] = three(base.attrs[k], mine.attrs[k], theirs.attrs[k], (x, y) => JSON.stringify(x) === JSON.stringify(y))
  const on = marks(base.marks, mine.marks, theirs.marks)
  try {
    if (base.isTextblock) { const l = join(bits(base), bits(mine), bits(theirs), letters, (x, y) => alike(x, y) && Mark.sameSet(x.marks, y.marks), (b, m, t) => [{ ...m, marks: marks(b.marks, m.marks, t.marks) }], () => []); return [type.createChecked(attrs, inline(l, type), on)] }
    const l = join(list(base), list(mine), list(theirs), blocks, (x, y) => x.eq(y), one, (b, left) => (left.eq(b) ? [] : [left])); if (!l.length && !type.validContent(Fragment.empty)) return []
    return [type.createChecked(attrs, l, on)]
  } catch { return [theirs, mine] } // they don't go together, so keep both
}
export function merge(base: Node, mine: Node, theirs: Node): Node { const r = one(base, mine, theirs); return r.length === 1 ? r[0]! : r.length ? base.type.create(null, Fragment.fromArray(r.flatMap(list))) : theirs }

/** Changes `tr.doc` into `to`, from the end to the start so that positions stay good. */
export function steps(tr: Transform, to: Node) {
  const first = tr.doc
  const swap = (from: number, end: number, l: Node[] | Fragment) => { const f = Array.isArray(l) ? Fragment.fromArray(l) : l; if (from !== end || f.size) tr.step(new ReplaceStep(from, end, new Slice(f, 0, 0))) }
  const walk = (a: Node, b: Node, start: number) => {
    if (a.isTextblock) {
      const x = bits(a), y = bits(b), at = letters(x, y), size = (z: Bit) => (z.node ? z.node.nodeSize : z.c.length), pos: number[] = [start]; for (const z of x) pos.push(pos[pos.length - 1]! + size(z)); let j = y.length
      for (let i = x.length; i >= 0;) {
        let k = i; while (k > 0 && at[k - 1] === -1) k--; const p = k > 0 ? at[k - 1]! + 1 : 0; swap(pos[k]!, pos[i]!, inline(y.slice(p, j), b.type)); if (!k) break
        i = k - 1; j = p - 1; const u = x[i]!, v = y[j]!; if (!Mark.sameSet(u.marks, v.marks)) { if (u.node) swap(pos[i]!, pos[i + 1]!, [v.node!]); else { for (const m of u.marks) if (!m.isInSet(v.marks)) tr.removeMark(pos[i]!, pos[i + 1]!, m); for (const m of v.marks) if (!m.isInSet(u.marks)) tr.addMark(pos[i]!, pos[i + 1]!, m) } }
      }
      return
    }
    const x = list(a), y = list(b), at = blocks(x, y), pos: number[] = [start]; for (const z of x) pos.push(pos[pos.length - 1]! + z.nodeSize); let j = y.length
    for (let i = x.length; i >= 0;) {
      let k = i; while (k > 0 && at[k - 1] === -1) k--; const p = k > 0 ? at[k - 1]! + 1 : 0; swap(pos[k]!, pos[i]!, y.slice(p, j)); if (!k) break
      i = k - 1; j = p - 1; const u = x[i]!, v = y[j]!; if (u.eq(v)) continue
      if (u.isLeaf) { swap(pos[i]!, pos[i + 1]!, [v]); continue }
      walk(u, v, pos[i]! + 1); if (!u.sameMarkup(v)) tr.setNodeMarkup(pos[i]!, v.type, v.attrs, v.marks)
    }
  }
  const n = tr.steps.length; try { walk(first, to, 0) } catch { /* below */ }
  if (!tr.doc.eq(to) && (tr.steps.length > n || !first.eq(to))) swap(0, tr.doc.content.size, to.content)
}
