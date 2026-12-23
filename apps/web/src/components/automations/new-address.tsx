'use client'
import { api } from '@/lib/api'
import type { Automation } from '@/lib/automation'
import { useAction } from '@/lib/data'
import { CopyField } from '@/components/settings/invite-dialog'
import { Button, Dialog } from '@/components/ui'
/** The address works like a password, so it is shown once and can only be replaced. */
export function NewAddress({ automation, onClose }: { automation: Automation; onClose: () => void }) {
  const make = useAction(() => api.post<{ hook_url: string }>(`/automations/${automation.id}/address`, {}), ['automations'], true), url = make.data?.hook_url
  return <Dialog data-action="automations.new-address.new-address" open onOpenChange={onClose} title={url ? 'New address' : `New address for “${automation.name}”?`} size="md" footer={url ? <Button data-action="automations.new-address.done" variant="primary" onClick={onClose}>Done</Button> : <><Button data-action="automations.new-address.cancel" onClick={onClose}>Cancel</Button><Button data-action="automations.new-address.replace-the-address" variant="danger" loading={make.isPending} onClick={() => make.mutate(undefined)}>Replace the address</Button></>}>
    {make.error && <p role="alert" className="mb-2 text-sm text-danger">{make.error.message}</p>}{url ? <div className="grid gap-2 text-sm"><p>Copy it now, it isn’t shown again. Anyone who has it can start this automation.</p><CopyField label="Automation address" value={url} /></div> : <p className="text-sm text-ink-2">The current address can’t be shown again. A new one replaces it, and whatever uses the old one stops working until you change it there.</p>}
  </Dialog>
}
