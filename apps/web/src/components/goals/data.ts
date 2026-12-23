'use client'
import { useMemo } from 'react'
import type { Row } from '@/lib/api'
import { useList } from '@/lib/data'
import { goalProgress } from '@/lib/goals'
import { useLiveKrs } from '@/lib/live-kr'
import { buildTree, type Node } from '@/lib/tree'
export type Live = (k: Row) => number | null | undefined
export type GoalData = { goals: Row[]; tree: Node<Row>[]; nodes: Map<string, Node<Row>>; krs: Map<string, Row[]>; live: Live; progress: (id: string) => number | null }
export function useGoals() {
  const g = useList('goals', { limit: 1000 }), k = useList('key_results', { limit: 1000 }), all = k.data?.data ?? [], live = useLiveKrs(all)
  const base = useMemo(() => {
    const goals = g.data?.data ?? [], tree = buildTree(goals), nodes = new Map<string, Node<Row>>(), krs = new Map<string, Row[]>()
    const walk = (n: Node<Row>) => { nodes.set(n.row.id, n); n.children.forEach(walk) }; tree.forEach(walk)
    for (const r of k.data?.data ?? []) krs.set(r.goal_id, [...(krs.get(r.goal_id) ?? []), r])
    return { goals, tree, nodes, krs }
  }, [g.data, k.data])
  const data: GoalData = { ...base, live, progress: (id) => { const n = base.nodes.get(id); return n ? goalProgress(n, base.krs, live) : null } }
  return { data, ready: !!g.data && !!k.data, error: g.error ?? k.error, retry: () => { void g.refetch(); void k.refetch() } }
}
export const GOAL_STATUS = [{ value: 'on_track', label: 'On track' }, { value: 'at_risk', label: 'At risk' }, { value: 'off_track', label: 'Off track' }, { value: 'done', label: 'Done' }]
