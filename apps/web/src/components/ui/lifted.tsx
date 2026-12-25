'use client'
import { DragOverlay } from '@dnd-kit/core'
import type { ComponentProps } from 'react'
import { createPortal } from 'react-dom'
/** What is being dragged, drawn over the whole window, so it is not cut off at the edge of the pane it came from. */
export function Lifted(p: ComponentProps<typeof DragOverlay>) { return typeof document === 'undefined' ? null : createPortal(<DragOverlay {...p} />, document.body) }
