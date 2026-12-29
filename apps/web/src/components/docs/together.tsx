'use client'
import { Extension, type Editor } from '@tiptap/react'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Transform } from '@tiptap/pm/transform'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { useEffect, useMemo, useRef, useState } from 'react'
import { api } from '@/lib/api'
import { useMe } from '@/lib/data'
import { hueFor } from '@/lib/format'
import { merge, steps } from '@/lib/merge'
import { onHere, onLive, type Here } from '@/lib/realtime'
import { Avatar, Tip } from '@/components/ui'
import type { Doc, Joint } from './use-doc'

const parse = (e: Editor, c: Doc['content']) => (c?.type === 'doc' ? e.schema.nodeFromJSON(c) : e.schema.topNodeType.createAndFill()!)
/** Joins what others saved into the open editor. Cursor, selection and undo stay with whoever writes here. */
export const jointOf = (e: Editor): Joint => ({
  busy: () => !e.isDestroyed && e.view.composing,
  take: (base, theirs) => {
    if (e.isDestroyed) return null
    try {
      const t = parse(e, theirs), tr = e.state.tr; t.check(); steps(tr, merge(parse(e, base), e.state.doc, t)); if (tr.docChanged) e.view.dispatch(tr.setMeta('addToHistory', false).setMeta('preventUpdate', true))
      return { content: e.getJSON() as Doc['content'], content_text: e.getText({ blockSeparator: '\n' }), same: e.state.doc.eq(t) }
    } catch { return null }
  },
})

type Caret = { tab: string; name: string; color: string; anchor: number; head: number }
const carets = new PluginKey<Caret[]>('together')
/** Where the others are. Drawn over the text, never part of it. */
export const Together = Extension.create({ name: 'together', addProseMirrorPlugins: () => [new Plugin<Caret[]>({
  key: carets,
  state: { init: () => [], apply: (tr, was) => (tr.getMeta(carets) as Caret[] | undefined) ?? (tr.docChanged ? was.map((c) => ({ ...c, anchor: tr.mapping.map(c.anchor), head: tr.mapping.map(c.head) })) : was) },
  props: { decorations: (state) => DecorationSet.create(state.doc, carets.getState(state)!.flatMap((c) => {
    const from = Math.min(c.anchor, c.head), to = Math.max(c.anchor, c.head)
    const mark = Decoration.widget(c.head, () => { const el = document.createElement('span'), name = document.createElement('span'); el.className = 'other-caret'; el.style.setProperty('--who', c.color); el.setAttribute('aria-hidden', 'true'); name.textContent = c.name; el.append(name); return el }, { key: `${c.tab}:${c.head}`, side: 10, ignoreSelection: true })
    return from === to ? [mark] : [Decoration.inline(from, to, { class: 'other-selection', style: `--who: ${/^#[0-9a-f]{3,8}$/i.test(c.color) ? c.color : '#6b7280'}` }), mark]
  })) },
})] })

