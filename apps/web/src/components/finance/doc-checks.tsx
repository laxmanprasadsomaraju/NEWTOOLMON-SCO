'use client'
import { CircleAlert } from 'lucide-react'
import type { Row } from '@/lib/api'
import { useSave } from '@/lib/data'
import { Button } from '@/components/ui'

export type Check = { kind: string; text: string; can_allow?: boolean; allowed?: boolean }
/** What stands in the way of sending this, said before somebody presses Send. */
export function Checks({ doc, checks, canEdit }: { doc: Row; checks: Check[]; canEdit: boolean }) {
  const save = useSave('documents'); if (!checks.length) return null; const over = checks.filter((c) => c.kind.startsWith('over_'))
  return <ul className="mb-4 grid gap-2">{checks.map((c, i) => <li key={`${c.kind}${i}`} data-item={`${c.kind}${i}`} className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md bg-warn-soft px-3 py-2 text-sm"><CircleAlert aria-hidden className="size-4 shrink-0 text-warn" /><span className="min-w-0 flex-1 basis-60">{c.text}{c.allowed && ' It was allowed for this invoice.'}</span>
    {canEdit && c === over[0] && (c.allowed || c.can_allow) && <Button data-action="finance.doc-checks.allow" size="sm" loading={save.isPending} onClick={() => save.mutate({ id: doc.id, allow_over: !c.allowed })}>{c.allowed ? 'Don’t allow it' : 'Allow it for this invoice'}</Button>}</li>)}</ul>
}
