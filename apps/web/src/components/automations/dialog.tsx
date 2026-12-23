'use client'
import { Dialog } from '@/components/ui'
import { AutomationsPanel } from './panel'
/** Automations of one board, opened from that board. */
export function AutomationsDialog({ boardId, open, onOpenChange }: { boardId: string; open: boolean; onOpenChange: (v: boolean) => void }) { return <Dialog data-action="automations.dialog.automations" open={open} onOpenChange={onOpenChange} title="Automations" size="xl"><div className="min-h-[60vh]">{open && <AutomationsPanel boardId={boardId} />}</div></Dialog> }
