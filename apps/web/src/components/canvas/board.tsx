'use client'
import '@excalidraw/excalidraw/index.css'
import { Excalidraw, MainMenu } from '@excalidraw/excalidraw'
import type { ExcalidrawInitialDataState } from '@excalidraw/excalidraw/types'
import { useTheme } from 'next-themes'
import { useRef } from 'react'
import { sceneText, signature, toStored, type Scene } from './scene'
/** Client-only: loaded through next/dynamic after the asset path is set. */
export default function Board({ value, editable, name, onChange }: { value: Scene | null; editable: boolean; name: string; onChange: (s: Scene, text: string) => void }) {
  const dark = useTheme().resolvedTheme === 'dark'; const last = useRef<string | null>(null)
  return <Excalidraw name={name} theme={dark ? 'dark' : 'light'} viewModeEnabled={!editable} initialData={{ elements: value?.elements, appState: { ...value?.appState }, files: value?.files, scrollToContent: true } as ExcalidrawInitialDataState}
    onChange={(elements, appState, files) => {
      const s = { elements, appState, files } as unknown as Scene, sig = signature(s)
      if (last.current === null) { last.current = sig; return } // the first call only reports what was loaded
      if (sig === last.current || !editable) return; last.current = sig; const stored = toStored(s); onChange(stored, sceneText(stored))
    }}><MainMenu><MainMenu.DefaultItems.SaveAsImage /><MainMenu.DefaultItems.Export /><MainMenu.DefaultItems.ClearCanvas /><MainMenu.DefaultItems.ChangeCanvasBackground /><MainMenu.DefaultItems.Help /></MainMenu></Excalidraw>
}
