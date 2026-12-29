'use client'
import '@excalidraw/excalidraw/index.css'
import { CaptureUpdateAction, Excalidraw, MainMenu } from '@excalidraw/excalidraw'
import type { AppState, BinaryFileData, Collaborator, ExcalidrawImperativeAPI, ExcalidrawInitialDataState, SocketId } from '@excalidraw/excalidraw/types'
import { useTheme } from 'next-themes'
import { useEffect, useRef, useState } from 'react'
import type { Joint } from '@/components/docs/use-doc'
import { hueFor } from '@/lib/format'
import type { Here } from '@/lib/realtime'
import { equal, mergeScene, sceneText, signature, toStored, type Scene } from './scene'

const now = (api: ExcalidrawImperativeAPI): Scene => ({ elements: api.getSceneElementsIncludingDeleted(), appState: api.getAppState(), files: api.getFiles() }) as unknown as Scene
/** What is drawn, written in or dragged here at this moment. */
const held = (s: AppState) => new Set([s.newElement?.id, s.editingTextElement?.id, s.resizingElement?.id, ...(s.selectedElementsAreBeingDragged ? Object.keys(s.selectedElementIds) : [])].filter((x): x is string => !!x))
/** Client-only: loaded through next/dynamic after the asset path is set. */
export default function Board({ value, editable, name, onChange, joint, others, onPoint }: { value: Scene | null; editable: boolean; name: string; onChange: (s: Scene, text: string) => void; joint: React.RefObject<Joint | null>; others: Map<string, Here>; onPoint: (p: { x: number; y: number }) => void }) {
  const dark = useTheme().resolvedTheme === 'dark'; const last = useRef<string | null>(null); const [api, setApi] = useState<ExcalidrawImperativeAPI | null>(null)
  useEffect(() => {
    if (!api) return
    joint.current = {
      busy: () => { const s = api.getAppState(); return s.isResizing || s.isRotating || s.selectedElementsAreBeingDragged || !!s.newElement },
      take: (base, theirs) => {
        const t = theirs as Scene | null, m = now(api), s = mergeScene(base as Scene | null, m, t, held(api.getAppState())), kept = new Set(s.elements.map((e) => e.id)), files = Object.values(t?.files ?? {}).filter((f) => !((f as BinaryFileData).id in (m.files ?? {})))
        if (files.length) api.addFiles(files as BinaryFileData[])
        // What was removed here stays known, so that undo can bring it back. Undo only ever takes back one's own steps.
        api.updateScene({ elements: [...s.elements, ...m.elements.filter((e) => e.isDeleted && !kept.has(e.id))] as never, appState: s.appState as never, captureUpdate: CaptureUpdateAction.NEVER }); last.current = signature(now(api))
        const stored = toStored(s); return { content: stored as unknown as Record<string, unknown>, content_text: sceneText(stored), same: equal(stored, t) }
      },
    }
    return () => { joint.current = null }
  }, [api, joint])
  useEffect(() => {
    if (!api) return; const c = new Map<SocketId, Collaborator>()
    for (const h of others.values()) if (typeof h.x === 'number' && typeof h.y === 'number') { const color = hueFor(h.name); c.set(h.tab as SocketId, { username: h.name, id: h.tab, color: { background: color, stroke: color }, pointer: { x: h.x, y: h.y, tool: 'pointer' } }) }
    api.updateScene({ collaborators: c, captureUpdate: CaptureUpdateAction.NEVER })
  }, [api, others])
  return <Excalidraw excalidrawAPI={setApi} name={name} theme={dark ? 'dark' : 'light'} viewModeEnabled={!editable} initialData={{ elements: value?.elements, appState: { ...value?.appState }, files: value?.files, scrollToContent: true } as ExcalidrawInitialDataState} onPointerUpdate={({ pointer }) => onPoint({ x: Math.round(pointer.x), y: Math.round(pointer.y) })}
    onChange={(elements, appState, files) => {
      const s = { elements, appState, files } as unknown as Scene, sig = signature(s)
      if (last.current === null) { last.current = sig; return } // the first call only reports what was loaded
      if (sig === last.current || !editable) return; last.current = sig; const stored = toStored(s); onChange(stored, sceneText(stored))
    }}><MainMenu><MainMenu.DefaultItems.SaveAsImage /><MainMenu.DefaultItems.Export /><MainMenu.DefaultItems.ClearCanvas /><MainMenu.DefaultItems.ChangeCanvasBackground /><MainMenu.DefaultItems.Help /></MainMenu></Excalidraw>
}
