/** What the website says until somebody changes it under Content, Website. Kept apart from Payload so that the page also shows when its database is away. */
export const SCREENS = ['dashboard', 'board', 'project', 'my-week', 'invoice', 'portal', 'planner', 'report-builder', 'onboarding', 'agents'] as const
export const SCENES = ['deal', 'quote', 'project', 'hours', 'invoice'] as const
export type Scene = (typeof SCENES)[number]
export type Role = { name: string; title: string; text: string; screen: (typeof SCREENS)[number]; picture?: string | null }
export type Website = {
  shown: boolean; front: boolean; headline: string; lead: string; source: string; storyTitle: string; storyText: string; steps: { scene: Scene; title: string; text: string }[]
  rolesTitle: string; roles: Role[]; agentsTitle: string; agentsText: string; ownTitle: string; own: { title: string; text: string }[]; startTitle: string; startText: string; questions: { question: string; answer: string }[]
}
export const DEFAULT_WEBSITE: Website = {
  shown: true, front: false,
  headline: 'Run the work and the business around it.',
  lead: 'Keystead holds clients, quotes, projects, hours and invoices in one place. It is open source, and it runs on your own server.',
  source: 'https://github.com/laxmanprasadsomaraju/NEWTOOLMON-SCO',
  storyTitle: 'Typed once. Paid once.',
  storyText: 'Follow one job through Keystead. Watch the figure at the bottom: nobody types it a second time.',
  steps: [
    { scene: 'deal', title: 'A client asks', text: 'The request becomes a deal with a value and a next step. You see at any time what is likely to come in.' },
    { scene: 'quote', title: 'You send a quote', text: 'Lines come from your price list. The client opens a link, reads it on any device and accepts with a click.' },
    { scene: 'project', title: 'The quote becomes a project', text: 'Budget, phases, tasks and planned hours are there already. You choose who does what, and see who has room.' },
    { scene: 'hours', title: 'The team logs its time', text: 'Assigned tasks wait in everybody’s week. One click and a duration are enough, and the budget moves along.' },
    { scene: 'invoice', title: 'The invoice writes itself', text: 'Send it as PDF, Word or web page. When the bank statement comes in, the payment finds its invoice.' },
  ],
  rolesTitle: 'Everybody opens the same system and sees their own part.',
  roles: [
    { name: 'Owner', title: 'How the business is doing', text: 'Pipeline, hours, margin and open invoices on one page. Click a figure and you are at the records behind it.', screen: 'dashboard' },
    { name: 'Project manager', title: 'Who is on what, and what is late', text: 'Boards, Gantt and a planner that share the same tasks. When somebody is away, their work goes to a colleague and comes back.', screen: 'planner' },
    { name: 'Consultant', title: 'My week, already filled in', text: 'Tasks, bookings and meetings are suggested as time. Check them, correct them, send the week.', screen: 'my-week' },
    { name: 'Finance', title: 'From hours to paid', text: 'Invoices from tracked work or milestones, bank statements matched to them, supplier payments that need a second yes.', screen: 'invoice' },
    { name: 'Client', title: 'One page with what concerns them', text: 'Progress, documents, messages and what is waiting for their answer. They see nothing you haven’t shared.', screen: 'portal' },
    { name: 'New colleague', title: 'A first week with a plan', text: 'Numbered steps with documents, videos and questions, written once for each role. You see where people get stuck.', screen: 'onboarding' },
  ],
  agentsTitle: 'Let agents work, and keep the last word.',
  agentsText: 'Nearly everything you can do on the screen, an AI agent can do through MCP, the command line or the API. You decide what it may see and touch. Steps that matter wait for a person.',
  ownTitle: 'Yours, down to the database.',
  own: [
    { title: 'Your server', text: 'It runs in Docker on a machine you choose. Your data stays there, and nobody needs an account with us.' },
    { title: 'Your structure', text: 'Add columns, colours, tables, links and formulas where you need them. They appear in the API at the same moment.' },
    { title: 'Your data in and out', text: 'Bring spreadsheets or connect another tool, check the mapping, undo it if it was wrong. Take everything out again whenever you like.' },
    { title: 'Your rules', text: 'Two-factor sign-in, passkeys, single sign-on, limits per client and project, a log that shows tampering, and one switch that stops everything.' },
  ],
  startTitle: 'Running in three commands.',
  startText: 'You need a machine with Docker. The first person to register owns the organisation.',
  questions: [
    { question: 'What does it cost?', answer: 'Nothing. Keystead is free software under the Apache 2.0 licence. You pay for the server it runs on, and for an AI provider if you connect one.' },
    { question: 'Is it ready for real client data?', answer: 'Try it first. Nearly a thousand automatic tests run on every change, but no outside specialist has tested its security yet, and some connections, such as a real bank or signing provider, have only been tried against stand-ins. The status page in the repository says which.' },
    { question: 'Can we move over from another tool?', answer: 'Yes. Import CSV, Excel or JSON, or connect the other tool with its access token. You see what is new, known or unclear before anything is saved.' },
    { question: 'Are signatures valid?', answer: 'Documents are sealed, and every step is recorded. What a signature needs depends on the country and the document, so ask a lawyer about the important ones. Qualified signatures come from a certified provider that you connect.' },
  ],
}
