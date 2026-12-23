'use client'
/** Cursor, range, editing and row selection for one table. Kept out of React state so an arrow key redraws two cells, not the grid. */
import { createContext, useContext } from 'react'
import { createStore, useStore } from 'zustand'
export type Spot = { row: string; col: number }
export type GridState = { at: Spot | null; anchor: Spot | null; edit: { initial?: string } | null; range: Set<string> | null; picked: Set<string> }
export const createGrid = () => createStore<GridState>(() => ({ at: null, anchor: null, edit: null, range: null, picked: new Set() }))
export type Grid = ReturnType<typeof createGrid>
export const GridContext = createContext<Grid | null>(null)
export const useGrid = () => { const g = useContext(GridContext); if (!g) throw new Error('useGrid outside a table'); return g }
export const spotKey = (row: string, col: number) => `${row}#${col}`
/** 1 = cursor, 2 = in range, 4 = editing. */
export const useCellFlags = (row: string, col: number) => useStore(useGrid(), (s) => (s.at?.row === row && s.at.col === col ? 1 + (s.edit ? 4 : 0) : 0) + (s.range?.has(spotKey(row, col)) ? 2 : 0))
export const usePicked = (id: string) => useStore(useGrid(), (s) => s.picked.has(id))
export const togglePick = (g: Grid, ids: string[], on: boolean) => g.setState((s) => { const picked = new Set(s.picked); for (const i of ids) if (on) picked.add(i); else picked.delete(i); return { picked } })
