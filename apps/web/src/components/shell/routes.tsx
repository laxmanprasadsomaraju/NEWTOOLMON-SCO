'use client'
import { lazy, type ComponentType, type ReactNode } from 'react'
import { FileText, Shapes, Sparkles, type LucideIcon } from 'lucide-react'
import { titleFor } from '@/components/settings/nav'
import { FOOT, NAV } from './nav'

/** Every page that can stand in a pane, by its address. `src/app/(app)/(main)` has the same list; `panes.test.ts` compares the two. */
type P = Record<string, string>
type Def = { path: string; title: string; render: (p: P) => ReactNode }
const page = <T extends object>(load: () => Promise<Record<string, unknown>>, name: string) => lazy(() => load().then((m) => ({ default: m[name] as ComponentType<T> })))
const d = (path: string, title: string, load: () => Promise<unknown>, name: string, as?: Record<string, string>): Def => { const C = page<P>(load as () => Promise<Record<string, unknown>>, name); return { path, title, render: (p) => <C key={Object.values(p).join('/')} {...(as ? Object.fromEntries(Object.entries(as).map(([k, v]) => [k, p[v]!])) : p)} /> } }
const crm = () => import('@/components/crm/companies-page')
export const ROUTES: Def[] = [
  d('/home', 'Home', () => import('@/components/home'), 'Home'), d('/inbox', 'Inbox', () => import('@/components/inbox'), 'Inbox'), d('/my-work', 'My work', () => import('@/components/boards/my-work'), 'MyWork'),
  d('/assistant', 'Assistant', () => import('@/components/assistant'), 'AssistantPage'),
  d('/access', 'Requests for access', () => import('@/components/boards/access'), 'AccessRequests'),
  d('/boards', 'Boards', () => import('@/components/boards/board-index'), 'BoardIndex'), d('/boards/[id]', 'Board', () => import('@/components/boards/board-page'), 'BoardPage'), d('/items/[id]', 'Item', () => import('@/components/boards/item-page'), 'ItemPage'),
  d('/calendar', 'Calendar', () => import('@/components/calendar/calendar-page'), 'CalendarPage'), d('/my-week', 'My week', () => import('@/components/time/my-week-page'), 'MyWeekPage'), d('/time', 'Time', () => import('@/components/time/time-page'), 'TimePage'), d('/time-off', 'Time off', () => import('@/components/time/time-off-page'), 'TimeOffPage'), d('/planner', 'Planner', () => import('@/components/planner/planner-page'), 'PlannerPage'),
  d('/docs', 'Docs', () => import('@/components/docs/start'), 'DocsStart'), d('/docs/[id]', 'Doc', () => import('@/components/docs/page'), 'DocPage'), d('/canvas', 'Canvases', () => import('@/components/canvas/list'), 'CanvasList'), d('/canvas/[id]', 'Canvas', () => import('@/components/canvas/page'), 'CanvasPage'),
  d('/deals', 'Deals', () => import('@/components/crm/deals-page'), 'DealsPage'), d('/companies', 'Companies', crm, 'CompaniesPage'), d('/companies/[id]', 'Company', () => import('@/components/crm/company-page'), 'CompanyPage'), d('/contacts', 'Contacts', () => import('@/components/crm/contacts-page'), 'ContactsPage'),
  d('/projects', 'Projects', () => import('@/components/projects/projects-page'), 'ProjectsPage'), d('/projects/[id]', 'Project', () => import('@/components/projects/project-page'), 'ProjectPage'),
  d('/quotes', 'Quotes', () => import('@/components/finance/quotes-page'), 'QuotesPage'), d('/ready-to-invoice', 'Ready to invoice', () => import('@/components/finance/ready'), 'ReadyPage'), d('/to-chase', 'To send and to chase', () => import('@/components/finance/chase'), 'ChasePage'), d('/bank', 'Bank', () => import('@/components/finance/bank-page'), 'BankPage'), d('/tax-overview', 'Tax overview', () => import('@/components/finance/tax-overview'), 'TaxOverviewPage'), d('/invoices', 'Invoices', () => import('@/components/finance/invoices-page'), 'InvoicesPage'), d('/designs/[id]', 'Design', () => import('@/components/finance/design-editor'), 'DesignEditor'), d('/documents/[id]', 'Document', () => import('@/components/finance/document-page'), 'DocumentPage'), d('/purchasing', 'Purchasing', () => import('@/components/finance/purchasing-page'), 'PurchasingPage'), d('/expenses', 'Expenses', () => import('@/components/finance/expenses-page'), 'ExpensesPage'), d('/products', 'Products and rates', () => import('@/components/finance/products-page'), 'ProductsPage'), d('/retainers', 'Retainers', () => import('@/components/finance/retainers-page'), 'RetainersPage'),
  d('/agreements', 'Agreements', () => import('@/components/agreements/list-page'), 'AgreementsPage'), d('/agreements/calendar', 'Contract calendar', () => import('@/components/agreements/calendar-page'), 'CalendarPage'), d('/agreements/clauses', 'Clauses', () => import('@/components/agreements/clauses-page'), 'ClausesPage'), d('/agreements/templates', 'Agreement templates', () => import('@/components/agreements/templates-page'), 'TemplatesPage'), d('/agreements/templates/[id]', 'Template', () => import('@/components/agreements/template-page'), 'TemplatePage'), d('/agreements/[id]', 'Agreement', () => import('@/components/agreements/agreement-page'), 'AgreementPage'),
  d('/rooms', 'Rooms', () => import('@/components/agreements/rooms-page'), 'RoomsPage'), d('/rooms/[id]', 'Room', () => import('@/components/agreements/rooms-page'), 'RoomPage'),
  d('/dashboards/gallery', 'Ready-made dashboards', () => import('@/components/dashboards/gallery'), 'Gallery'), d('/dashboards/gallery/[key]', 'Ready-made dashboard', () => import('@/components/dashboards/gallery'), 'GalleryPreview', { id: 'key' }),
  d('/d/[name]', 'Dashboard', () => import('@/components/dashboards/address'), 'NamedPage'),
  d('/dashboards', 'Dashboards', () => import('@/components/dashboards/list'), 'DashboardList'), d('/dashboards/[id]', 'Dashboard', () => import('@/components/dashboards/page'), 'DashboardPage'), d('/goals', 'Goals', () => import('@/components/goals'), 'Goals'),
  d('/reports/drill', 'Records behind a figure', () => import('@/components/reports/drill'), 'DrillPage'),
  d('/reports', 'Reports', () => import('@/components/reports/reports-page'), 'ReportsPage'), d('/reports/saved', 'Saved reports', () => import('@/components/reports/saved-list'), 'SavedReports'), d('/reports/new', 'New report', () => import('@/components/reports/builder'), 'NewReport'), d('/reports/ready/[id]', 'Report', () => import('@/components/reports/builder'), 'ReadyReport'), d('/reports/saved/[id]', 'Report', () => import('@/components/reports/builder'), 'SavedReport'), d('/reports/[name]', 'Report', () => import('@/components/reports/report-page'), 'ReportPage'),
  d('/graph', 'Connections', () => import('@/components/graph'), 'GraphPage'), d('/context', 'Context', () => import('@/components/context'), 'ContextPage'), d('/ontology', 'Ontology', () => import('@/components/ontology'), 'OntologyPage'), d('/ontology/[type]/[id]', 'Record links', () => import('@/components/ontology/record-graph'), 'RecordGraph'),
  d('/r', 'All records', () => import('@/components/browse'), 'BrowseAll'), d('/r/[resource]', 'Records', () => import('@/components/browse'), 'Browse'), d('/r/[resource]/[id]', 'Record', () => import('@/components/browse/record'), 'RecordPage'),
  d('/automations', 'Automate', () => import('@/components/automations/page'), 'AutomationsPage'), d('/automations/[id]', 'Workflow', () => import('@/components/automations/flow/builder'), 'BuilderPage'), d('/import', 'Import data', () => import('@/components/import'), 'ImportPage'), d('/duplicates', 'Duplicates', () => import('@/components/duplicates'), 'DuplicatesPage'), d('/trash', 'Trash', () => import('@/components/boards/trash'), 'Trash'), d('/setup', 'Set up', () => import('@/components/setup'), 'SetupPage'),
  d('/help', 'Help', () => import('@/components/help'), 'Help'), d('/help/[id]', 'Help', () => import('@/components/help'), 'HelpArticle'), d('/help/how-to/[id]', 'How to', () => import('@/components/help/use-cases'), 'UseCasePage'),
  d('/settings/[section]', 'Settings', () => import('@/components/settings'), 'SettingsPage'),
]
/** The page at an address, with a fixed word before a variable one. */
export function match(href: string): { def: Def; params: P } | null {
  const path = href.split(/[?#]/)[0]!.replace(/\/$/, ''), at = (path === '/settings' ? '/settings/profile' : path).split('/'); let best: { def: Def; params: P; open: number } | null = null
  for (const def of ROUTES) { const want = def.path.split('/'); if (want.length !== at.length) continue; const params: P = {}; if (!want.every((w, i) => { if (!w.startsWith('[')) return w === at[i]; try { params[w.slice(1, -1)] = decodeURIComponent(at[i]!) } catch { return false } return !!at[i] })) continue; const open = Object.keys(params).length; if (!best || open < best.open) best = { def, params, open } }
  return best
}
const ICONS = new Map([...NAV.flatMap((s) => s.links), ...FOOT].map((l) => [l.href.split('/')[1]!, l.icon]))
const LIKE: Record<string, string> = { items: 'my-work', documents: 'invoices', r: 'ontology' }
export const iconFor = (href: string): LucideIcon => { const k = href.split(/[/?#]/)[1] ?? ''; return ICONS.get(k) ?? ICONS.get(LIKE[k] ?? '') ?? (k === 'access' ? FileText : k === 'assistant' ? Sparkles : Shapes) }
/** A list is called what the sidebar calls it; a page about one thing carries that thing's name. */
export const ownName = (href: string) => !!match(href)?.def.path.includes('[')
export const nameFor = (href: string) => { const m = match(href); return m ? (m.def.path === '/settings/[section]' && titleFor(m.params.section!)) || m.def.title : 'Page' }
