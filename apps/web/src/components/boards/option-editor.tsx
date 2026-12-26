'use client'
/** Labels of a status or dropdown column: pick or create one in the cell, edit them all below. */
import { Pencil } from 'lucide-react'
import { useState } from 'react'
import { asList, newOptionId, options } from '@/lib/boards/cells'
import type { Column, Option } from '@/lib/boards/types'
import { HUES } from '@/lib/format'
import { OptionsForm, tidyOptions } from '@/components/options-form'
import { Button, OptionList } from '@/components/ui'
import { useBoard } from './context'
import { useSchemaActions } from './schema'
export { OptionsForm, Swatches, tidyOptions } from '@/components/options-form'

export function OptionPicker({ col, value, onPick, multiple, onClose }: { col: Column; value: unknown; onPick: (v: unknown) => void; multiple: boolean; onClose: () => void }) {
  const { can } = useBoard(), { updateColumn } = useSchemaActions(), [draft, setDraft] = useState<Option[] | null>(null), sel = asList(value), opts = [...options(col)].sort((a, b) => (a.position ?? 0) - (b.position ?? 0)), edit = can.structure && !col.id.startsWith('embedded')
  const save = async (l: Option[]) => { const ok = await updateColumn(col.id, { settings: { ...col.settings, options: tidyOptions(l) } }); if (ok) setDraft(null) }
  if (draft) return <div><OptionsForm value={draft} onChange={setDraft} status={col.type === 'status'} /><div className="mt-2 flex justify-end gap-2 border-t border-line pt-2"><Button data-action="boards.option-editor.cancel" onClick={() => setDraft(null)}>Cancel</Button><Button data-action="boards.option-editor.save-labels" variant="primary" onClick={() => void save(draft)}>Save labels</Button></div></div>
  const toggle = (id: string) => onPick(multiple ? (sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id]) : id === sel[0] ? null : id)
  return <div><OptionList data-action="boards.option-editor.option-list" search multiple={multiple} value={sel} options={opts.map((o) => ({ value: o.id, label: o.label, color: o.color }))} onPick={(v) => { toggle(v); if (!multiple) onClose() }} empty={opts.length ? 'No matching label' : 'No labels yet'} onCreate={edit ? async (label) => { const o: Option = { id: newOptionId(), label, color: HUES[opts.length % HUES.length]!, position: opts.length }; if (await updateColumn(col.id, { settings: { ...col.settings, options: [...opts, o] } })) { onPick(multiple ? [...sel, o.id] : o.id); if (!multiple) onClose() } } : undefined} />
    <div className="mt-1 flex justify-between border-t border-line pt-1">{edit ? <Button data-action="boards.option-editor.edit-labels" size="xs" variant="ghost" icon={Pencil} onClick={() => setDraft(opts)}>Edit labels</Button> : <span />}{sel.length > 0 && <Button data-action="boards.option-editor.clear" size="xs" variant="ghost" onClick={() => { onPick(null); onClose() }}>Clear</Button>}</div></div>
}
