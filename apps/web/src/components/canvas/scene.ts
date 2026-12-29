/** What a canvas stores: the drawing and its images, never personal state such as zoom or selection. */
export type Scene = { elements: readonly { id: string; type: string; version: number; versionNonce?: number; index?: string | null; isDeleted?: boolean; text?: string; fileId?: string | null }[]; appState?: { viewBackgroundColor?: string; gridModeEnabled?: boolean }; files?: Record<string, unknown> }
/** Changes whenever the drawing does, but not when someone only pans or selects. */
export const signature = (s: Pick<Scene, 'elements' | 'appState'>) => `${s.elements.length}:${s.elements.reduce((n, e) => n + e.version, 0)}:${s.appState?.viewBackgroundColor ?? ''}:${!!s.appState?.gridModeEnabled}`
export function toStored(s: Scene): Scene {
  const elements = s.elements.filter((e) => !e.isDeleted), used = new Set(elements.map((e) => e.fileId).filter(Boolean))
  return { elements, appState: { viewBackgroundColor: s.appState?.viewBackgroundColor, gridModeEnabled: s.appState?.gridModeEnabled }, files: Object.fromEntries(Object.entries(s.files ?? {}).filter(([id]) => used.has(id))) }
}
export const sceneText = (s: Scene) => s.elements.filter((e) => !e.isDeleted && e.text).map((e) => e.text).join('\n')

type El = Scene['elements'][number]
const same = (a?: El, b?: El) => !!a && !!b && a.version === b.version && a.versionNonce === b.versionNonce
/**
 * Two people changed one drawing: both changes, shape by shape. When both changed the same shape the later version wins, as everybody works
 * it out the same way; one that is being drawn or written in right now (`held`) stays as it is here. A change wins over a removal.
 */
export function mergeScene(base: Scene | null, mine: Scene, theirs: Scene | null, held: ReadonlySet<string> = new Set()): Scene {
  const by = (s: Scene | null) => new Map((s?.elements ?? []).filter((e) => !e.isDeleted).map((e) => [e.id, e])), b = by(base), m = by(mine), t = by(theirs), out: El[] = []
  for (const id of new Set([...t.keys(), ...m.keys()])) {
    const was = b.get(id), a = m.get(id), c = t.get(id)
    if (a && c) out.push(same(a, c) || held.has(id) || same(was, c) ? a : same(was, a) || c.version > a.version || (c.version === a.version && (c.versionNonce ?? 0) < (a.versionNonce ?? 0)) ? c : a)
    else { const left = (a ?? c)!; if (!was || !same(was, left) || held.has(id)) out.push(left) }
  }
  // The order on top of each other travels in `index`.
  if (out.every((e) => e.index)) out.sort((x, y) => (x.index! < y.index! ? -1 : x.index! > y.index! ? 1 : x.id < y.id ? -1 : 1))
  const pick = <K extends 'viewBackgroundColor' | 'gridModeEnabled'>(k: K) => { const v = mine.appState?.[k]; return v === base?.appState?.[k] ? theirs?.appState?.[k] : v }
  return { elements: out, appState: { viewBackgroundColor: pick('viewBackgroundColor'), gridModeEnabled: pick('gridModeEnabled') }, files: { ...theirs?.files, ...mine.files } }
}
export const equal = (a: Scene, b: Scene | null) => { const t = new Map((b?.elements ?? []).map((e) => [e.id, e])); return a.elements.length === t.size && a.elements.every((e) => same(e, t.get(e.id))) && a.appState?.viewBackgroundColor === b?.appState?.viewBackgroundColor && !!a.appState?.gridModeEnabled === !!b?.appState?.gridModeEnabled }
