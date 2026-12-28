import type { Module } from '@/lib/data'
export type Step = { key: string; group: string; title: string; body: string; href: string; action: string; needs?: Module; optional?: boolean }
/** What there is to set up. Whether a step is done comes from `GET /setup`, which looks at what exists. */
export const ORG_STEPS: Step[] = [
  { key: 'company', group: 'Your organisation', title: 'Check the basics', body: 'Currency, time zone, working days and hours. Reports and the planner count with them.', href: '/settings/organisation', action: 'Open settings' },
  { key: 'details', group: 'Your organisation', title: 'Put your company on your papers', body: 'Logo, address, tax number and how clients pay you. Invoices, quotes and contracts show them.', href: '/settings/company', action: 'Add your details', needs: 'finance' },
  { key: 'people', group: 'Your organisation', title: 'Invite your team', body: 'Work gets assigned, seen and finished when everyone is here.', href: '/settings/members', action: 'Invite people' },
  { key: 'access', group: 'Your organisation', title: 'Decide who sees what', body: 'Access bundles give a job, such as consultant or bookkeeper, exactly the records it needs.', href: '/settings/bundles', action: 'Make a bundle', optional: true },
  { key: 'two_factor', group: 'Your organisation', title: 'Protect your own sign-in', body: 'A second factor keeps the account that can change everything safe.', href: '/settings/security', action: 'Turn it on' },
  { key: 'protection', group: 'Your organisation', title: 'Set the security rules', body: 'Company sign-in, session limits, allowed networks and who may share or export. A checklist shows what is open.', href: '/settings/protection', action: 'Open the checklist', optional: true },
  { key: 'email', group: 'Your organisation', title: 'Connect email', body: 'Invitations, reminders and documents are sent through your own mail server. Whoever runs the server sets SMTP_URL.', href: '/settings/email', action: 'See email' },
  { key: 'import', group: 'Your work', title: 'Bring your data in', body: 'Spreadsheets or another tool. You check the mapping first and can undo it.', href: '/import', action: 'Import data', needs: 'work', optional: true },
  { key: 'duplicates', group: 'Your work', title: 'Clear up doubles', body: 'Records that look the same are found every day. Compare and merge them, and undo it if you must.', href: '/duplicates', action: 'See duplicates', needs: 'crm', optional: true },
  { key: 'boards', group: 'Your work', title: 'Create your first board', body: 'Start from a template: tasks, a pipeline, a content calendar and more.', href: '/boards', action: 'Choose a template', needs: 'work' },
  { key: 'automate', group: 'Your work', title: 'Let routine steps run by themselves', body: 'Reminders, approvals and follow-ups from ready-made templates.', href: '/automations?tab=templates', action: 'Browse templates', needs: 'work', optional: true },
  { key: 'alerts', group: 'Your work', title: 'Get told when something needs you', body: 'A budget runs out, an invoice is overdue, a deal is stuck: one message at the right moment.', href: '/automations?tab=alerts', action: 'Choose an alert', needs: 'work', optional: true },
  { key: 'dashboard', group: 'Your work', title: 'See it all on one page', body: 'Put the figures you check every week on a dashboard.', href: '/dashboards', action: 'Make a dashboard', needs: 'work', optional: true },
  { key: 'clients', group: 'Clients and money', title: 'Add your clients', body: 'Quotes, projects, invoices and talks all belong to a company.', href: '/companies', action: 'Add a company', needs: 'crm' },
  { key: 'rates', group: 'Clients and money', title: 'Set rates and weekly hours', body: 'Budgets, margins and invoices from tracked time need them.', href: '/settings/people', action: 'Set rates', needs: 'finance' },
  { key: 'project', group: 'Clients and money', title: 'Start a project', body: 'From an accepted quote, a template or empty.', href: '/projects', action: 'Start a project', needs: 'projects' },
  { key: 'signing', group: 'Clients and money', title: 'Prepare papers to sign', body: 'Turn the contract you send most often into a template.', href: '/agreements/templates', action: 'Make a template', needs: 'agreements', optional: true },
]
export const MY_STEPS: Step[] = [
  { key: 'time', group: 'For you', title: 'Log your first hours', body: 'Type them in your week, or start a timer.', href: '/time', action: 'Open Time', needs: 'time' },
  { key: 'comment', group: 'For you', title: 'Say something where the work is', body: 'Open an item and write an update. Type @ to reach a colleague.', href: '/my-work', action: 'Open My work', needs: 'work' },
  { key: 'notifications', group: 'For you', title: 'Choose what reaches you', body: 'Decide which news comes by email too.', href: '/settings/notifications', action: 'Choose' },
  { key: 'two_factor', group: 'For you', title: 'Protect your sign-in', body: 'Add a second factor to your account.', href: '/settings/security', action: 'Turn it on' },
  { key: 'tools', group: 'For you', title: 'Connect your assistant or scripts', body: 'An access token lets AI tools, the command line and the API work as you.', href: '/settings/api', action: 'Make a token', optional: true },
]
