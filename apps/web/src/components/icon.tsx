'use client'
import { DynamicIcon, iconNames, type IconName } from 'lucide-react/dynamic'
const known = new Set<string>(iconNames)
/** Icon by stored name (boards, object types, resources). Unknown names fall back rather than crash. */
export const Icon = ({ name, className, color }: { name?: string | null; className?: string; color?: string | null }) => <DynamicIcon name={(name && known.has(name) ? name : 'square') as IconName} className={className ?? 'size-4'} color={color ?? undefined} />
