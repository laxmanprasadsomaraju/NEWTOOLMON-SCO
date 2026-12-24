// The use cases of the help centre, done for real in a browser. One source for three things: a test that every step still works,
// the pictures, and the texts in the app (`src/content/use-cases.json`) and in `docs/use-cases`.
//   node apps/web/e2e/use-cases.cjs demo.json            tries every step
//   node apps/web/e2e/use-cases.cjs demo.json pictures   also takes the pictures and writes the texts
//   node apps/web/e2e/use-cases.cjs check                fails when the written texts are out of date (no app needed)
// `ONLY=id,id` runs a few of them.
const { readFileSync, writeFileSync, mkdirSync, existsSync, readdirSync, rmSync } = require('node:fs'), { join } = require('node:path')
const web = join(__dirname, '..'), docs = join(web, '../../docs/use-cases'), pics = join(web, 'public/help'), out = join(web, 'src/content/use-cases.json')
const [arg, mode] = process.argv.slice(2), d = arg && arg !== 'check' ? JSON.parse(readFileSync(arg, 'utf8')) : { ids: {}, url: '' }, { ids } = d
const cases = [], day = (n) => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10)
/** step: [what to do, page to open in the app, fn(page), id of the control to point at] */
const use = (id, about, steps) => cases.push({ id, ...about, steps })
const is = (ok, why) => { if (!ok) throw new Error(why) }
const at = (p, id, n = 0) => p.locator(`[data-action="${id}"]:visible`).nth(n)
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const go = (p, path) => p.goto(d.url + path)
const see = (p, text) => p.getByText(text).filter({ visible: true }).first().waitFor()
const dialog = (p) => p.getByRole('dialog').last()
/** Picks an option in one of our select boxes. */
const pick = async (p, box, text) => { await box.click(); const list = p.getByRole('listbox').last(); await list.waitFor(); const o = list.getByRole('option', { name: text }).first(); await o.click(); await list.waitFor({ state: 'hidden' }).catch(() => p.keyboard.press('Escape')) }
const label = (p, l) => dialog(p).getByLabel(l).first()
const newBoard = async (p, template, name) => { await go(p, '/boards'); await at(p, 'boards.board-index.new-board').click(); await dialog(p).getByRole('radio', { name: template }).click(); await label(p, 'Name').fill(name) }
const createBoard = async (p) => { await at(p, 'boards.new-board.create-board').click(); await p.waitForURL(/\/boards\/[0-9a-f-]{36}/); await at(p, 'boards.toolbar.filter').waitFor() }
const view = async (p, name) => { await p.getByRole('tab', { name }).or(p.locator('[data-action="boards.view-tabs.open-name"]').filter({ hasText: name })).first().click(); await p.waitForTimeout(700) }
const newItem = async (p, name) => { const f = p.getByPlaceholder(/add (an? )?/i).filter({ visible: true }).first(); await f.fill(name); await f.press('Enter'); await see(p, name) }

// ── Getting started ──
use('first-day', { group: 'Getting started', title: 'Set up your organisation on day one', who: 'owners and admins', result: 'The basics are right, your team is invited and everyone sees what they should.', minutes: 15 }, [
  ['Open Set up. It lists what is worth doing first, and ticks steps off once the thing exists.', '/setup', async (p) => { await go(p, '/setup'); await see(p, 'Your organisation') }],
  ['Check the currency, time zone, working days and hours. Budgets, the planner and every report count with them.', '/settings/organisation', async (p) => { await go(p, '/settings/organisation'); await p.getByLabel('Name', { exact: true }).waitFor() }, 'settings.organisation.time-zone'],
  ['Invite people by email. Choose a role, and access bundles if they should see only part of the work.', '/settings/members', async (p) => { await go(p, '/settings/members'); await at(p, 'settings.members.invite-people').click(); await label(p, 'Email addresses').fill('noor@example.com') }, 'settings.invite-dialog.send-invitations'],
  ['They get a link to choose their own password. Until then you see the invitation here and can copy the link or withdraw it.', '/settings/members', async (p) => { await at(p, 'settings.invite-dialog.send-invitations').click(); await see(p, 'noor@example.com') }],
])
use('daily-work', { group: 'Getting started', title: 'Get through your day', who: 'everyone', result: 'You see what is due, answer what waits for you, and finish work without looking for it.', minutes: 3 }, [
  ['Start on Home. Today, approvals, signatures and unread messages are all on one page. Customise hides what you don’t need.', '/home', async (p) => { await go(p, '/home'); await see(p, 'Coming up') }, 'home.customise'],
  ['Open the Inbox for mentions, assignments and answers. Archive what is done, snooze what has to wait.', '/inbox', async (p) => { await go(p, '/inbox'); await see(p, /Mina Okafor|Ada Moreno/) }],
  ['My work shows everything assigned to you on every board, by date. Change a status here and the board changes too.', '/my-work', async (p) => { await go(p, '/my-work'); await see(p, 'Draft care plan report') }],
  ['Click an item to read its history, answer in the conversation, add files or log time.', undefined, async (p) => { await p.getByText('Write launch announcement').first().click(); await see(p, /Please check the tone/) }],
])
use('access', { group: 'Getting started', title: 'Give people exactly the access their job needs', who: 'owners and admins', result: 'A bundle for each job, so a consultant sees their own projects and a bookkeeper sees the money.', minutes: 5 }, [
  ['Open Access bundles. Each bundle is a job: what people may open, and whose records they see.', '/settings/bundles', async (p) => { await go(p, '/settings/bundles'); await see(p, 'Consultant') }, 'settings.bundles.new-bundle'],
  ['Make one. Choose the areas, and whether they see everything, their team’s work or only their own.', undefined, async (p) => { await at(p, 'settings.bundles.new-bundle').click(); await label(p, 'Name').fill('Account manager'); await label(p, 'What it is for').fill('Looks after clients and their projects'); for (const [a, b] of [['Companies and deals', 'edit'], ['Projects', 'edit']]) await pick(p, label(p, a), new RegExp(b, 'i')) }, 'settings.bundles.whose-records-they-see'],
  ['Save it, and choose who has it. People can hold several bundles; they get everything those allow together.', undefined, async (p) => { await at(p, 'settings.bundles.save-changes').click(); await p.getByRole('dialog', { name: /Who has/ }).waitFor() }],
  ['Check it. “What they can see” shows a member’s access with real examples, before they sign in.', '/settings/members', async (p) => { await go(p, '/settings/members'); await see(p, 'Priya Nair'); await p.locator('[data-item]').filter({ hasText: 'Priya Nair' }).locator('[data-action="settings.members.options-for"]').click(); await p.getByRole('menuitem', { name: /can see/i }).click(); await see(p, /Projects/) }],
])
use('connect-agents', { group: 'Getting started', title: 'Let an AI assistant or a script work with your data', who: 'everyone', result: 'Your assistant, the command line and your own scripts work as you, with your access and no more.', minutes: 3 }, [
  ['Open API, CLI and AI tools. The page shows how to connect each kind of tool.', '/settings/api', async (p) => { await go(p, '/settings/api'); await at(p, 'settings.api-access.new-token').waitFor() }, 'settings.api-access.new-token'],
  ['Make a token. Give it only reading rights if it only has to look, and an end date.', undefined, async (p) => { await at(p, 'settings.api-access.new-token').click(); await label(p, 'What is it for?').fill('Weekly summary') }, 'settings.api-access.it-can'],
  ['Create it and copy it once. Revoke it here at any time; everything it did is in the audit log under your name.', undefined, async (p) => { await at(p, 'settings.api-access.create-token').click(); await see(p, /Copy your token/i); await p.evaluate(() => { for (const e of document.querySelectorAll('[role=dialog] input, [role=dialog] code, [role=dialog] pre')) { if ('value' in e && e.value) e.value = 'ks_example_not_a_real_token'; else if (e.childElementCount === 0) e.textContent = e.textContent.replace(/ks\w*_[\w-]{12,}/g, 'ks_example_not_a_real_token') } }) }],
])

