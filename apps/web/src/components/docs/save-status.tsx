'use client'
import { Check, CloudOff, Loader2 } from 'lucide-react'
import type { SaveState } from '@/lib/autosave'
import { Button } from '@/components/ui'
export function SaveStatus({ state, message }: { state: SaveState; message: string }) {
  return <span role="status" className="flex items-center gap-1 text-xs text-ink-3 [&_svg]:size-3.5">{state === 'saved' ? <><Check />Saved</> : state === 'error' ? <span className="flex items-center gap-1 text-danger" title={message}><CloudOff />Not saved</span> : state === 'conflict' ? <span className="text-danger">Conflict</span> : <><Loader2 className={state === 'saving' ? 'animate-spin' : ''} />Saving</>}</span>
}
export const Conflict = ({ onMine, onTheirs }: { onMine: () => void; onTheirs: () => void }) => <div role="alert" className="no-print flex flex-wrap items-center gap-2 bg-warn-soft px-4 py-2 text-sm text-warn"><span className="min-w-0 flex-1">Someone else saved this page while you were editing. Your version is safe here until you choose. The other one stays in version history if you save over it.</span><Button data-action="docs.save-status.load-theirs" onClick={onTheirs}>Load theirs</Button><Button data-action="docs.save-status.save-mine" variant="primary" onClick={onMine}>Save mine</Button></div>
