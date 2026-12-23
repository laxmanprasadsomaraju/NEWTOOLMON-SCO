import type { Me } from '@/lib/data'
export type Section = { key: string; label: string; admin?: boolean; manager?: boolean; keywords?: string }
export const SECTIONS: { title: string; links: Section[] }[] = [
  { title: 'You', links: [{ key: 'profile', label: 'Profile' }, { key: 'security', label: 'Sign-in and security', keywords: 'password two-factor 2fa sessions' }, { key: 'notifications', label: 'Notifications' }, { key: 'api', label: 'API, CLI and AI tools', keywords: 'token mcp agent' }] },
  { title: 'Organisation', links: [{ key: 'organisation', label: 'General', admin: true, keywords: 'currency time zone hours' }, { key: 'members', label: 'Members', manager: true, keywords: 'invite roles permissions' }, { key: 'teams', label: 'Teams', manager: true }, { key: 'people', label: 'Rates and capacity', manager: true, keywords: 'skills cost bill weekly hours' }] },
  { title: 'Work', links: [{ key: 'fields', label: 'Custom fields', admin: true }, { key: 'tags', label: 'Tags', manager: true }, { key: 'holidays', label: 'Holidays', manager: true }, { key: 'recurring', label: 'Recurring work', manager: true, keywords: 'repeat schedule' }, { key: 'templates', label: 'Templates', manager: true }, { key: 'signing', label: 'Signing', admin: true, keywords: 'signature certificate timestamp provider sms code consent disclosure agreements' }] },
  { title: 'System', links: [{ key: 'email', label: 'Email', admin: true, keywords: 'outbox delivery' }, { key: 'audit', label: 'Audit log', admin: true }, { key: 'export', label: 'Data export', admin: true, keywords: 'backup' }, { key: 'content', label: 'Branding and content', admin: true, keywords: 'logo help articles announcements' }] },
]
export function allowed(s: Section, role?: Me['role']) { const admin = role === 'owner' || role === 'admin'; return s.admin ? admin : s.manager ? admin || role === 'manager' : true }
export const titleFor = (key: string) => SECTIONS.flatMap((s) => s.links).find((l) => l.key === key)?.label