const BEAT = 20_000
/** Tells the others that this doc is open here and where the cursor stands, and shows the same of them. Places are given in the last saved text, which everybody has. */
export function useTogether(id: string, editor: Editor | null, known: React.RefObject<Doc | null>, state: string, joined: unknown, /** Where the pointer is, on a canvas. */ point?: React.RefObject<{ x: number; y: number } | null>) {
  const [others, setOthers] = useState<Map<string, Here & { seen: number }>>(new Map()), tab = useMemo(() => crypto.randomUUID(), [id]), me = useMe().data?.user.id, say = useRef<(now?: boolean) => void>(() => {}) // eslint-disable-line react-hooks/exhaustive-deps
  const company = useRef(false); company.current = others.size > 0
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined, last = ''
    const tell = (beat = false, hello = false) => {
      const k = known.current, at: { version?: number; anchor?: number; head?: number; x?: number; y?: number } = {}
      if (company.current && point?.current) Object.assign(at, point.current)
      if (company.current && editor && !editor.isDestroyed && editor.isFocused && k) try { const back = new Transform(editor.state.doc), s = editor.state.selection; steps(back, parse(editor, k.content)); Object.assign(at, { version: k.version, anchor: back.mapping.map(s.anchor, -1), head: back.mapping.map(s.head, -1) }) } catch { /* only that the page is open */ }
      const what = JSON.stringify(at); if (!beat && what === last) return; last = what; api.post(`/docs/${id}/here`, { tab, ...at, ...(hello && { hello }) }).catch(() => {})
    }
    say.current = (now) => { if (now) return tell(true); if (company.current) timer ??= setTimeout(() => { timer = undefined; tell() }, 400) }
    tell(true, true); const off = onLive(() => tell(true, true)), beat = setInterval(() => { if (document.visibilityState === 'visible') tell(true); setOthers((o) => { const old = [...o].filter(([, h]) => Date.now() - h.seen > BEAT * 2.5); if (!old.length) return o; const n = new Map(o); for (const [k] of old) n.delete(k); return n }) }, BEAT)
    const seen = () => { if (document.visibilityState === 'visible') tell(true) }, move = () => say.current(); document.addEventListener('visibilitychange', seen); editor?.on('selectionUpdate', move); editor?.on('focus', move); editor?.on('blur', move)
    return () => { off(); clearTimeout(timer); clearInterval(beat); document.removeEventListener('visibilitychange', seen); editor?.off('selectionUpdate', move); editor?.off('focus', move); editor?.off('blur', move) }
  }, [id, editor, tab, known, point])
  useEffect(() => () => { api.post(`/docs/${id}/here`, { tab, left: true }).catch(() => {}); setOthers(new Map()) }, [id, tab])
  useEffect(() => { const away = () => { void fetch(`/api/v1/docs/${id}/here`, { method: 'POST', keepalive: true, headers: { 'content-type': 'application/json', 'x-keystead': '1' }, body: JSON.stringify({ tab, left: true }) }).catch(() => {}) }; addEventListener('pagehide', away); return () => removeEventListener('pagehide', away) }, [id, tab])
  const met = useRef(new Set<string>())
  useEffect(() => onHere((h) => {
    if (h.object_id !== id || h.tab === tab) return
    if (h.left) met.current.delete(h.tab); else { const first = !met.current.has(h.tab); met.current.add(h.tab); company.current = true; if (first || h.hello) say.current(true) } // whoever just came doesn't know about us yet
    setOthers((o) => { const n = new Map(o); if (h.left) n.delete(h.tab); else n.set(h.tab, { ...h, seen: Date.now() }); return n })
  }), [id, tab])
  useEffect(() => { say.current() }, [state, joined])
  const placed = useRef(new Map<string, string>())
  useEffect(() => {
    if (!editor || editor.isDestroyed) return; const k = known.current, was = new Map((carets.getState(editor.state) ?? []).map((c) => [c.tab, c])), next: Caret[] = []; let map: ((p: number) => number) | undefined
    for (const h of others.values()) {
      const old = was.get(h.tab), at = `${h.version}:${h.anchor}:${h.head}`; if (h.anchor === null || h.head === null || h.version === null || !k) { placed.current.delete(h.tab); continue }
      if (old && (placed.current.get(h.tab) === at || h.version !== k.version)) { next.push(old); continue } if (h.version > k.version) continue // their text is still on its way
      try { map ??= (() => { const tr = new Transform(parse(editor, k.content)), size = tr.doc.content.size; steps(tr, editor.state.doc); return (p: number) => tr.mapping.map(Math.min(p, size)) })(); next.push({ tab: h.tab, name: h.name, color: hueFor(h.name), anchor: map(h.anchor), head: map(h.head) }); placed.current.set(h.tab, at) } catch { /* without a cursor then */ }
    }
    if (next.length !== was.size || next.some((c) => was.get(c.tab) !== c)) editor.view.dispatch(editor.state.tr.setMeta(carets, next).setMeta('addToHistory', false))
  }, [others, joined, state, editor, known])
  const people = [...new Map([...others.values()].filter((h) => h.actor_id !== me).map((h) => [h.actor_id, h])).values()]
  return { people, others, company: others.size > 0, moved: () => say.current() }
}
export function AlsoHere({ people }: { people: Here[] }) {
  if (!people.length) return null
  return <div role="group" aria-label={`Also here: ${people.map((p) => p.name).join(', ')}`} className="mr-1 flex -space-x-1.5">{people.slice(0, 4).map((p) => <Tip key={p.actor_id} label={`${p.name} is here`}><span data-item={p.actor_id ?? undefined} className="grid rounded-full ring-2 ring-surface"><Avatar name={p.name} color={hueFor(p.name)} size={24} /></span></Tip>)}{people.length > 4 && <span className="grid size-6 place-items-center rounded-full bg-sunken text-[10px] text-ink-2 ring-2 ring-surface">+{people.length - 4}</span>}</div>
}
