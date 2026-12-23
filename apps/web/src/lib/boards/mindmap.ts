/** Left-to-right tidy tree: leaves stack, parents centre on their children. */
export type Node = { id: string; label: string; color?: string; children: Node[]; itemId?: string }
export type Spot = { node: Node; x: number; y: number; depth: number; parent?: string }
export function layout(root: Node, collapsed: Set<string>, colW = 240, rowH = 34): { nodes: Spot[]; width: number; height: number } {
  const nodes: Spot[] = []; let y = 0, deep = 0
  const walk = (node: Node, depth: number, parent?: string): number => {
    deep = Math.max(deep, depth); const me: Spot = { node, x: depth * colW, y, depth, parent }; nodes.push(me)
    if (node.children.length && !collapsed.has(node.id)) { const ys = node.children.map((c) => walk(c, depth + 1, node.id)); me.y = (ys[0]! + ys.at(-1)!) / 2 } else y += rowH
    return me.y
  }
  walk(root, 0); return { nodes, width: (deep + 1) * colW, height: y }
}
