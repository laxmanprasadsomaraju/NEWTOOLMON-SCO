#!/usr/bin/env node
// Fills a new organisation with a small agency's data, through the public API only.
// Usage: node tools/demo.mjs [http://localhost:3000]   → prints the sign-in details.
const base = (process.argv[2] ?? 'http://localhost:3000').replace(/\/$/, '') + '/api/v1'
const run = Date.now().toString(36) + Math.random().toString(36).slice(2, 6), password = `demo-${run}-${Math.random().toString(36).slice(2, 10)}`
const day = (n) => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10)
/** The Monday that many weeks after this one. */
const monday = (weeks) => day(weeks * 7 - ((new Date().getUTCDay() + 6) % 7))
class Person {
  async call(method, path, body) {
    const form = body instanceof FormData
    const r = await fetch(base + path, { method, headers: { 'x-keystead': '1', ...(this.cookie && { cookie: this.cookie }), ...(!form && body !== undefined && { 'content-type': 'application/json' }) }, body: form ? body : body === undefined ? undefined : JSON.stringify(body) })
    const set = r.headers.getSetCookie().map((c) => c.split(';')[0]); if (set.length) this.cookie = set.join('; ')
    const text = await r.text(); if (!r.ok) throw new Error(`${method} ${path} → ${r.status} ${text}\n${JSON.stringify(body)?.slice(0, 400)}`)
    return text ? JSON.parse(text) : null
  }
  get(p) { return this.call('GET', p) } post(p, b = {}) { return this.call('POST', p, b) } put(p, b) { return this.call('PUT', p, b) } patch(p, b) { return this.call('PATCH', p, b) }
  add(resource, row) { return this.post(`/r/${resource}`, row) }
  async all(resource) { return (await this.get(`/r/${resource}?limit=200`)).data }
}

const owner = new Person(), email = `demo-${run}@example.com`
await owner.post('/auth/register', { name: 'Robin Hale', email, password, org_name: 'Northlight Studio', currency: 'EUR', timezone: 'Europe/Berlin' })
const me = (await owner.get('/auth/me')).user.id
const team = [{ who: owner, id: me }]
for (const [name, role, rate] of [['Ada Moreno', 'manager', 130], ['Kai Lindqvist', 'member', 110], ['Priya Nair', 'member', 120]]) {
  const mail = `${name.split(' ')[0].toLowerCase()}-${run}@example.com`
  const { url } = await owner.post('/org/invites', { email: mail, role }); const who = new Person()
  await who.post(`/auth/invite/${url.split('/').pop()}`, { name, password }); const id = (await who.get('/auth/me')).user.id
  const p = (await owner.all('people_profiles')).find((x) => x.user_id === id)
  const row = { bill_rate: rate, cost_rate: rate / 2, weekly_hours: 40 }
  await (p ? owner.patch(`/r/people_profiles/${p.id}`, row) : owner.add('people_profiles', { user_id: id, ...row })); team.push({ who, id, name, mail })
}
const [, ada, kai, priya] = team
const studio = await owner.add('teams', { name: 'Studio', color: '#5b5bd6' }); await owner.put(`/teams/${studio.id}/members`, { user_ids: [ada.id, kai.id, priya.id], lead_ids: [ada.id] })

const companies = []
for (const [name, website, kind] of [['Harbour Coffee', 'https://harbour.example.com', 'client'], ['Fennel & Rye', 'https://fennel.example.com', 'client'], ['Atlas Mobility', 'https://atlas.example.com', 'lead'], ['Print Works', 'https://print.example.com', 'supplier']]) companies.push(await owner.add('companies', { name, website, kind, payment_terms_days: 14 }))
const [harbour, fennel, atlas, print] = companies
const contacts = []
for (const [first_name, last_name, c] of [['Mina', 'Okafor', harbour], ['Jonas', 'Brandt', fennel], ['Yuki', 'Tanaka', atlas]]) contacts.push(await owner.add('contacts', { first_name, last_name, company_id: c.id, email: `${first_name.toLowerCase()}@example.com` }))

