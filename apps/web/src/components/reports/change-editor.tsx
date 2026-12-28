'use client'
/** The editor a value gets where a report shows it. It holds what is picked until it closes, so one change is one step. */
import { useQuery } from '@tanstack/react-query'
import { useDeferredValue, useEffect, useRef, useState } from 'react'
import type { Item } from '@/lib/boards/types'
import { cellText, isEditable } from '@/lib/boards/cells'
import { find } from '@/lib/change'
import { useMembers } from '@/lib/data'
import { BoardProvider, useBoard } from '@/components/boards/context'
import { PopEditor } from '@/components/boards/cell'
import { TagInput } from '@/components/records'
import { People } from '@/components/records/own-fields'
import { Button, OptionList, Skeleton, Textarea } from '@/components/ui'
import { date } from '@/lib/format'
import { Typed, type EditorProps } from './change-typed'

function Links({ of, value, label, onPick }: { of: string; value: unknown; label?: string; onPick: (v: string | null, text?: string) => void }) {
  const [q, setQ] = useState(''), dq = useDeferredValue(q), l = useQuery({ queryKey: [of, 'to-link', dq], queryFn: () => find(of, dq) }), rows = l.data ?? [], id = value ? String(value) : null, options = id && label && !q && !rows.some((r) => r.value === id) ? [{ value: id, label }, ...rows] : rows
  return <OptionList data-action="reports.change.record" search value={id ? [id] : []} options={options} onSearch={setQ} onPick={(v) => onPick(v, options.find((o) => o.value === v)?.label)} empty={l.isLoading ? 'Looking' : 'Nothing found'} />
}
function OnBoard({ spec, value, onDone, onCancel, name }: EditorProps) {
  const b = useBoard(), col = spec.col!, now = useRef(value), touched = useRef(false), [v, setV] = useState(value), out = useRef(false)
  const end = () => { if (out.current) return; out.current = true; if (touched.current) onDone(now.current, cellText(col, now.current, b.names)); else onCancel() }, set = (x: unknown) => { touched.current = true; now.current = x; setV(x) }, late = useRef(end); useEffect(() => { late.current = end })
  // Closing by a click elsewhere keeps what was picked.
  useEffect(() => () => late.current(), [])
  const item = { id: '', name, cells: { [col.key]: v }, computed: {} } as unknown as Item, max = Math.min(10, col.settings.max ?? 5)
  if (!isEditable(col)) return <p className="p-2 text-sm text-ink-2">Open the item to change this.</p>
  if (col.type === 'rating') return <OptionList data-action="reports.change.rating" value={v ? [String(v)] : []} options={Array.from({ length: max }, (_, i) => ({ value: String(i + 1), label: `${i + 1} of ${max}` }))} onPick={(x) => { set(Number(x)); end() }} />
  if (col.type === 'vote') { const l = Array.isArray(v) ? (v as string[]) : [], on = !!b.me && l.includes(b.me); return <Button data-action="reports.change.vote" onClick={() => { set(on ? l.filter((x) => x !== b.me) : [...l, b.me!]); end() }}>{on ? 'Remove your vote' : 'Vote'}</Button> }
  return <PopEditor col={col} item={item} value={v} set={set} close={end} hoursPerDay={b.hoursPerDay} />
}
const Clear = ({ onClick }: { onClick: () => void }) => <div className="mt-1 border-t border-line pt-1"><Button data-action="reports.change.clear" size="xs" variant="ghost" onClick={onClick}>Clear</Button></div>
/** Everything that is picked rather than typed, and longer text. */
export function Picked(p: EditorProps) {
  const { spec, value, label, onDone, onCancel, name } = p, members = useMembers().data ?? [], [draft, setDraft] = useState<unknown>(value ?? (['choices', 'tags'].includes(spec.kind) ? [] : '')), list = Array.isArray(draft) ? (draft as string[]) : [], none = value === null || value === undefined || value === ''
  const said = (l: string[]) => l.map((x) => spec.options?.find((o) => o.value === x)?.label ?? x).join(', '), ok = <div className="mt-2 flex justify-end gap-2"><Button data-action="reports.change.cancel" size="xs" variant="ghost" onClick={onCancel}>Cancel</Button><Button data-action="reports.change.save" size="xs" variant="primary" onClick={() => onDone(Array.isArray(draft) ? (list.length ? list : null) : String(draft) || null, Array.isArray(draft) ? said(list) : String(draft))}>Save</Button></div>
  switch (spec.kind) {
    case 'choice': return <><OptionList data-action="reports.change.choice" search value={none ? [] : [String(value)]} options={spec.options ?? []} onPick={(v) => onDone(v, said([v]))} empty="No matching option" />{!none && !spec.must && <Clear onClick={() => onDone(null, '')} />}</>
    case 'choices': return <><OptionList data-action="reports.change.choices" search multiple value={list} options={spec.options ?? []} onPick={(v) => setDraft(list.includes(v) ? list.filter((x) => x !== v) : [...list, v])} empty="No matching option" />{ok}</>
    case 'person': return <><People value={value} onPick={(v) => onDone(v, members.find((m) => m.user_id === v)?.name ?? '')} />{!none && !spec.must && <Clear onClick={() => onDone(null, '')} />}</>
    case 'record': return <><Links of={spec.of!} value={value} label={label} onPick={(v, t) => onDone(v, t)} />{!none && !spec.must && <Clear onClick={() => onDone(null, '')} />}</>
    case 'tags': return <><TagInput value={list} onChange={setDraft} />{ok}</>
    case 'long': return <><Textarea data-action="reports.change.long" aria-label={name} autoFocus rows={6} value={String(draft)} onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) onDone(String(draft) || null, String(draft)) }} />{ok}</>
    case 'bool': return <OptionList data-action="reports.change.yes-no" value={[value ? 'yes' : 'no']} options={[{ value: 'yes', label: 'Yes' }, { value: 'no', label: 'No' }]} onPick={(v) => onDone(v === 'yes', v === 'yes' ? 'Yes' : 'No')} />
    case 'column': return <BoardProvider id={spec.board!.board.id} openItem={() => {}} fallback={<Skeleton className="h-24" />}><OnBoard {...p} /></BoardProvider>
    default: return <><Typed {...p} />{p.initial === undefined && spec.kind === 'date' && !none && <p className="mt-1 text-xs text-ink-3">Now {date(String(value))}</p>}</>
  }
}
