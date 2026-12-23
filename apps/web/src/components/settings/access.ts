export type Level = 'none' | 'read' | 'write'
export const MODULES = [['work', 'Boards, docs and goals'], ['crm', 'Companies and deals'], ['projects', 'Projects'], ['resourcing', 'Planning'], ['time', 'Time'], ['finance', 'Finance and rates'], ['agreements', 'Agreements and signing'], ['ontology', 'Ontology'], ['admin', 'Administration']] as const
/** Mirrors `access` in crates/core/src/caps.rs. The engine decides; this only explains. */
export function roleAccess(role: string, m: string): Level {
  if (role === 'owner' || role === 'admin') return 'write'; if (role === 'manager') return m === 'admin' ? 'read' : 'write'
  if (role === 'member') return ['work', 'crm', 'time', 'agreements'].includes(m) ? 'write' : ['projects', 'resourcing', 'ontology'].includes(m) ? 'read' : 'none'
  return role === 'viewer' && ['work', 'crm', 'projects', 'agreements', 'ontology'].includes(m) ? 'read' : 'none'
}