const stages = (await owner.all('deal_stages')).sort((a, b) => a.position - b.position), pipeline = (await owner.all('pipelines'))[0]
const deals = []
for (const [name, company, contact, value, stage, close] of [['Harbour website', harbour, contacts[0], 18400, 3, 5], ['Fennel brand refresh', fennel, contacts[1], 9600, 2, 20], ['Atlas app design', atlas, contacts[2], 42000, 1, 45]]) deals.push(await owner.add('deals', { name, company_id: company.id, contact_id: contact.id, value, currency: 'EUR', pipeline_id: pipeline.id, stage_id: stages[stage].id, expected_close: day(close), owner_id: ada.id }))

const work = await owner.all('work_types'), delivery = work.find((w) => w.name === 'Delivery') ?? work[0]
const quote = await owner.add('documents', { kind: 'quote', title: 'Harbour website', company_id: harbour.id, contact_id: contacts[0].id, deal_id: deals[0].id, currency: 'EUR' })
await owner.put(`/documents/${quote.id}/lines`, [
  { section: 'Design', name: 'Discovery and wireframes', quantity: 24, unit: 'h', unit_price: 120, unit_cost: 60, hours: 24 }, { section: 'Design', name: 'Visual design', quantity: 40, unit: 'h', unit_price: 120, unit_cost: 60, hours: 40 },
  { section: 'Build', name: 'Website build', quantity: 70, unit: 'h', unit_price: 130, unit_cost: 65, hours: 70 }, { section: 'Build', name: 'Launch training', quantity: 1, unit_price: 600, optional: true, selected: true }])
await owner.post(`/documents/${quote.id}/send`, { silent: true }); await owner.post(`/documents/${quote.id}/accept`, { name: 'Mina Okafor' })
const project = await owner.post(`/documents/${quote.id}/create-project`, { with_tasks: true })
const draft = await owner.add('documents', { kind: 'quote', title: 'Brand refresh', company_id: fennel.id, contact_id: contacts[1].id, deal_id: deals[1].id, currency: 'EUR' })
await owner.put(`/documents/${draft.id}/lines`, [{ name: 'Brand workshop', quantity: 1, unit_price: 2400 }, { name: 'Identity design', quantity: 60, unit: 'h', unit_price: 120, hours: 60 }])

