/** Reports that are ready to open. Each is an ordinary report definition, so any of them can be changed and kept as your own. */
import type { Module } from './data'
import { REPORTS } from './reports'
import type { DashFilters, Settings, WidgetType } from './widgets'
export type ReportSettings = Settings & { filters?: DashFilters }
export type Ready = { key: string; area: Area; title: string; about: string; type: WidgetType; needs: Module; href: string; settings?: ReportSettings }
export const AREAS = ['Tasks', 'Delivery', 'People and time', 'Sales', 'Money', 'Clients'] as const
export type Area = (typeof AREAS)[number]
type B = 'day' | 'week' | 'month' | 'quarter'
const q = (source: string, measure: string, groups: [string, B?][], filter?: object): Settings => { const [agg, field] = measure.split(':'); return { query: { source, measure: { agg: agg as 'count', ...(field && { field }) }, group_by: groups.map(([f, bucket]) => ({ field: f, ...(bucket && { bucket }) })), filter: filter as never } } }
const is = (field: string, ...value: (string | boolean)[]) => (value.length === 1 ? { field, op: 'eq', value: value[0] } : { field, op: 'in', value }), all = (...and: object[]) => ({ and })
const open = is('done', false), invoices = is('kind', 'invoice', 'prepayment_invoice'), live = { field: 'status', op: 'not_in', value: ['draft', 'pending_approval', 'approved', 'void'] }, openDeal = { field: 'closed_at', op: 'empty' }
type D = [key: string, area: Area, needs: Module, type: WidgetType, title: string, about: string, settings: ReportSettings]
const MADE: D[] = [
  ['tasks-by-person', 'Tasks', 'work', 'bar', 'Open tasks by person', 'Who is carrying how much, across every board.', q('tasks', 'count', [['assignee']], open)],
  ['overdue-by-person', 'Tasks', 'work', 'bar', 'Overdue tasks by person', 'Work that is past its date and not done.', q('tasks', 'count', [['assignee']], is('overdue', true))],
  ['overdue-by-board', 'Tasks', 'work', 'bar', 'Overdue tasks by board', 'Where work is slipping.', q('tasks', 'count', [['board_id']], is('overdue', true))],
  ['tasks-by-status', 'Tasks', 'work', 'donut', 'Tasks by status', 'How far along the work is, across every board.', q('tasks', 'count', [['status']])],
  ['tasks-coming-up', 'Tasks', 'work', 'bar', 'What is due, week by week', 'Open tasks by the week they are due.', { ...q('tasks', 'count', [['due', 'week']], all(open, { field: 'due', op: 'not_empty' })), date_field: 'due' }],
  ['tasks-created', 'Tasks', 'work', 'area', 'New tasks over time', 'How fast work comes in.', { ...q('tasks', 'count', [['created_at', 'week']]), date_field: 'created_at', filters: { period: 'last_90' } }],
  ['unassigned', 'Tasks', 'work', 'bar', 'Tasks nobody owns', 'Open tasks without a person, by board.', q('tasks', 'count', [['board_id']], all(open, { field: 'assignee', op: 'empty' }))],
  ['tasks-by-project', 'Tasks', 'projects', 'stacked_bar', 'Done and open by project', 'Progress of each project’s task list.', q('tasks', 'count', [['project_id'], ['done']], { field: 'project_id', op: 'not_empty' })],
  ['portfolio-health', 'Delivery', 'projects', 'donut', 'Project health', 'Active projects on track, at risk and off track.', q('projects', 'count', [['health']], is('status', 'active'))],
  ['projects-at-risk', 'Delivery', 'projects', 'list', 'Projects that need attention', 'Active projects at risk or off track, with who runs them.', { source: 'projects', filter: all(is('status', 'active'), is('health', 'at_risk', 'off_track')) as never, columns: ['company_id', 'manager_id', 'health', 'due_date'], sort: 'due_date' }],
  ['projects-by-manager', 'Delivery', 'projects', 'stacked_bar', 'Projects by manager', 'How many projects each manager runs, and their health.', q('projects', 'count', [['manager_id'], ['health']], is('status', 'active'))],
  ['projects-ending', 'Delivery', 'projects', 'list', 'Projects ending soon', 'Due in the next 30 days.', { source: 'projects', filter: is('status', 'active', 'planned') as never, columns: ['company_id', 'manager_id', 'status', 'due_date'], sort: 'due_date', date_field: 'due_date', filters: { period: 'next_30' } }],
  ['open-risks', 'Delivery', 'projects', 'list', 'Open risks and issues', 'The most serious first, from every project.', { source: 'risks', filter: is('status', 'open', 'mitigating') as never, columns: ['kind', 'project_id', 'severity', 'owner_id', 'due_date'], sort: '-severity' }],
  ['hours-by-project', 'People and time', 'time', 'bar', 'Hours by project', 'Where the time went.', { ...q('time_entries', 'sum:minutes', [['project_id']], { field: 'status', op: 'ne', value: 'planned' }), format: 'minutes', date_field: 'date', filters: { period: 'this_month' } }],
  ['hours-by-week', 'People and time', 'time', 'stacked_bar', 'Billable hours by week', 'Billable against other time.', { ...q('time_entries', 'sum:minutes', [['date', 'week'], ['billable']], { field: 'status', op: 'ne', value: 'planned' }), format: 'minutes', date_field: 'date', filters: { period: 'last_90' } }],
  ['time-by-type', 'People and time', 'time', 'donut', 'Hours by type of work', 'What kind of work fills the week.', { ...q('time_entries', 'sum:minutes', [['work_type_id']], { field: 'status', op: 'ne', value: 'planned' }), format: 'minutes', date_field: 'date', filters: { period: 'this_quarter' } }],
  ['time-off', 'People and time', 'time', 'list', 'Who is away', 'Time off in the next 30 days.', { source: 'time_off', filter: is('status', 'requested', 'approved') as never, columns: ['user_id', 'start_date', 'end_date', 'status'], sort: 'start_date', date_field: 'start_date', filters: { period: 'next_30' } }],
  ['pipeline-by-stage', 'Sales', 'crm', 'funnel', 'Pipeline by stage', 'Value of open deals at each step.', q('deals', 'sum:value_base', [['stage_id']], openDeal)],
  ['closing-soon', 'Sales', 'crm', 'list', 'Deals about to close', 'Expected in the next 30 days.', { source: 'deals', filter: openDeal as never, columns: ['company_id', 'stage_id', 'value', 'expected_close', 'owner_id'], sort: 'expected_close', date_field: 'expected_close', filters: { period: 'next_30' } }],
  ['deals-by-source', 'Sales', 'crm', 'donut', 'Where deals come from', 'Deals by source.', { ...q('deals', 'count', [['source']]), date_field: 'created_at', filters: { period: 'this_year' } }],
  ['lost-reasons', 'Sales', 'crm', 'bar', 'Why deals are lost', 'Reasons given when a deal was closed as lost.', { ...q('deals', 'count', [['lost_reason']], { field: 'lost_reason', op: 'not_empty' }), date_field: 'closed_at', filters: { period: 'this_year' } }],
  ['sales-activity', 'Sales', 'crm', 'stacked_bar', 'Calls, meetings and emails', 'What each person did to win work.', { ...q('activities', 'count', [['owner_id'], ['kind']]), date_field: 'starts_at', filters: { period: 'last_30' } }],
  ['invoiced-by-month', 'Money', 'finance', 'bar', 'Invoiced by month', 'Totals sent to clients, in your own currency.', { ...q('documents', 'sum:total_base', [['issue_date', 'month']], all(invoices, live)), format: 'money', date_field: 'issue_date', filters: { period: 'this_year' } }],
  ['overdue-invoices', 'Money', 'finance', 'list', 'Overdue invoices', 'Who to remind today.', { source: 'documents', filter: all(invoices, is('status', 'overdue')) as never, columns: ['company_id', 'due_date', 'balance', 'owner_id'], sort: 'due_date' }],
  ['quotes-waiting', 'Money', 'finance', 'list', 'Quotes waiting for an answer', 'Sent and not yet accepted or declined.', { source: 'documents', filter: all(is('kind', 'quote'), is('status', 'sent', 'viewed')) as never, columns: ['title', 'company_id', 'total', 'issue_date', 'due_date'], sort: 'issue_date' }],
  ['expenses-by-category', 'Money', 'finance', 'donut', 'Expenses by category', 'What money is spent on.', { ...q('expenses', 'sum:amount_base', [['category']], is('status', 'approved', 'reimbursed')), format: 'money', date_field: 'date', filters: { period: 'this_quarter' } }],
  ['revenue-by-client', 'Clients', 'finance', 'bar', 'Invoiced by client', 'Your largest clients this year.', { ...q('documents', 'sum:total_base', [['company_id']], all(invoices, live)), format: 'money', date_field: 'issue_date', filters: { period: 'this_year' } }],
  ['projects-by-client', 'Clients', 'projects', 'stacked_bar', 'Projects by client', 'Work under way for each client, by health.', q('projects', 'count', [['company_id'], ['health']], is('status', 'active', 'planned'))],
  ['hours-by-client', 'Clients', 'time', 'bar', 'Hours by client', 'Time spent for each client.', { ...q('time_entries', 'sum:minutes', [['company_id']], { field: 'status', op: 'ne', value: 'planned' }), format: 'minutes', date_field: 'date', filters: { period: 'this_quarter' } }],
  ['new-clients', 'Clients', 'crm', 'bar', 'New clients by month', 'Companies added as clients.', { ...q('companies', 'count', [['created_at', 'month']], is('kind', 'client')), date_field: 'created_at', filters: { period: 'this_year' } }],
]
const DEEP: Record<string, Area> = { utilization: 'People and time', time: 'People and time', 'team-performance': 'People and time', billable: 'People and time', 'quoted-vs-actual': 'Delivery', targets: 'Money', 'revenue-forecast': 'Money' }
export const LIBRARY: Ready[] = [...MADE.map(([key, area, needs, type, title, about, settings]): Ready => ({ key, area, needs, type, title, about, settings, href: `/reports/ready/${key}` })),
  ...REPORTS.map((r): Ready => ({ key: r.name, area: DEEP[r.name] ?? (r.group === 'Sales' ? 'Sales' : r.group === 'Money' ? 'Money' : 'Delivery'), needs: r.needs, type: 'report', title: r.title, about: r.about, href: `/reports/${r.name}` }))]
export const ready = (key: string) => LIBRARY.find((r) => r.key === key && r.settings)
/** What people type when they look for a report, matched against its name, its description and its area. */
export function search(list: Ready[], text: string): Ready[] { const words = text.toLowerCase().split(/\s+/).filter(Boolean); return list.filter((r) => { const t = `${r.title} ${r.about} ${r.area}`.toLowerCase(); return words.every((w) => t.includes(w)) }) }
