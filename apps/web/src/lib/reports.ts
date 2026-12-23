/** The report catalogue: what each answers and which controls it takes. Columns, rows and totals come from the server. */
import type { Module } from './data'
export type Report = { name: string; title: string; about: string; group: 'Delivery' | 'Money' | 'Sales'; needs: Module; by: string[]; filters: ('project_id' | 'company_id' | 'user_id')[]; range: 'past' | 'future' | 'none' }
const T = ['month', 'week', 'quarter']
export const REPORTS: Report[] = [
  { name: 'utilization', title: 'Utilization', about: 'Billable and total hours against capacity, per person.', group: 'Delivery', needs: 'projects', by: ['person', 'role', 'team', ...T], filters: ['user_id'], range: 'past' },
  { name: 'billable', title: 'Billable hours', about: 'How much tracked time can be billed, and what it is worth.', group: 'Delivery', needs: 'projects', by: ['person', 'project', 'company', 'work_type', ...T], filters: ['project_id', 'company_id', 'user_id'], range: 'past' },
  { name: 'time', title: 'Time log', about: 'All tracked time, grouped the way you need it.', group: 'Delivery', needs: 'projects', by: ['person', 'project', 'company', 'work_type', 'item', 'day', ...T], filters: ['project_id', 'company_id', 'user_id'], range: 'past' },
  { name: 'quoted-vs-actual', title: 'Quoted vs actual', about: 'Hours and cost promised in quotes against what the work took.', group: 'Delivery', needs: 'finance', by: ['project', 'phase', 'role', 'company'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'team-performance', title: 'Team performance', about: 'Hours, billable share and revenue each person contributed.', group: 'Delivery', needs: 'finance', by: ['person', 'team', 'role'], filters: ['user_id'], range: 'past' },
  { name: 'profitability', title: 'Profitability', about: 'Revenue, cost and margin by project, client or month.', group: 'Money', needs: 'finance', by: ['project', 'company', 'manager', ...T], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'wip', title: 'Work in progress', about: 'Work done but not yet invoiced.', group: 'Money', needs: 'finance', by: ['project', 'company'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'revenue-recognition', title: 'Revenue recognition', about: 'Revenue earned in each period, whenever it was invoiced.', group: 'Money', needs: 'finance', by: ['month', 'quarter', 'project', 'company'], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'receivables-aging', title: 'Receivables aging', about: 'Who owes you money and how late it is.', group: 'Money', needs: 'finance', by: ['company', 'document'], filters: ['company_id'], range: 'none' },
  { name: 'cash-flow', title: 'Cash flow', about: 'Money received and paid, with what is due to come.', group: 'Money', needs: 'finance', by: ['month', 'week'], filters: [], range: 'past' },
  { name: 'supplier-costs', title: 'Supplier costs', about: 'Bills, purchase orders and expenses by supplier.', group: 'Money', needs: 'finance', by: ['supplier', 'project', ...T], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'detailed-financial', title: 'Detailed financials', about: 'Income and cost by ledger account.', group: 'Money', needs: 'finance', by: ['ledger_account', 'project', 'company', ...T], filters: ['project_id', 'company_id'], range: 'past' },
  { name: 'revenue-forecast', title: 'Revenue forecast', about: 'Expected revenue from signed work, retainers and weighted deals.', group: 'Sales', needs: 'finance', by: ['month', 'quarter'], filters: ['company_id'], range: 'future' },
  { name: 'sales-pipeline', title: 'Sales pipeline', about: 'Open deals by stage, with weighted value.', group: 'Sales', needs: 'crm', by: ['stage', 'owner', 'source', 'month'], filters: ['company_id', 'user_id'], range: 'none' },
  { name: 'sales-performance', title: 'Sales performance', about: 'Win rate, value won and time to close.', group: 'Sales', needs: 'crm', by: ['owner', 'source', ...T], filters: ['company_id', 'user_id'], range: 'past' },
  { name: 'targets', title: 'Targets', about: 'Progress towards the targets you have set.', group: 'Sales', needs: 'finance', by: [], filters: ['user_id'], range: 'past' },
]
export const report = (name: string) => REPORTS.find((r) => r.name === name)