// The order the client sent for it: invoices draw from it, and it ends soon.
const order = await owner.add('client_orders', { company_id: harbour.id, number: 'PO-4711', title: 'Website and support 2026', amount: 20000, currency: 'EUR', start_date: day(-40), end_date: day(21), project_ids: [], owner_id: ada.id })
// What people cost and are sold for by role, and a quote worked out in hours.
const roles = {}; for (const [name, bill_rate, cost_rate] of [['Project lead', 140, 70], ['Designer', 120, 58], ['Developer', 130, 64]]) roles[name] = await owner.add('job_roles', { name, bill_rate, cost_rate })
// Levels, a price that is set for later, one agreed for a project and a type of work that costs more.
const levels = {}; for (const [i, [name, bill_rate, cost_rate, color]] of [['Junior', 85, 42, '#5a8f1f'], ['Consultant', 110, 55, '#2f7de1'], ['Senior', 140, 68, '#8a4fd0'], ['Partner', 190, 95, '#c2571a']].entries()) levels[name] = await owner.add('job_levels', { name, bill_rate, cost_rate, color, position: i + 1 })
for (const [who, level, role] of [[ada, 'Partner', 'Project lead'], [kai, 'Consultant', 'Developer'], [priya, 'Senior', 'Designer']]) { await owner.put(`/rates/people/${who.id}`, { job_level_id: levels[level].id }); const p = (await owner.all('people_profiles')).find((x) => x.user_id === who.id); await owner.patch(`/r/people_profiles/${p.id}`, { job_role_id: roles[role].id }) }
await owner.put(`/rates/people/${kai.id}`, { starts_on: day(45), bill_rate: 125, cost_rate: 62, job_level_id: levels.Senior.id, note: 'Promotion' })
for (const m of [{ user_id: kai.id, job_level_id: levels.Senior.id, bill_rate: 1000, bill_per: 'day', note: 'Agreed with Mina' }, { user_id: priya.id, discount_pct: 10 }]) { const at = (await owner.all('project_members')).find((x) => x.project_id === project.id && x.user_id === m.user_id); await (at ? owner.patch(`/r/project_members/${at.id}`, m) : owner.add('project_members', { project_id: project.id, ...m })) }
await owner.add('work_types', { name: 'Weekend work', billable: true, surcharge_pct: 50 })
const shop = await owner.add('documents', { kind: 'quote', title: 'Online shop', company_id: fennel.id, contact_id: contacts[1].id, currency: 'EUR' })
await owner.put(`/documents/${shop.id}/grid`, { unit: 'week', start_date: monday(3), weeks: 6, rows: [['Project lead', [8, 4, 4, 4, 4, 8]], ['Designer', [24, 32, 16, 8, 0, 0]], ['Developer', [0, 8, 32, 40, 40, 24]]].map(([name, h]) => ({ job_role_id: roles[name].id, hours: Object.fromEntries(h.map((x, i) => [i + 1, x]).filter((x) => x[1])) })) })
for (const { who, id } of [kai, priya]) for (const n of [-9, -8, -7, -2, -1]) await who.add('time_entries', { user_id: id, project_id: project.id, date: day(n), minutes: 240 + (n % 3) * 30, note: 'Harbour website', work_type_id: delivery.id })
await owner.add('expenses', { name: 'Stock photos', project_id: project.id, amount: 180, currency: 'EUR', date: day(-5), billable: true })
const invoice = await owner.post('/invoices/from-work', { project_id: project.id, from: day(-30), to: day(-3), group_by: 'person', include_expenses: true })
await owner.post(`/documents/${invoice.id}/send`, { silent: true }); await owner.post(`/documents/${invoice.id}/payments`, { amount: 1000, date: day(-1), method: 'bank', reference: 'Part payment' })
const late = await owner.add('documents', { kind: 'invoice', title: 'Workshop photography', company_id: fennel.id, contact_id: contacts[1].id, currency: 'EUR', issue_date: day(-44), due_date: day(-14) })
await owner.put(`/documents/${late.id}/lines`, [{ name: 'Photography, two days', quantity: 2, unit: 'day', unit_price: 640 }]); await owner.post(`/documents/${late.id}/send`, { silent: true })
await owner.add('bookings', { user_id: kai.id, project_id: project.id, start_date: day(0), end_date: day(11), hours_per_day: 5 }); await owner.add('bookings', { user_id: priya.id, project_id: project.id, start_date: day(0), end_date: day(6), hours_per_day: 6 })
await kai.who.add('activities', { kind: 'meeting', subject: 'Harbour website weekly', starts_at: `${day(-1)}T09:00:00Z`, ends_at: `${day(-1)}T10:00:00Z` })
// A fixed price: one phase is finished and can go on an invoice, the other can't yet.
const menu = await owner.add('projects', { name: 'Menu redesign', company_id: fennel.id, billing: 'fixed', budget_amount: 7200, currency: 'EUR', manager_id: ada.id })
for (const [name, budget_amount, status] of [['Concept', 2700, 'completed'], ['Production', 4500, 'planned']]) await owner.add('project_phases', { project_id: menu.id, name, budget_amount, status })
// Billed by time up to a maximum, and a fixed price paid in three parts.
const support = await owner.add('projects', { name: 'Shop support', company_id: harbour.id, billing: 'time_materials', currency: 'EUR', manager_id: ada.id }); await owner.put(`/projects/${support.id}/cap`, { amount: 4800, then: 'approval', levels: [75, 90] })
await owner.add('bookings', { user_id: priya.id, project_id: support.id, start_date: day(35), end_date: day(48), hours_per_day: 4 })
for (const n of [-26, -25, -20, -19, -15, -14, -13]) await kai.who.add('time_entries', { user_id: kai.id, project_id: support.id, date: day(n), minutes: 300, note: 'Support', work_type_id: delivery.id })
const loyalty = await owner.add('projects', { name: 'Loyalty app', company_id: harbour.id, billing: 'fixed', budget_amount: 24000, currency: 'EUR', manager_id: ada.id }), phases = []
for (const [name, status] of [['Design', 'completed'], ['Build', 'planned']]) phases.push(await owner.add('project_phases', { project_id: loyalty.id, name, status }))
await owner.put(`/projects/${loyalty.id}/billing-plan`, { parts: [{ name: 'Deposit', percent: 30, due_on: day(-12) }, { name: 'Design approved', percent: 30, phase_id: phases[0].id }, { name: 'Launch', percent: 40, phase_id: phases[1].id }] })
await owner.add('approval_rules', { name: 'Big discounts', kinds: ['quote'], discount_over: 10, steps: [{ approver_ids: [ada.id], need: 'any' }], remind_days: 2 })
await owner.patch(`/r/documents/${late.id}`, { promised_on: day(-2) }); await owner.post('/updates', { object_type: 'document', object_id: late.id, body_text: 'Jonas said it would be paid this week.' })
const year = new Date().getFullYear(); await owner.add('leave_policies', { kind: 'vacation', from_year: year, days: 28, carry_max: 5, carry_until: '03-31' })
await owner.add('time_off', { user_id: kai.id, kind: 'vacation', start_date: day(20), end_date: day(24), status: 'approved' })
// Kai's holiday falls into work that nobody has yet; Priya's is covered already, once the board is there.
await owner.add('bookings', { user_id: kai.id, project_id: support.id, start_date: day(16), end_date: day(29), hours_per_day: 5 }); const priyaOff = await owner.add('time_off', { user_id: priya.id, kind: 'vacation', start_date: day(33), end_date: day(37), status: 'approved' })
await owner.add('retainers', { name: 'Fennel care plan', company_id: fennel.id, amount: 1500, hours: 12, currency: 'EUR', period: 'month', start_date: day(-60) })
await owner.add('products', { name: 'Hosting', price: 49, unit: 'month' })

