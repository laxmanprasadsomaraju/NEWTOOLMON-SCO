/** The report catalogue: what each answers and which controls it takes. Columns, rows and totals come from the server. */
import type { Module } from './data'
export type Report = { name: string; title: string; about: string; group: 'Delivery' | 'Money' | 'Sales'; needs: Module; by: string[]; filters: ('project_id' | 'company_id' | 'user_id')[]; range: 'past' | 'future' | 'none' }
export const REPORTS: Report[] = [
  { name: 'utilization', title: 'Utilization', about: 'Billable and total hours against capacity, per person.', group: 'Delivery', needs: 'time', by: ['user', 'team', 'role', 'week', 'month', 'user_week', 'role_week'], filters: ['user_id'], range: 'past' },
  { name: 'availability', title: 'Hours free ahead', about: 'How full the coming weeks and months are, and who has room.', group: 'Delivery', needs: 'time', by: ['week', 'month', 'user', 'role', 'team', 'user_week', 'role_week'], filters: ['user_id'], range: 'future' },
  { name: 'planned-vs-actual', title: 'Planned vs actual hours', about: 'What was booked beside what was logged, by project, person or type of work.', group: 'Delivery', needs: 'time', by: ['project', 'user', 'work_type', 'company', 'role', 'week', 'month'], filters: ['project_id', 'company_id', 'user_id'], range: 'past' },
  { name: 'time-away', title: 'Time off', about: 'Days away by person, kind or month.', group: 'Delivery', needs: 'time', by: ['user', 'type', 'role', 'team', 'month'], filters: ['user_id'], range: 'past' },
  { name: 'billable', title: 'Billable hours', about: 'How much tracked time can be billed, and what it is worth.', group: 'Delivery', needs: 'finance', by: ['user', 'project', 'company', 'work_type', 'month'], filters: ['project_id', 'company_id', 'user_id'], range: 'past' },
  { name: 'time', title: 'Time log', about: 'All tracked time, grouped the way you need it.', group: 'Delivery', needs: 'time', by: ['user', 'project', 'company', 'work_type', 'item', 'date', 'week', 'month'], filters: ['project_id', 'company_id', 'user_id'], range: 'past' },
  { name: 'quoted-vs-actual', title: 'Quoted vs actual', about: 'Hours and cost promised in quotes against what the work took.', group: 'Delivery', needs: 'finance', by: ['project', 'phase'], filters: ['project_id', 'company_id'], range: 'none' },
  { name: 'team-performance', title: 'Team performance', about: 'Hours, billable share and revenue each person contributed.', group: 'Delivery', needs: 'finance', by: ['team', 'user', 'role', 'month'], filters: ['user_id'], range: 'past' },
  { name: 'profitability', title: 'Profitability', about: 'Revenue, cost and margin by project, client, manager or billing type.', group: 'Money', needs: 'finance', by: ['project', 'company', 'manager', 'billing'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'expected', title: 'Expected at completion', about: 'What running projects will cost, bring in and leave, from booked and planned work.', group: 'Money', needs: 'finance', by: ['project', 'company', 'manager'], filters: ['project_id', 'company_id'], range: 'none' },
  { name: 'wip', title: 'Work in progress', about: 'Work done but not yet invoiced.', group: 'Money', needs: 'finance', by: ['project', 'company'], filters: ['project_id', 'company_id'], range: 'none' },
  { name: 'revenue-recognition', title: 'Revenue recognition', about: 'Revenue earned in each period, whenever it was invoiced.', group: 'Money', needs: 'finance', by: ['month', 'project'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'receivables-aging', title: 'Receivables aging', about: 'Who owes you money and how late it is.', group: 'Money', needs: 'finance', by: ['company', 'document'], filters: ['company_id'], range: 'none' },
  { name: 'cash-flow', title: 'Cash flow', about: 'Money received and paid, with what is due to come.', group: 'Money', needs: 'finance', by: ['month'], filters: [], range: 'past' },
  { name: 'supplier-costs', title: 'Supplier costs', about: 'Bills, purchase orders and expenses by supplier.', group: 'Money', needs: 'finance', by: ['supplier', 'project', 'month'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'detailed-financial', title: 'Detailed financials', about: 'Income and cost by ledger account.', group: 'Money', needs: 'finance', by: ['none', 'account', 'type', 'month', 'project', 'company'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'revenue-forecast', title: 'Revenue forecast', about: 'Expected revenue from signed work, retainers and weighted deals.', group: 'Sales', needs: 'finance', by: ['month'], filters: ['company_id'], range: 'future' },
  { name: 'sales-pipeline', title: 'Sales pipeline', about: 'Open deals by stage, with weighted value.', group: 'Sales', needs: 'crm', by: ['stage', 'owner', 'company', 'month'], filters: ['company_id', 'user_id'], range: 'none' },
  { name: 'sales-performance', title: 'Sales performance', about: 'Win rate, value won and time to close.', group: 'Sales', needs: 'crm', by: ['owner', 'month', 'company', 'source'], filters: ['company_id', 'user_id'], range: 'past' },
  { name: 'targets', title: 'Targets', about: 'Progress towards the targets you have set.', group: 'Sales', needs: 'finance', by: ['target'], filters: ['user_id'], range: 'past' },
]
export const report = (name: string) => REPORTS.find((r) => r.name === name)
/** Names for the ways a report can be grouped. */
export const groupLabel = (g: string) => (({ user: 'Person', company: 'Client', work_type: 'Type of work', item: 'Task', date: 'Day', user_week: 'Person and week', role_week: 'Role and week', none: 'Every line', account: 'Ledger account' }) as Record<string, string>)[g] ?? g.charAt(0).toUpperCase() + g.slice(1)
/** Where clicking a row leads: the record it stands for, if it stands for one. */
export function rowTarget(group: string, id: unknown): string | null {
  if (typeof id !== 'string' || !/^[0-9a-f-]{36}$/.test(id)) return null
  const at = ({ project: '/projects/', company: '/companies/', supplier: '/companies/', document: '/documents/', item: '/items/' } as Record<string, string>)[group]
  return at ? at + id : null
}