// ── Winning work ──
use('win-client', { group: 'Winning work', title: 'Take a lead from first contact to won', who: 'sales and account managers', needs: 'crm', result: 'Every opportunity has a next step, and you know what is likely to come in.', minutes: 5 }, [
  ['Add the company.', '/companies', async (p) => { await go(p, '/companies'); await at(p, 'records.new').click(); await label(p, /^Name/).fill('Juniper Hotels'); await dialog(p).getByRole('button', { name: /^Create/ }).click(); await see(p, 'Juniper Hotels') }],
  ['Add the deal with its value and expected close date.', '/deals', async (p) => { await go(p, '/deals'); await at(p, 'crm.deals-page.new-deal').click(); await label(p, /^Name/).fill('Juniper booking site'); await label(p, 'Value').fill('26000'); await label(p, 'Expected close').fill(day(30)) }, 'records.save-changes'],
  ['Create it and it is on the board. Drag cards between stages as things move; each stage has its own probability.', undefined, async (p) => { await at(p, 'records.save-changes').click(); await see(p, 'Juniper booking site') }],
  ['Open a deal to note calls and meetings, plan the next step and write the quote from there.', undefined, async (p) => { await p.getByText('Juniper booking site').first().click(); await at(p, 'crm.deal-drawer.close').waitFor(); await p.waitForTimeout(500) }],
  ['Forecast adds up what you expect per month, weighted by probability.', undefined, async (p) => { await at(p, 'crm.deal-drawer.close').click(); await at(p, 'crm.deals-page.tabs.forecast').click(); await p.waitForTimeout(900) }, 'crm.deals-page.tabs.forecast'],
])
use('quote-to-project', { group: 'Winning work', title: 'Turn a quote into a project', who: 'account and project managers', needs: 'finance', result: 'The client accepts online, and phases, tasks and budget come from what you quoted.', minutes: 8 }, [
  ['Quotes show what is a draft, what waits for an answer and what was accepted.', '/quotes', async (p) => { await go(p, '/quotes'); await see(p, 'Brand refresh') }],
  ['Open one. Lines can be grouped in sections, be optional, and carry your cost, so you see the margin before you send it.', undefined, async (p) => { await p.getByText('Brand refresh').first().click(); await p.waitForURL(/documents\//); await p.getByRole('button', { name: 'Add line' }).waitFor(); await p.waitForTimeout(500) }],
  ['Send it. Your client reads it on a page of their own and accepts there. If they said yes by phone, mark it as accepted yourself.', undefined, async (p) => { await p.getByRole('button', { name: 'Send quote' }).click(); await dialog(p).getByLabel('Mark as sent without emailing').click(); await dialog(p).getByRole('button', { name: 'Mark as sent' }).click(); await dialog(p).waitFor({ state: 'hidden' }); await p.getByRole('button', { name: 'Mark as accepted' }).waitFor() }],
  ['Once it is accepted, create the project from it. Sections become phases, lines become tasks, and the hours become the budget.', undefined, async (p) => { await p.getByRole('button', { name: 'Mark as accepted' }).click(); await dialog(p).getByRole('button', { name: 'Mark as accepted' }).click(); await dialog(p).waitFor({ state: 'hidden' }); await p.getByRole('button', { name: /Create project|Convert/ }).first().click(); const m = p.getByRole('menuitem', { name: /project/i }); if (await m.count()) await m.first().click(); await see(p, /Create project from/) }],
  ['The project is ready to plan.', undefined, async (p) => { await dialog(p).getByRole('button', { name: 'Create project' }).click(); await p.waitForURL(/projects\/[0-9a-f-]{36}/); await see(p, 'Overview') }],
])
use('sign-contract', { group: 'Winning work', title: 'Send a contract and have it signed', who: 'anyone who sends contracts', needs: 'agreements', result: 'Both sides sign online, and you keep a sealed copy with the record of who did what and when.', minutes: 6 }, [
  ['Start from a template, an empty page or a PDF you already have.', '/agreements', async (p) => { await go(p, '/agreements'); await at(p, 'records.new').click(); await dialog(p).getByText('Statement of work').click(); await pick(p, label(p, 'Client'), 'Harbour Coffee') }, 'agreements.new-agreement.create-draft'],
  ['The draft already knows your client. Change the text, insert approved clauses, and place fields for each person.', undefined, async (p) => { await at(p, 'agreements.new-agreement.create-draft').click(); await p.waitForURL(/agreements\/[0-9a-f-]{36}/); await at(p, 'agreements.editor-page.send').waitFor(); await p.waitForTimeout(800) }, 'agreements.editor-page.send'],
  ['Follow every agreement in one list: who still has to act, what is signed, and what ends soon.', '/agreements', async (p) => { await go(p, '/agreements'); await see(p, /Statement of work/) }],
])
use('client-room', { group: 'Winning work', title: 'Give a client one page for the whole deal', who: 'account managers', needs: 'agreements', result: 'Proposal, files, papers to sign and next steps are on one link instead of in ten emails.', minutes: 4 }, [
  ['Open Rooms and make one for the client.', '/rooms', async (p) => { await go(p, '/rooms'); await at(p, 'records.new').click(); await label(p, /^Name/).fill('Harbour Coffee website') }, 'records.save-changes'],
  ['Add documents, files, links and steps with dates. You see what the client opened, and answer them right there.', undefined, async (p) => { await dialog(p).getByRole('button', { name: /^Create/ }).click(); await p.waitForTimeout(800); if (!/rooms\/./.test(p.url())) await p.getByText('Harbour Coffee website').first().click(); await p.waitForURL(/rooms\/[0-9a-f-]{36}/); await at(p, 'agreements.rooms-page.share').waitFor() }, 'agreements.rooms-page.share'],
])

// ── Delivering ──
use('plan-project', { group: 'Delivering', title: 'Plan a project with phases, dates and dependencies', who: 'project managers', needs: 'projects', result: 'Everyone sees what comes when, and late work shows what else it moves.', minutes: 8 }, [
  ['Open the project. The overview shows health, progress, budget and what comes next.', '/projects', async (p) => { await go(p, `/projects/${ids.project}`); await see(p, 'Overview') }],
  ['Under Plan, add phases and milestones. Milestones can carry an amount to invoice when they are reached.', undefined, async (p) => { await at(p, 'projects.project-page.number-completed.plan').click(); await at(p, 'projects.project-page.add-milestone').waitFor() }, 'projects.project-page.add-milestone'],
  ['Make a board for the detailed work. The project plan template has phases, dates and dependencies.', '/boards', async (p) => { await newBoard(p, /Project plan/, 'Harbour launch plan') }, 'boards.new-board.create-board'],
  ['The table is good for filling in. Add an item, then its person, status and dates.', undefined, async (p) => { await createBoard(p); await newItem(p, 'Move the domain') }],
  ['Add a Gantt view to see it over time. Link items that wait for each other, and save a baseline to compare with later.', undefined, async (p) => { const have = p.locator('[data-action="boards.view-tabs.open-name"]').filter({ hasText: /Gantt|Timeline/ }); if (await have.count()) await have.first().click(); else { await at(p, 'boards.view-tabs.add-view').click(); await p.getByRole('button', { name: /^Gantt/ }).click() } await p.waitForTimeout(1200) }],
])
use('staffing', { group: 'Delivering', title: 'Put the right people on the work', who: 'project and resource managers', needs: 'resourcing', result: 'Nobody is booked twice, and you promise dates your team can keep.', minutes: 4 }, [
  ['The planner shows each person’s bookings against the hours they have. Time off is taken out.', '/planner', async (p) => { await go(p, '/planner'); await see(p, 'Kai Lindqvist') }, 'planner.planner-page.find-who-is-free'],
  ['Ask who is free for the dates and hours you need. Add a role or skill to narrow it down.', undefined, async (p) => { await at(p, 'planner.planner-page.find-who-is-free').click(); await at(p, 'planner.availability-dialog.book').waitFor() }],
  ['Book them. A tentative booking keeps the place while the client decides.', undefined, async (p) => { await at(p, 'planner.availability-dialog.book').click(); await at(p, 'planner.booking-dialog.save-changes').waitFor(); await pick(p, label(p, 'Project'), 'Harbour website') }, 'planner.booking-dialog.save-changes'],
  ['The booking is on the planner. Drag it to move it, or pull its edge to make it longer.', undefined, async (p) => { await at(p, 'planner.booking-dialog.save-changes').click(); await dialog(p).waitFor({ state: 'hidden' }); await p.waitForTimeout(600) }],
])
use('log-time', { group: 'Delivering', title: 'Track time without thinking about it', who: 'everyone who logs hours', needs: 'time', result: 'Hours are on the right project the same day, ready to approve and invoice.', minutes: 2, as: 'member' }, [
  ['Start the timer when you begin. It runs on every page, and stopping it writes the entry.', '/home', async (p) => { await go(p, '/home'); await p.getByPlaceholder(/working on/i).fill('Menu page copy'); await at(p, 'home.work.start-timer').waitFor() }, 'home.work.start-timer'],
  ['Or fill in the week. Add a row for each project and type hours like 1:30 or 1.5.', '/time', async (p) => { await go(p, '/time'); await at(p, 'time.week-grid.add-row').click(); await pick(p, p.getByLabel('Project').last(), 'Harbour website'); await at(p, 'time.week-grid.add-row.add-row').click(); const cell = p.locator('table input:enabled').nth(3); await cell.fill('1:30'); await cell.press('Tab'); await see(p, /1:30/) }, 'time.week-grid.add-row'],
  ['Send the week for approval. Your manager approves it, or sends it back with a note.', undefined, async (p) => { await at(p, 'time.week-grid.submit-week').waitFor() }, 'time.week-grid.submit-week'],
])
use('watch-margin', { group: 'Delivering', title: 'See a budget problem while you can still fix it', who: 'project managers and owners', needs: 'projects', result: 'You know which projects lose money, and why, before the invoice goes out.', minutes: 4 }, [
  ['Projects shows health, budget used and margin for all of them.', '/projects', async (p) => { await go(p, '/projects'); await see(p, 'Harbour website') }, 'projects.projects-page.health'],
  ['Open one and choose Budget: planned hours and cost against what was really spent, per phase.', undefined, async (p) => { await go(p, `/projects/${ids.project}`); await at(p, 'projects.project-page.number-completed.budget').click(); await p.waitForTimeout(800) }],
  ['The profitability report compares clients, projects or people over any period.', '/reports/profitability', async (p) => { await go(p, '/reports/profitability'); await at(p, 'reports.report-page.group-by').waitFor(); await p.waitForTimeout(500) }, 'reports.report-page.group-by'],
])
use('client-portal', { group: 'Delivering', title: 'Let clients follow their own project', who: 'account and project managers', needs: 'projects', result: 'Clients see their projects, documents and messages, and nothing else.', minutes: 4 }, [
  ['On the project, open Client and choose what to share: tasks, messages, hours.', '/projects', async (p) => { await go(p, `/projects/${ids.project}`); await at(p, 'projects.project-page.number-completed.client').click(); await at(p, 'portal.team.invite').waitFor() }, 'portal.team.invite'],
  ['See it through their eyes before you invite anyone.', undefined, async (p) => { await at(p, 'portal.team.see-what-they-see').click(); await p.waitForTimeout(1500) }],
])
use('client-view', { group: 'Delivering', title: 'What your client sees', who: 'clients', result: 'A calm page with their projects, what waits for them, and a way to ask.', minutes: 2, as: 'client' }, [
  ['After signing in, clients see everything shared with them: projects, documents and papers to sign.', undefined, async (p) => { await go(p, '/portal'); await see(p, 'Harbour website') }],
  ['In a project they follow the tasks, download files and write to your team.', undefined, async (p) => { await go(p, `/portal/projects/${ids.project}`); await see(p, 'Could we see the new menu page this week?') }],
])
use('sprint', { group: 'Delivering', title: 'Run a product team in sprints', who: 'product and software teams', needs: 'work', result: 'A ranked backlog, a sprint everyone believes in, and a burndown that draws itself.', minutes: 6 }, [
  ['Make a board from the sprint template. It has a backlog, story points and statuses.', '/boards', async (p) => { await newBoard(p, /Sprint board/, 'Product team') }, 'boards.new-board.create-board'],
  ['Write stories into the backlog and give them points.', undefined, async (p) => { await createBoard(p); await newItem(p, 'Sign in with a passkey') }],
  ['Work from the kanban view. Limits per column show where work piles up.', undefined, async (p) => { const have = p.locator('[data-action="boards.view-tabs.open-name"]').filter({ hasText: /Kanban|Board/ }); if (await have.count()) await have.first().click(); else { await at(p, 'boards.view-tabs.add-view').click(); await p.getByRole('button', { name: /^Kanban/ }).click() } await p.waitForTimeout(900) }],
])
use('request-intake', { group: 'Delivering', title: 'Collect requests with a form', who: 'any team that gets requests', needs: 'work', result: 'Requests arrive complete, land on one board, and nobody has to retype an email.', minutes: 5 }, [
  ['Make a board for the requests. Support tickets is a good start.', '/boards', async (p) => { await newBoard(p, /Support tickets/, 'Client requests') }, 'boards.new-board.create-board'],
  ['Add a form view. Each question fills a column.', undefined, async (p) => { await createBoard(p); const have = p.locator('[data-action="boards.view-tabs.open-name"]').filter({ hasText: /Form/ }); if (await have.count()) await have.first().click(); else { await at(p, 'boards.view-tabs.add-view').click(); await p.getByRole('button', { name: /^Form/ }).click() } await p.waitForTimeout(900); if (await at(p, 'boards.form-view.create-form').count()) { await at(p, 'boards.form-view.create-form').click(); await p.waitForTimeout(900) } await at(p, 'boards.form-view.copy-link').or(at(p, 'boards.form-view.add-question')).first().waitFor() }],
  ['Share the link or put the form on your website. Answers become items, and an automation can assign them in turn.', undefined, async (p) => { await at(p, 'boards.form-view.copy-link').waitFor() }, 'boards.form-view.copy-link'],
])
use('retainer', { group: 'Delivering', title: 'Run a monthly retainer', who: 'account managers', needs: 'finance', result: 'Hours used, left and carried over are always clear, and the invoice drafts itself.', minutes: 3 }, [
  ['Retainers lists each agreement with what is used this period.', '/retainers', async (p) => { await go(p, '/retainers'); await see(p, 'Fennel care plan') }],
  ['Open one for its periods and terms: fee, hours, what carries over and the rate for extra hours.', undefined, async (p) => { await p.getByText('Fennel care plan').first().click(); await see(p, 'Hours left') }],
])

// ── Money ──
use('bill-work', { group: 'Money', title: 'Invoice the work you tracked', who: 'project managers and finance', needs: 'finance', result: 'No hour or expense is forgotten or billed twice.', minutes: 3 }, [
  ['Choose “Invoice from work” and pick the project and dates. You see what is still unbilled.', '/invoices', async (p) => { await go(p, '/invoices'); await at(p, 'finance.invoices-page.invoice-from-work').click(); await pick(p, label(p, /^Project/), 'Harbour website') }, 'finance.from-work.create-draft-invoice'],
  ['Check the draft. The hours in it are reserved, so nobody else can bill them.', undefined, async (p) => { await at(p, 'finance.from-work.create-draft-invoice').click(); await p.waitForURL(/documents\/[0-9a-f-]{36}/); await at(p, 'finance.document-page.more-actions').waitFor(); await p.waitForTimeout(600) }],
])
use('get-paid', { group: 'Money', title: 'Keep track of who still owes you', who: 'owners and finance', needs: 'finance', result: 'Late invoices are chased, and part payments are booked properly.', minutes: 3 }, [
  ['Invoices shows what is open, late and paid. Filter to see only what needs you.', '/invoices', async (p) => { await go(p, '/invoices'); await see(p, 'Harbour Coffee') }, 'finance.document-table.status'],
  ['Open an invoice to see payments and what is left. Record a payment, or send a reminder.', undefined, async (p) => { await go(p, `/documents/${ids.invoice}`); await p.locator('[data-action="finance.document-page.run"]').first().waitFor(); await p.waitForTimeout(500) }, 'finance.document-page.run'],
  ['The overdue report shows who to call, and can arrive by email every Monday.', '/reports', async (p) => { await go(p, '/reports'); await p.getByText('Overdue invoices').first().click(); await at(p, 'reports.builder.save-report').or(at(p, 'reports.builder.more')).first().waitFor(); await p.waitForTimeout(600) }],
])
use('expense-approval', { group: 'Money', title: 'Claim an expense and get it approved', who: 'everyone', needs: 'finance', result: 'Receipts are attached, managers decide once, and billable costs reach the client’s invoice.', minutes: 2 }, [
  ['Add the expense with its receipt, and the project if the client pays for it.', '/expenses', async (p) => { await go(p, '/expenses'); await p.getByRole('button', { name: 'New expense' }).click(); await label(p, /^(Name|What)/).fill('Train to Hamburg') }],
  ['Managers see what waits for them on Home and under Expenses. Approved costs marked billable are offered on the next invoice.', '/expenses', async (p) => { await p.keyboard.press('Escape'); await go(p, '/expenses'); await see(p, 'Stock photos') }],
])
use('supplier-costs', { group: 'Money', title: 'Order from suppliers and keep the margin right', who: 'project managers and finance', needs: 'finance', result: 'Outside costs count against the project from the day you order.', minutes: 3 }, [
  ['Under Purchasing, make a purchase order for the supplier and link it to the project.', '/purchasing', async (p) => { await go(p, '/purchasing'); await p.getByRole('button', { name: 'New purchase order' }).first().click(); await label(p, /^Supplier/).waitFor(); await pick(p, label(p, /^Supplier/), 'Print Works'); await label(p, 'Title').fill('Menu cards') }, 'finance.new-document.create'],
  ['Add the lines and send it. When the bill arrives, turn the order into a bill; both stay linked.', undefined, async (p) => { await at(p, 'finance.new-document.create').click(); await p.waitForURL(/documents\/[0-9a-f-]{36}/); await at(p, 'finance.line-grid.add-line').waitFor() }, 'finance.line-grid.add-line'],
])

// ── Knowing how it goes ──
use('management-overview', { group: 'Knowing how it goes', title: 'Build the page you look at every Monday', who: 'owners and managers', needs: 'work', result: 'Sales, delivery and money on one page, always up to date.', minutes: 4 }, [
  ['Start a dashboard. The delivery, sales and finance ones come with their charts.', '/dashboards', async (p) => { await go(p, '/dashboards'); await at(p, 'dashboards.list.new-dashboard').click(); await dialog(p).getByRole('radio', { name: /^Finance/ }).click(); await label(p, 'Name').fill('Monday overview') }, 'dashboards.list.create-dashboard'],
  ['Arrange it by dragging. Click any figure to see the records behind it.', undefined, async (p) => { await at(p, 'dashboards.list.create-dashboard').click(); await p.waitForURL(/dashboards\/[0-9a-f-]{36}/); await at(p, 'dashboards.dashboard-page.add-widget').or(at(p, 'dashboards.add-widget')).first().waitFor(); await p.waitForTimeout(1500) }],
  ['Ready-made reports answer the usual questions. Open one, change it if you like, and add it to the dashboard or have it emailed.', '/reports', async (p) => { await go(p, '/reports'); await see(p, 'Pipeline by stage') }, 'reports.reports-page.find-a-report'],
])
use('goals', { group: 'Knowing how it goes', title: 'Set goals that measure themselves', who: 'owners and teams', needs: 'work', result: 'Progress comes from your real figures, so a check-in takes a minute.', minutes: 4 }, [
  ['Add a goal with an owner and an end date.', '/goals', async (p) => { await go(p, '/goals'); await see(p, 'Grow recurring income') }, 'goals.new-goal'],
  ['Open it and add key results. Each can be updated by hand or follow a metric, such as invoiced income or finished items.', undefined, async (p) => { await p.getByText('Grow recurring income').first().click(); await see(p, 'Care plans sold') }],
])
use('knowledge-base', { group: 'Knowing how it goes', title: 'Write down how you work', who: 'everyone', needs: 'work', result: 'Answers are in one place, next to the work they are about.', minutes: 3 }, [
  ['Docs is a tree of pages. Start one, or put a page inside another.', '/docs', async (p) => { await go(p, '/docs'); await see(p, 'How we work') }, 'docs.start.new-page'],
  ['Write. Type / for headings, tables, files and videos, @ for people. Several people can comment, and older versions are kept.', undefined, async (p) => { await p.getByText('How we work').last().click(); await p.waitForURL(/docs\/[0-9a-f-]{36}/); await see(p, 'Every project') }],
])

// ── Making it yours ──
use('bring-data', { group: 'Making it yours', title: 'Move in from a spreadsheet or another tool', who: 'admins', needs: 'work', result: 'Your data is here with the right types, and one click takes it back if it isn’t.', minutes: 10 }, [
  ['Choose where the data comes from, or drop a file.', '/import', async (p) => { await go(p, '/import'); await at(p, 'import.source.choose-a-file').waitFor(); await at(p, 'import.source.find-the-tool-you-are-coming').fill('excel') }, 'import.source.choose-a-file'],
  ['Say what the rows are, and check what each column becomes. Nothing is saved yet.', undefined, async (p) => { await p.locator('input[type=file]').first().setInputFiles({ name: 'clients.csv', mimeType: 'text/csv', buffer: Buffer.from('Client,Website,Phone,Owner,City\nLarkspur Dental,https://larkspur.example.com,+49 30 5550101,Ada Moreno,Berlin\nOak Street Books,https://oakstreet.example.com,+49 30 5550102,Kai Lindqvist,Hamburg\nMeadow Yoga,https://meadow.example.com,+49 30 5550103,Ada Moreno,Berlin\n') }); const look = at(p, 'import.source.look-at-my-data'); await look.or(at(p, 'import.mapping.goes-to')).first().waitFor(); if (await look.count()) await look.click(); await at(p, 'import.mapping.goes-to').waitFor(); await pick(p, at(p, 'import.mapping.import-as'), 'Companies') }, 'import.mapping.import-as'],
  ['Check before importing. You see how many rows are new, how many you already have, and which ones need your decision.', undefined, async (p) => { await p.getByRole('button', { name: 'Check before importing' }).click(); await see(p, 'Nothing is written yet') }],
  ['Import. You see what was created, and anything that needs a look. If it isn’t right, undo the whole import and try again.', undefined, async (p) => { await at(p, 'import.mapping.import').or(p.getByRole('button', { name: /^Import/ })).last().click(); await at(p, 'import.progress.undo-this-import').waitFor({ timeout: 20000 }) }, 'import.progress.undo-this-import'],
])
const twice = 'Name,Website,Phone\nBirch Coffee,https://birch.example.com,+49 30 5550201\nPine Studio,https://pine.example.com,+49 30 5550202\nBirch Coffee GmbH,www.birch.example.com,\n'
const file = async (p) => { await go(p, '/import'); await p.locator('input[type=file]').first().setInputFiles({ name: 'clients.csv', mimeType: 'text/csv', buffer: Buffer.from(twice) }); await p.getByLabel('When a record already exists').waitFor() }
use('import-again', { group: 'Making it yours', title: 'Import the same list again without doubles', who: 'admins', needs: 'work', result: 'New rows come in, known ones are brought up to date, and nothing is there twice.', minutes: 5 }, [
  ['Load the file as usual, and choose what happens to rows you already have: update them, skip them, or decide one by one.', '/import', async (p) => { await file(p); await p.getByLabel('When a record already exists').scrollIntoViewIfNeeded() }],
  ['Check it. The file has one company twice, and the check says so before anything is written.', undefined, async (p) => { await p.getByRole('button', { name: 'Check before importing' }).click(); await see(p, 'Twice in the file') }],
  ['Import, then load the same file again later: every row is recognised, and none is new.', undefined, async (p) => { await p.getByRole('button', { name: 'Import', exact: true }).click(); await at(p, 'import.progress.undo-this-import').waitFor({ timeout: 20000 }); await file(p); await p.getByRole('button', { name: 'Check before importing' }).click(); await see(p, 'Nothing is written yet'); const n = await p.locator('dl > div').filter({ has: p.locator('dt', { hasText: /^New$/ }) }).locator('dd').first().innerText(); if (n !== '0') throw new Error(`${n} rows would be added again`) }],
])
use('duplicates', { group: 'Making it yours', title: 'Clean up records that are there twice', who: 'anyone who looks after clients', needs: 'crm', result: 'One record with everything from both. Old links still work, and you can take it back for 30 days.', minutes: 4 }, [
  ['When you add a client that exists, you are told before you save.', '/companies', async (p) => { for (const c of [{ name: 'Willow Hotel', website: 'willow.example.com', phone: '+49 30 5550301' }, { name: 'Willow Hotel Berlin', website: 'https://www.willow.example.com', notes: 'Prefers to be called in the morning' }]) await api(p, 'POST', '/r/companies', c); await go(p, '/companies'); await p.getByRole('button', { name: 'New company' }).first().click(); const f = p.getByRole('dialog'); await f.getByLabel(/^Name/).first().fill('Willow Hotels'); await f.getByLabel('Website').fill('willow.example.com'); await f.getByRole('status').getByRole('link').first().waitFor() }],
  ['Open Duplicates to see all pairs, with the reasons. Records are compared every day, or when you press Check now.', '/duplicates', async (p) => { await go(p, '/duplicates'); await at(p, 'duplicates.scan').click(); await see(p, 'Everything has been compared'); await p.getByRole('link', { name: 'Willow Hotel Berlin' }).first().waitFor() }, 'duplicates.scan'],
  ['Compare the two side by side. Choose which one stays and which value is right, and see what moves along.', undefined, async (p) => { await p.locator('main li').filter({ hasText: 'Willow Hotel Berlin' }).getByRole('button', { name: 'Compare and merge' }).first().click(); await p.getByRole('dialog').getByRole('group', { name: 'Name' }).waitFor() }, 'duplicates.merge.confirm'],
  ['Merge. If it was a mistake, undo it under Merged.', undefined, async (p) => { await at(p, 'duplicates.merge.confirm').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' }); await go(p, '/duplicates?tab=merges'); await at(p, 'duplicates.undo').first().waitFor() }, 'duplicates.undo'],
])
use('automate', { group: 'Making it yours', title: 'Let routine steps happen by themselves', who: 'anyone who runs a board', needs: 'work', result: 'Reminders and hand-overs happen on time without anybody thinking of them.', minutes: 4 }, [
  ['Browse the templates. The short recipes cover status changes, dates, forms and money.', '/automations?tab=templates', async (p) => { await go(p, '/automations?tab=templates'); await see(p, 'Notify on status change') }, 'automations.tabs.templates'],
  ['What you switched on is listed under Workflows. Pause one with its switch, or try it on an item first.', '/automations', async (p) => { await go(p, '/automations'); await see(p, 'Tell Ada when work is done') }, 'automations.panel.new-automation'],
])
const addStep = async (p, slot, type) => { await p.locator(`[data-item="${slot}"]`).first().click(); await p.getByRole('dialog').last().locator(`[data-item="${type}"]`).first().click() }
use('approval-workflow', { group: 'Making it yours', title: 'Build a process with an approval and two outcomes', who: 'managers', needs: 'work', result: 'The right person is asked, and the work goes on by itself either way.', minutes: 8 }, [
  ['Choose New and then Workflow. Give it a name and the board it belongs to.', '/automations', async (p) => { await go(p, '/automations'); await at(p, 'automations.panel.new-automation').click(); await p.getByRole('menuitem', { name: /^Workflow/ }).click(); const f = p.getByRole('dialog', { name: 'New workflow' }); await f.getByLabel('Name').fill('Check before launch'); await pick(p, f.getByLabel('Board').first(), /Studio tasks/) }, 'automations.new-workflow.open-the-builder'],
  ['Say what starts it, then add “Ask for approval” and choose who decides. Everything is a draft until you publish.', undefined, async (p) => { await at(p, 'automations.new-workflow.open-the-builder').click(); await p.waitForURL(/automations\/[0-9a-f-]{36}/); await p.locator('[data-node][data-item="trigger-0"]').click(); await p.getByRole('dialog').locator('[data-item="item_created"]').click(); await addStep(p, 'top-flow-0', 'approval'); const side = p.getByRole('complementary', { name: 'Ask for approval' }); await side.getByLabel(/^Question/).fill('May “{item.name}” go live?'); await side.locator('[data-action="automations.step-field.choose-people"]').first().click(); await p.getByRole('option', { name: 'Ada Moreno' }).click(); await p.keyboard.press('Escape') }],
  ['Fill in what happens when they approve, and when they decline.', undefined, async (p) => { await addStep(p, 'approval-approved-0', 'post_update'); await p.getByRole('complementary', { name: 'Post a comment' }).getByRole('textbox').first().fill('Approved by {approval.by}.'); await addStep(p, 'approval-declined-0', 'post_update'); await p.getByRole('complementary', { name: 'Post a comment' }).getByRole('textbox').first().fill('Not yet: {approval.note}'); await p.waitForTimeout(900) }],
  ['Test it on a real item. The test shows the way it would take, and changes nothing.', undefined, async (p) => { await p.getByText(/^(Draft saved|Unpublished changes saved)$/).waitFor(); await p.getByRole('button', { name: 'Test' }).click(); const f = p.getByRole('dialog'); await f.getByLabel('Item', { exact: true }).click(); await p.getByRole('option').first().click(); await f.getByRole('button', { name: 'Test' }).click(); await f.getByText('It gets to the end.').waitFor() }],
  ['Publish it. Runs that have started keep the version they began with, and older versions can be brought back.', undefined, async (p) => { await p.keyboard.press('Escape'); await p.getByRole('button', { name: 'Publish' }).click(); await p.getByRole('dialog').getByRole('button', { name: 'Publish' }).click(); await see(p, 'Live, version 1') }],
])
use('alerts', { group: 'Making it yours', title: 'Get told when something needs you', who: 'everyone', needs: 'work', result: 'One message when a budget, a date or a record needs attention, and silence when nothing does.', minutes: 3 }, [
  ['Open Alerts. Start from a suggestion, such as a project that nears its budget.', '/automations?tab=alerts', async (p) => { await go(p, '/automations?tab=alerts'); await see(p, 'A project nears its budget') }, 'automations.alerts.new-alert'],
  ['Set the limit and where the news goes. “What would it say now?” tries it on your data before you save.', undefined, async (p) => { await p.locator('button[data-item="A project nears its budget"]').click(); const f = p.getByRole('dialog', { name: 'New alert' }); await f.getByLabel('Limit').fill('20'); await f.getByLabel(/Quiet until/).fill(''); await f.getByRole('button', { name: 'What would it say now?' }).click(); await f.getByText(/of \d+ would be reported now/).waitFor() }, 'automations.alerts.what-would-it-say-now'],
  ['Save it. It tells each reader only about records they may open, and stays quiet until the figure has recovered.', undefined, async (p) => { const f = p.getByRole('dialog', { name: 'New alert' }); await f.getByRole('button', { name: 'Create alert' }).click(); await f.waitFor({ state: 'hidden' }); await see(p, /Budget used is above 20%/) }],
])
use('quiet', { group: 'Getting started', title: 'Choose what reaches you, and when', who: 'everyone', result: 'What matters comes at once, the rest comes as one summary, and evenings stay quiet.', minutes: 2, as: 'member' }, [
  ['For each kind of news choose the inbox, email at once, the summary, or nothing.', '/settings/notifications', async (p) => { await go(p, '/settings/notifications'); await p.getByLabel('Comments by email', { exact: true }).click(); await p.getByRole('option', { name: 'In the digest' }).click(); await p.waitForTimeout(500) }],
  ['Switch on quiet hours, or pause all email while you are away. Sign-in and signing mail always comes through.', undefined, async (p) => { await p.getByRole('switch', { name: 'Keep quiet outside working hours' }).click(); await p.getByLabel('Quiet from').waitFor(); await p.getByLabel('Quiet from').scrollIntoViewIfNeeded(); await p.waitForTimeout(500) }],
])

use('own-fields', { group: 'Making it yours', title: 'Add your own fields to companies, deals or projects', who: 'admins', result: 'The records hold what your business needs, in forms, lists, reports and the API at once.', minutes: 2 }, [
  ['Choose the record type and add a field.', '/settings/fields', async (p) => { await go(p, '/settings/fields'); await at(p, 'settings.custom-fields.new-field').click(); await label(p, 'Name').fill('Industry code') }, 'settings.custom-fields.type'],
  ['It is there straight away for everyone who may see the record.', undefined, async (p) => { await at(p, 'settings.custom-fields.save-changes').click(); await see(p, 'Industry code') }],
])
use('own-record-types', { group: 'Making it yours', title: 'Add a record type of your own', who: 'admins', needs: 'ontology', result: 'Vehicles, venues, policies: your things get their own lists, links and reports.', minutes: 6 }, [
  ['The ontology shows every record type and how they connect.', '/ontology', async (p) => { await go(p, '/ontology'); await at(p, 'ontology.new-object-type').waitFor(); await p.waitForTimeout(800) }, 'ontology.new-object-type'],
  ['Name the new type and give it properties. Boards can hold it, and links connect it to companies, projects or items.', undefined, async (p) => { await at(p, 'ontology.new-object-type').click(); await label(p, 'Name').fill('Venue'); await label(p, 'Plural').fill('Venues'); await at(p, 'ontology.type-dialog.add-property').click(); await dialog(p).getByLabel(/property name/i).first().fill('Seats') }, 'ontology.type-dialog.save-changes'],
])

// ── Other teams: each starts from a board template and shows the view that team lives in ──
for (const [id, title, who, result, template, board, item, what] of [
  ['recruiting', 'Hire someone', 'hiring managers and HR', 'Every candidate has a stage, an owner and a next step.', /Recruiting/, 'Hiring: designer', 'Leila Haddad', 'Add candidates by hand or through an application form. Attach the CV and keep the interview notes on the item.'],
  ['employee-onboarding', 'Welcome a new colleague', 'managers and HR', 'Accounts, equipment and introductions are ready on day one.', /Employee onboarding/, 'Welcome, Noor', 'Order a laptop', 'Go through the list, give each step an owner, and copy the board for the next person.'],
  ['content-calendar', 'Plan content', 'marketing teams', 'Ideas, drafts and publishing dates in one calendar.', /Content calendar/, 'Blog and newsletter', 'Behind the scenes: roasting', 'Add ideas as they come. Status shows who writes and who approves; the calendar view shows what goes out when.'],
  ['campaign', 'Run a marketing campaign', 'marketing teams', 'Channels, budget and tasks in one view.', /Marketing campaign/, 'Spring launch', 'Shop window poster', 'Add the pieces of the campaign with their channel, budget and date.'],
  ['event', 'Organise an event', 'event teams', 'Venue, suppliers and guests are on time and within budget.', /Event plan/, 'Client evening', 'Book the string trio', 'Add tasks and suppliers. Dates can depend on each other, so a late venue moves what follows.'],
  ['bug-tracker', 'Track bugs', 'software teams', 'Reports are sorted by how much they hurt, and nobody loses one.', /Bug tracker/, 'App bugs', 'Menu closes on scroll', 'Add reports or collect them with a form. Sort by severity, assign, and link the fix.'],
  ['inventory', 'Keep stock', 'studios, shops and workshops', 'You reorder before something runs out.', /Inventory/, 'Studio stock', 'Tripod plates', 'Keep amounts and reorder levels up to date. An automation can warn someone when a number drops too low.'],
  ['roadmap', 'Decide what to build next', 'product teams', 'Ideas are scored the same way, so the discussion is about the work.', /Product roadmap/, 'Roadmap', 'Gift cards', 'Collect ideas and score them. Sort by score to see what is worth doing first.'],
  ['meetings', 'Make meetings count', 'everyone', 'Agendas are known before, and actions have an owner after.', /Meetings & actions/, 'Team meetings', 'Agree the holiday cover', 'Write actions as items while you talk. They show up in each person’s My work.'],
]) use(id, { group: 'For other teams', title, who, needs: 'work', result, minutes: 4 }, [
  [`Create a board and choose the ${String(template).slice(1, -1)} template. Columns, statuses and views are ready.`, '/boards', (p) => newBoard(p, template, board), 'boards.new-board.create-board'],
  [what, undefined, async (p) => { await createBoard(p); await newItem(p, item) }],
])

const text = () => cases.map(({ as: _, steps, ...c }) => ({ ...c, steps: steps.map(([text, href], i) => ({ text, ...(href && { href }), shot: `${c.id}-${i + 1}.webp` })) }))
const json = () => JSON.stringify(text(), null, 1) + '\n'
const page = (c) => `# ${c.title}\n\n${c.result}\n\nFor ${c.who}. About ${c.minutes} minutes.\n\n${c.steps.map((s, i) => `## ${i + 1}. ${s.text}\n\n![Step ${i + 1}](../../apps/web/public/help/${s.shot})\n`).join('\n')}`
const index = () => { const all = text(), groups = [...new Set(all.map((c) => c.group))]; return `# Use cases\n\nWhole jobs, step by step. Every picture is taken by \`apps/web/e2e/use-cases.cjs\` while it does the steps in a real browser, so what you see here works. The same guides are in the app under Help.\n\n${groups.map((g) => `## ${g}\n\n${all.filter((c) => c.group === g).map((c) => `- [${c.title}](${c.id}.md): ${c.result}`).join('\n')}\n`).join('\n')}` }
const files = () => ({ [out]: json(), [join(docs, 'README.md')]: index(), ...Object.fromEntries(text().map((c) => [join(docs, `${c.id}.md`), page(c)])) })
if (arg === 'check') {
  const bad = [...Object.entries(files()).filter(([f, t]) => !existsSync(f) || readFileSync(f, 'utf8') !== t).map(([f]) => `out of date: ${f}`), ...text().flatMap((c) => c.steps).filter((s) => !existsSync(join(pics, s.shot))).map((s) => `no picture: ${s.shot}`)]
  console.log(bad.length ? bad.join('\n') : `${cases.length} use cases, texts and pictures are up to date`); process.exit(bad.length ? 1 : 0)
}
(async () => {
  const { chromium } = require('playwright'), sharp = mode === 'pictures' && require(require.resolve('sharp', { paths: [web] })), only = process.env.ONLY?.split(','), todo = cases.filter((c) => !only || only.includes(c.id)), b = await chromium.launch(); let failed = 0; const states = {}, t0 = Date.now()
  if (mode === 'pictures') { mkdirSync(pics, { recursive: true }); mkdirSync(docs, { recursive: true }) }
  const opts = { viewport: { width: 1280, height: 800 }, deviceScaleFactor: mode === 'pictures' ? 2 : 1, reducedMotion: 'reduce', colorScheme: 'light' }
  for (const who of ['owner', 'client', 'member']) { const c = await b.newContext(opts), p = await c.newPage(); await p.goto(`${d.url}/login`); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/)
    // The pictures show the pages, not the first-visit hints on top of them.
    await p.evaluate(async () => { const h = { 'x-keystead': '1', 'content-type': 'application/json' }, me = await (await fetch('/api/v1/auth/me')).json(); await fetch('/api/v1/auth/me', { method: 'PATCH', headers: h, body: JSON.stringify({ settings: { ...me.user.settings, tips: { off: true } } }) }) }); states[who] = await c.storageState(); await c.close() }
  const run = async (c) => {
    const x = await b.newContext({ ...opts, storageState: states[c.as ?? 'owner'] }); x.setDefaultTimeout(9000); let p = await x.newPage(); const bad = []; x.on('page', (n) => { p = n }); p.on('pageerror', (e) => bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && bad.push(`${r.status()} ${r.url()}`))
    for (const [i, [what, , fn, point]] of c.steps.entries()) {
      try {
        await fn(p); if (point) await at(p, point).waitFor(); await p.waitForLoadState('networkidle', { timeout: 2500 }).catch(() => {}); is(!bad.length, bad.join(' | '))
        if (mode === 'pictures') {
          if (point) await at(p, point).evaluate((e) => { e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(), m = document.createElement('div'); m.id = 'ks-mark'; m.style.cssText = `position:fixed;z-index:9999;pointer-events:none;border:3px solid #0f7b6c;border-radius:10px;left:${r.left - 5}px;top:${r.top - 5}px;width:${r.width + 10}px;height:${r.height + 10}px`; (e.closest('[role=dialog]')?.parentElement ?? document.body).append(m) })
          writeFileSync(join(pics, `${c.id}-${i + 1}.webp`), await sharp(await p.screenshot()).webp({ quality: 78 }).toBuffer()); await p.evaluate(() => document.getElementById('ks-mark')?.remove())
        }
      } catch (e) { failed++; console.log('FAIL', c.id, i + 1, what.slice(0, 60), '\n     ', e.message.split('\n').slice(0, 5).join('\n      ').slice(0, 600)); if (process.env.SHOTS) await p.screenshot({ path: `${process.env.SHOTS}/${c.id}-${i + 1}.png` }).catch(() => {}); break }
    }
    await x.close()
  }
  const queue = [...todo]; await Promise.all([0, 1, 2].map(async () => { for (let c; (c = queue.shift());) await run(c) })); await b.close()
  if (mode === 'pictures' && !failed) { for (const [f, t] of Object.entries(files())) writeFileSync(f, t); if (!only) { const keep = new Set(text().flatMap((c) => c.steps.map((s) => s.shot))); for (const f of readdirSync(pics)) if (!keep.has(f)) rmSync(join(pics, f)) } }
  console.log(`${todo.length} use cases, ${failed} failed, ${Math.round((Date.now() - t0) / 1000)} s`); process.exit(failed ? 1 : 0)
})()