const ws = (await owner.all('workspaces'))[0], templates = await owner.get('/board-templates'), list = templates.data ?? templates
const tpl = list.find((t) => /task|project/i.test(t.name)) ?? list[0]
const board = await owner.post('/boards', { name: 'Studio tasks', workspace_id: ws.id, template: tpl.key ?? tpl.id }); const full = await owner.get(`/boards/${(board.board ?? board).id}`)
const col = (t) => full.columns.find((c) => c.type === t && c.scope !== 'subitem'), status = col('status'), people = col('people'), when = col('date') ?? col('timeline')
const names = ['Write launch announcement', 'Collect product photos', 'Accessibility review', 'Set up analytics opt-in', 'Draft care plan report', 'Proofread menu pages', 'Plan photo shoot', 'Migrate old blog posts']
for (const [i, name] of names.entries()) {
  const cells = {}, opts = status?.settings.options ?? []
  if (opts.length) cells[status.key] = opts[i % opts.length].id
  if (people) cells[people.key] = [{ id: team[i % 4].id, kind: 'user' }]
  if (when) cells[when.key] = when.type === 'date' ? { date: day(i * 2 - 3) } : { start: day(i * 2 - 3), end: day(i * 2) }
  const item = await owner.post(`/boards/${full.board.id}/items`, { name, group_id: full.groups[i % full.groups.length].id, cells })
  if (i < 2) for (const sub of ['First draft', 'Review']) await owner.post(`/boards/${full.board.id}/items`, { name: sub, parent_id: item.id })
  if (!i) await ada.who.post('/updates', { object_type: 'item', object_id: item.id, body_text: 'Draft is in the shared folder. Please check the tone.' })
}
if (people && when) {
  const on = (n) => ({ [when.key]: when.type === 'date' ? { date: day(n) } : { start: day(n - 1), end: day(n) } }), task = (name, who, n) => owner.post(`/boards/${full.board.id}/items`, { name, group_id: full.groups[0].id, cells: { [people.key]: [{ id: who.id, kind: 'user' }], ...on(n) } })
  await task('Update the support handbook', kai, 21); await task('Answer open support questions', kai, 23); const guide = await task('Send the style guide', priya, 35)
  await owner.post('/cover', { time_off_id: priyaOff.id, note: 'The files are in the shared folder.', pieces: [{ key: `task:${guide.id}`, choice: 'give', to: [{ user_id: ada.id }] }] })
}
if (status) await owner.post('/automations', { name: 'Tell Ada when work is done', board_id: full.board.id, trigger: { type: 'status_changed', column: status.key }, actions: [{ type: 'notify', to: [{ id: ada.id, kind: 'user' }], message: '{item.name} changed status' }] })
const goal = await owner.add('goals', { name: 'Grow recurring income', owner_id: me, start_date: day(-30), due_date: day(60) }); await owner.add('key_results', { goal_id: goal.id, name: 'Care plans sold', start_value: 0, target_value: 5, current_value: 1 })
const handbook = await owner.add('docs', { title: 'How we work', content: { type: 'doc', content: [{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Every project' }] }, { type: 'paragraph', content: [{ type: 'text', text: 'Quote first, plan second, then log time as you go.' }] }] } })
// Kai is new as a project manager: what everybody needs plus what the role needs, Priya as buddy, Ada as manager, and the first days done.
{
  const plans = []
  for (const [ready, name] of [['everybody', 'Everybody'], ['project-manager', 'Project managers']]) {
    const plan = await owner.post('/onboarding/plans', { ready, name }), { phases } = plan.draft
    if (ready === 'everybody') phases.find((p) => p.day === 0).steps.splice(1, 0, { id: crypto.randomUUID(), kind: 'read', title: 'Read how we work', text: 'Ten minutes that save you a week of asking around. Ask Priya about anything that sounds odd.', minutes: 10, required: true, who: { kind: 'newcomer' }, due: { n: 0, unit: 'workdays' }, materials: [{ id: crypto.randomUUID(), kind: 'doc', of: handbook.id, title: 'How we work' }] })
    await owner.put(`/onboarding/plans/${plan.id}/draft`, { rev: plan.rev, content: { phases } }); await owner.post(`/onboarding/plans/${plan.id}/publish`, { note: 'First version' }); plans.push(plan.id)
  }
  const way = (await owner.post('/onboarding/journeys', { people: [{ user_id: kai.id }], plan_ids: plans, start_date: day(-3), buddy_id: priya.id, manager_id: ada.id })).data[0], seat = { newcomer: kai.who, manager: ada.who, buddy: priya.who }
  for (const x of (await owner.get(`/onboarding/journeys/${way.id}`)).steps) if (!x.approver && ['read', 'do', 'watch', 'meet'].includes(x.kind) && seat[x.who] && x.phase_day <= 0) await seat[x.who].post(`/onboarding/steps/${x.id}/done`)
  const next = (await owner.get(`/onboarding/journeys/${way.id}`)).steps.find((x) => x.status === 'open' && x.who === 'newcomer' && x.phase_day > 0); await kai.who.post(`/onboarding/steps/${next.id}/ask`, { text: 'Which of our projects should I look at first?', to: priya.id })
}
// Someone at the client, with their own login, and a bundle that keeps a colleague to their own work.
await owner.patch(`/r/projects/${project.id}`, { board_id: full.board.id }); await owner.put(`/projects/${project.id}/portal`, { shares: ['tasks', 'messages', 'budget'] })
const mina = `mina-${run}@example.com`, seat = await owner.post(`/companies/${project.company_id}/portal/people`, { email: mina, finance: true, decide: true }), client = new Person()
await client.post(`/auth/invite/${seat.url.split('/').pop()}`, { name: 'Mina Okafor', password }); await client.post(`/portal/projects/${project.id}/messages`, { body: 'Could we see the new menu page this week?' })
const bundle = await owner.post('/org/bundles', { name: 'Consultant', description: 'Works on the projects they are put on, and logs time there.', reach: 'assigned', grants: ['work:write', 'time:write', 'projects:read', 'crm:read'] })
await owner.put(`/org/bundles/${bundle.id}/holders`, { user_ids: [priya.id] })
console.log(JSON.stringify({ url: base.replace('/api/v1', ''), password, owner: email, manager: ada.mail, member: kai.mail, consultant: priya.mail, client: mina, ids: { quote: quote.id, invoice: invoice.id, project: project.id, board: full.board.id, company: harbour.id, deal: deals[0].id, order: order.id, shop: shop.id, support: support.id, loyalty: loyalty.id } }, null, 1))
