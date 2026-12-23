'use client'
import { useMe } from '@/lib/data'
import { useUserSetting } from '@/lib/user-settings'
import { Skeleton, Switch } from '@/components/ui'
import { Panel, Setting } from './parts'
const KINDS = [['mention', 'Someone mentions you'], ['assigned', 'Work is assigned to you'], ['comment', 'New comments on things you follow'], ['comment_assigned', 'A comment is assigned to you'], ['decision', 'A client accepts or declines'], ['automation', 'Messages and failures from automations']] as const
type Prefs = Record<string, { email?: boolean }>
export function NotificationSettings() {
  const me = useMe(), [prefs, set] = useUserSetting<Prefs>('notifications'); if (!me.data) return <Skeleton className="h-60" />
  return <Panel title="Email" body="Everything also arrives in your inbox here. Choose what should reach your email as well."><div className="divide-y divide-line">{KINDS.map(([k, l]) => <Setting key={k} label={l}><Switch data-action="settings.notifications.email-me" label={`Email me: ${l}`} checked={prefs[k]?.email !== false} onChange={(email) => set({ [k]: { ...prefs[k], email } })} /></Setting>)}</div></Panel>
}
