/** What a canvas stores: the drawing and its images, never personal state such as zoom or selection. */
export type Scene = { elements: readonly { type: string; version: number; isDeleted?: boolean; text?: string; fileId?: string | null }[]; appState?: { viewBackgroundColor?: string; gridModeEnabled?: boolean }; files?: Record<string, unknown> }
/** Changes whenever the drawing does, but not when someone only pans or selects. */
export const signature = (s: Pick<Scene, 'elements' | 'appState'>) => `${s.elements.length}:${s.elements.reduce((n, e) => n + e.version, 0)}:${s.appState?.viewBackgroundColor ?? ''}:${!!s.appState?.gridModeEnabled}`
export function toStored(s: Scene): Scene {
  const elements = s.elements.filter((e) => !e.isDeleted), used = new Set(elements.map((e) => e.fileId).filter(Boolean))
  return { elements, appState: { viewBackgroundColor: s.appState?.viewBackgroundColor, gridModeEnabled: s.appState?.gridModeEnabled }, files: Object.fromEntries(Object.entries(s.files ?? {}).filter(([id]) => used.has(id))) }
}
export const sceneText = (s: Scene) => s.elements.filter((e) => !e.isDeleted && e.text).map((e) => e.text).join('\n')
