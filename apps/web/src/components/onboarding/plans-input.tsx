'use client'
import { MultiSelect } from '@/components/filter-builder'
import { PURPOSE, usePlans } from './lib'
/** Choosing published plans, for automations. */
export function PlansInput({ id, value, onChange }: { id?: string; value: string[]; onChange: (v: string[]) => void }) { const l = usePlans({ status: 'live' }).data ?? []; return <MultiSelect data-action="onboarding.plans-input" id={id} label="Plans" placeholder="Choose plans" className="h-8.5 w-full" value={value} onChange={onChange} options={l.map((p) => ({ value: p.id, label: p.purpose === 'onboarding' ? p.name : `${p.name} (${PURPOSE[p.purpose].toLowerCase()})` }))} /> }
