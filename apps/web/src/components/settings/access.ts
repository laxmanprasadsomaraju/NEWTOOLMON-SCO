/** `analytics`: figures and reports, not the records behind them. `edit`: all but deleting. `write`: deleting too. */
export type Level = 'none' | 'analytics' | 'read' | 'edit' | 'write'
export const LEVEL: Record<Level, string> = { none: 'None', analytics: 'Only reports', read: 'Can see', edit: 'Can edit', write: 'Can edit and delete' }
export const RANK: Level[] = ['none', 'analytics', 'read', 'edit', 'write']
/** The most a set of grants gives in one area. */
export const levelIn = (grants: string[], m: string): Level => grants.reduce<Level>((best, g) => { const [k, l] = g.split(':') as [string, Level]; return k === m && RANK.indexOf(l) > RANK.indexOf(best) ? l : best }, 'none')
export const MODULES = [['work', 'Boards, docs and goals'], ['crm', 'Companies and deals'], ['projects', 'Projects'], ['resourcing', 'Planning'], ['time', 'Time'], ['finance', 'Finance and rates'], ['agreements', 'Agreements and signing'], ['ontology', 'Ontology'], ['onboarding', 'Onboarding'], ['admin', 'Administration']] as const
/** Mirrors `access` in crates/core/src/caps.rs. The engine decides; this only explains. */
export function roleAccess(role: string, m: string): Level {
  if (role === 'owner' || role === 'admin') return 'write'; if (role === 'manager') return m === 'admin' ? 'read' : 'write'
  if (role === 'member') return ['work', 'crm', 'time', 'agreements'].includes(m) ? 'write' : ['projects', 'resourcing', 'ontology'].includes(m) ? 'read' : 'none'
  return role === 'viewer' && ['work', 'crm', 'projects', 'agreements', 'ontology'].includes(m) ? 'read' : 'none'
}
