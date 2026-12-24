import type { Module } from '@/lib/data'
export type Guide = { title: string; needs?: Module; steps: { text: string; href?: string; link?: string }[] }
export const GUIDES: Guide[] = [
  { title: 'Set up your organisation', steps: [{ text: 'Check the currency, time zone and working hours.', href: '/settings/organisation', link: 'Organisation' }, { text: 'Invite people and choose what each of them can see.', href: '/settings/members', link: 'Members' }, { text: 'Give people rates and weekly hours, so budgets and the planner add up.', href: '/settings/people', link: 'Rates and capacity' }] },
  { title: 'Bring your work over', needs: 'work', steps: [{ text: 'Import a spreadsheet, an export file or another service. You see what each column becomes before anything is saved.', href: '/import', link: 'Import data' }, { text: 'If the result is not right, undo the whole import from its history and try again.' }, { text: 'Clients and contacts that are there twice are found for you. Compare them and merge.', href: '/duplicates', link: 'Duplicates' }] },
  { title: 'Plan and do the work', needs: 'work', steps: [{ text: 'Create a board from a template and shape its columns and statuses.', href: '/boards', link: 'Boards' }, { text: 'Open the same items as a table, kanban, calendar or timeline by adding views.' }, { text: 'See everything assigned to you in one list.', href: '/my-work', link: 'My work' }, { text: 'Let routine steps happen by themselves.', href: '/automations', link: 'Automations' }] },
  { title: 'From deal to invoice', needs: 'crm', steps: [{ text: 'Follow opportunities through your pipeline.', href: '/deals', link: 'Deals' }, { text: 'Turn an accepted quote into a project with its budget and tasks.', href: '/projects', link: 'Projects' }, { text: 'Track time against it, then invoice the time, a milestone or a retainer.', href: '/time', link: 'Time' }] },
  { title: 'See how things are going', steps: [{ text: 'Build a dashboard from any records, and share it with a link.', href: '/dashboards', link: 'Dashboards' }, { text: 'Set goals whose progress comes from the real figures.', href: '/goals', link: 'Goals' }] },
  { title: 'Connect other tools', steps: [{ text: 'Create an access token for the API, the command line or an AI assistant.', href: '/settings/api', link: 'API, CLI and AI tools' }] },
]
/** `mod` is shown as the Command or Ctrl key, whichever this device has. */
export const SHORTCUTS: { title: string; keys: [string[], string][] }[] = [
  { title: 'Everywhere', keys: [[['mod', 'K'], 'Search, jump to a page or create something'], [['Esc'], 'Close what is open']] },
  { title: 'Inbox', keys: [[['J'], 'Next'], [['K'], 'Previous'], [['E'], 'Archive'], [['U'], 'Mark read or unread']] },
  { title: 'Board table', keys: [[['Arrows'], 'Move between cells'], [['Shift', 'Arrows'], 'Select several cells'], [['Enter'], 'Edit the cell'], [['Shift', 'Enter'], 'Open the item'], [['Shift', 'Space'], 'Pick the row'], [['mod', 'A'], 'Pick every row'], [['mod', 'C'], 'Copy cells'], [['mod', 'V'], 'Paste, also from a spreadsheet'], [['Delete'], 'Clear cells'], [['Alt', 'Up or Down'], 'Move the item']] },
  { title: 'Writing', keys: [[['/'], 'Insert a heading, list, table or image'], [['@'], 'Mention someone'], [['mod', 'B'], 'Bold'], [['mod', 'I'], 'Italic'], [['mod', 'Enter'], 'Send an update']] },
]
