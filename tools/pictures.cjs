// Pictures of the app for the README and docs/GALLERY.md, from demo data only:
//   node tools/demo.mjs http://localhost:3000 > demo.json && node tools/pictures.cjs demo.json docs/pictures
// Then 'python3 tools/pictures.py <folder> docs/pictures' makes them small. SEEDED=1 uses a company that was filled before; ONLY=home,board takes just those.
const { chromium } = require('playwright'), fs = require('node:fs')
const d = JSON.parse(fs.readFileSync(process.argv[2], 'utf8')), out = process.argv[3] ?? 'docs/pictures', only = process.env.ONLY?.split(','), { ids } = d
fs.mkdirSync(out, { recursive: true })
const get = (p, u) => p.evaluate(async (u) => (await fetch(`/api/v1${u}`)).json(), u)
const post = (p, u, b) => p.evaluate(async ([u, b]) => { const r = await fetch(`/api/v1${u}`, { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify(b) }); return r.json() }, [u, b])
const te = 'time_entries', sum = 'sum:minutes', q = (source, measure, group_by, more = {}) => ({ query: { source, measure, group_by }, ...more })
// The demo company has a few days of work; a fuller two months make the charts and calendars worth looking at.
const seed = async (p) => {
  const rows = async (r) => (await get(p, `/r/${r}?limit=100`)).data, day = (n) => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10), projects = await rows('projects'), companies = await rows('companies'), who = (await get(p, '/org/members')), people = (who.data ?? who).filter((m) => ['owner', 'admin', 'manager', 'member'].includes(m.role)), stages = (await rows('deal_stages')).sort((a, b) => a.position - b.position)
  const must = (r) => { if (r.error) throw new Error(JSON.stringify(r.error)); return r }
  const app = must(await post(p, '/r/projects', { name: 'Fleet app', company_id: companies.find((c) => c.name === 'Atlas Mobility').id, budget_amount: 42000, budget_hours: 320, currency: 'EUR' })), all = [...projects, app], entries = []
  for (let n = -56; n < 0; n++) { const w = new Date(Date.now() + n * 864e5).getUTCDay(); if (w && w < 6) people.forEach((m, i) => entries.push({ user_id: m.user_id ?? m.id, project_id: all[(i + (n % 3 ? 0 : 1)) % all.length].id, date: day(n), minutes: 180 + ((i * 7 + n * -11) % 8) * 30, note: ['Design', 'Build', 'Client review', 'Planning'][(i - n) % 4], billable: true })) }
  for (let i = 0; i < entries.length; i += 20) await Promise.all(entries.slice(i, i + 20).map(async (e) => must(await post(p, '/r/time_entries', e))))
  const monday = -((new Date().getUTCDay() + 6) % 7)
  for (const [d, h, len, subject] of [[0, 8, 1, 'Weekly planning'], [0, 13, 2, 'Fleet app: first screens'], [1, 9, 1, 'Harbour website weekly'], [1, 9, 2, 'Interview, designer'], [2, 10, 1.5, 'Menu redesign review'], [2, 13, 1, 'Call with Fennel & Rye'], [3, 8, 2, 'Workshop'], [3, 12, 1, 'Budget check'], [4, 9, 1, 'Demo for Harbour Coffee'], [4, 13, 1, 'Week in review']]) must(await post(p, '/r/activities', { kind: 'meeting', subject, starts_at: new Date(Date.parse(`${day(monday + d)}T00:00:00Z`) + h * 36e5).toISOString(), ends_at: new Date(Date.parse(`${day(monday + d)}T00:00:00Z`) + (h + len) * 36e5).toISOString() }))
  const pipeline = stages[0].pipeline_id
  for (const [name, c, value, at] of [['Seasonal campaign', 0, 7200, 0], ['Loyalty card', 0, 12500, 1], ['Packaging', 1, 15800, 2], ['Fleet dashboards', 2, 28000, 3], ['Driver onboarding', 2, 9400, 0]]) must(await post(p, '/r/deals', { name, company_id: companies.filter((x) => x.kind !== 'supplier')[c % 3].id, value, stage_id: stages[at].id, pipeline_id: pipeline, currency: 'EUR', expected_close: day(20 + at * 9) }))
  for (const [name, template] of [['Reporting helper', 'look-only'], ['Planning helper', 'look-only']]) { const r = await post(p, '/agents', { name, template }); if (r.error) console.log('note: no agent', JSON.stringify(r.error).slice(0, 200)) }
}
let made; const dashboard = async (p) => `/dashboards/${made ??= (await post(p, '/dashboards/build', { name: 'Studio overview', visibility: 'main', widgets: [
  { type: 'number', title: 'Hours this quarter', settings: q(te, sum, [], { trend: true }), w: 3, h: 2 }, { type: 'number', title: 'Pipeline', settings: q('deals', 'sum:value', []), w: 3, h: 2 }, { type: 'gauge', title: 'Pipeline against target', settings: q('deals', 'sum:value', [], { target: 100000 }), w: 3, h: 2 }, { type: 'number', title: 'Open tasks', settings: q('tasks', 'count', []), w: 3, h: 2 },
  { type: 'stacked_bar', title: 'Hours by project', settings: q(te, sum, ['date:week', 'project_id']), w: 8, h: 4 }, { type: 'donut', title: 'Tasks by status', settings: q('tasks', 'count', ['status']), w: 4, h: 4 },
  { type: 'hbar', title: 'Deals by client', settings: q('deals', 'sum:value', ['company_id']), w: 6, h: 4 }, { type: 'sankey', title: 'Who works on what', settings: q(te, sum, ['user_id', 'project_id']), w: 6, h: 4 }] })).id}`
// A statement that pays the demo invoice, with the usual rest.
const bank = async (p) => {
  const a = await post(p, '/r/bank_accounts', { name: 'Main account', iban: 'DE89370400440532013000', currency: 'EUR', is_default: true, active: true, holder: 'Northlight Studio' }), c = (await get(p, '/r/companies?limit=20')).data[0], day = (n) => new Date(Date.now() - n * 864e5).toISOString().slice(0, 10)
  const open = (await get(p, `/r/documents?limit=100`)).data.filter((x) => x.kind === 'invoice' && x.number && Number(x.balance) > 0).slice(0, 2)
  const rows = [...open.map((x, i) => [day(1 + i), Number(x.balance).toFixed(2), x._labels?.company_id ?? c.name, `${x.number}`]), [day(2), '-48.00', 'Cloudbox', 'Monthly plan'], [day(3), '-126.40', 'City Print', 'Posters'], [day(4), '-19.90', 'Railway', 'Ticket to a client']]
  const r = await post(p, `/bank/accounts/${a.id}/import`, { name: 'statement.csv', text: ['Date;Amount;Name;Text', ...rows.map((x) => x.join(';'))].join('\n') }); if (r.error) throw new Error(JSON.stringify(r.error)); return '/bank'
}
const act = (p, id, v) => p.locator(`[data-action="${id}"]${v ? `[data-value="${v}"]` : ''}:visible`).first()
const post2 = async (p, u, b) => { const r = await post(p, u, b); if (r.error) throw new Error(JSON.stringify(r.error)); return r }
let scored; const scores = async (p) => {
  if (scored) return; scored = true; const r = (x) => post2(p, '/scores/rules', { resource: 'deals', ...x })
  await r({ name: 'Worth 10,000 or more', points: 30, filter: { field: 'value', op: 'gte', value: 10000 } }); await r({ name: 'Already our client', points: 25, about: 'company', filter: { field: 'kind', op: 'eq', value: 'client' } }); await r({ name: 'In touch lately', points: 20, signal: 'any', days: 14 }); await r({ name: 'Large project', points: 15, filter: { field: 'value', op: 'gte', value: 25000 } }); await r({ name: 'Gone quiet', points: -20, signal: 'any', days: 45, absent: true })
}
// name, who, where, how the screen looks, and what to do before the picture
const LIST = [
  ['home', 'owner', '/home'], ['board', 'owner', `/boards/${ids.board}`], ['board-dark', 'owner', `/boards/${ids.board}`, { dark: true }], ['dashboard', 'owner', dashboard], ['dashboard-dark', 'owner', dashboard, { dark: true }],
  ['project', 'owner', `/projects/${ids.project}`], ['planner', 'owner', '/planner'], ['calendar', 'owner', '/calendar'], ['my-week', 'member', '/my-week'], ['time', 'member', '/time'], ['deals', 'owner', '/deals'], ['company', 'owner', `/companies/${ids.company}`],
  ['quote', 'owner', `/documents/${ids.quote}`], ['invoice', 'owner', `/documents/${ids.invoice}`], ['agreements', 'owner', '/agreements/templates'], ['reports', 'owner', '/reports'], ['graph', 'owner', '/graph'], ['ontology', 'owner', '/ontology'], ['agents', 'owner', '/settings/agents'], ['security', 'owner', '/settings/security'], ['portal', 'client', '/portal'],
  ['bank', 'owner', bank], ['context', 'owner', '/context'], ['report-builder', 'owner', '/reports/new', { then: async (p) => { await p.locator('[data-action="reports.question.table.option"][data-value=time_entries]').first().click(); await p.waitForTimeout(3000) } }], ['emergency-stop', 'owner', '/settings/emergency'],
  ['new-task', 'owner', '/home', { then: async (p) => { await act(p, 'shell.new').click(); await act(p, 'palette.search').fill('Call the printer'); await act(p, 'palette.quick-task').waitFor() } }],
  ['prices', 'owner', '/people-prices'], ['why-this-price', 'owner', `/projects/${ids.project}?tab=people`, { then: async (p) => { await act(p, 'prices.why.open').click(); await p.getByText('The first one counts').waitFor() } }],
  ['cover', 'owner', async (p) => { const n = (await get(p, '/cover/needs?days=60')).data[0]; return `/cover?user=${n.user_id}&time_off=${n.time_off_id}` }, { then: async (p) => { await act(p, 'cover.suggest').click(); await p.waitForTimeout(2500) } }],
  ['onboarding', 'member', async (p) => `/onboarding/journeys/${(await get(p, '/onboarding/mine')).journeys[0].id}`], ['onboarding-plan', 'owner', async (p) => `/onboarding/plans/${(await get(p, '/onboarding/plans')).data.find((x) => x.steps_count > 9).id}`, { then: async (p) => { await p.locator('[data-action="onboarding.plan.step-open"]').nth(3).click(); await p.waitForTimeout(1200) } }],
  ['scores', 'owner', async (p) => { await scores(p); return '/scores' }], ['score-why', 'owner', async (p) => { await scores(p); return `/deals?view=list&deal=${(await get(p, '/r/deals?sort=-score&limit=1')).data[0].id}` }, { then: async (p) => { await act(p, 'crm.scores.why').click(); await p.getByText(/^Why /).waitFor(); await p.waitForTimeout(600) } }],
  ['email-series', 'owner', async (p) => { await post2(p, '/email-series', { name: 'After a first talk', steps: [{ days: 0, subject: 'Good to meet you, {first_name}', text: 'Dear {first_name},\n\nthank you for your time today. I will send you a first idea this week.\n\n{my_name}' }, { days: 3, text: 'Did you have a chance to look at it?' }, { days: 5, subject: 'Shall we talk again?', text: 'Dear {first_name},\n\nwould a short call next week suit you?\n\n{my_name}' }] }); return '/email-series' }, { then: async (p) => { await act(p, 'mail.series.open').click(); await p.waitForTimeout(1200) } }],
  ['commission', 'owner', async (p) => { await post2(p, '/commission/rules', { name: 'Sales', rate: 7.5, who: 'invoice_owner', earned: 'invoiced', of: 'net', starts_on: '2020-01-01' }); return '/commission' }, { then: async (p) => { await act(p, 'finance.commission-page.person').click(); await p.waitForTimeout(1200) } }],
  ['recording', 'owner', async (p) => `/boards/${ids.board}?item=${(await post(p, `/boards/${ids.board}/items/query`, { limit: 5 })).data[3].id}`, { then: async (p) => { await p.getByText(/write an update/i).last().click(); await p.keyboard.type('The new layout, explained in two minutes:'); await act(p, 'recorder.voice').click(); await p.getByRole('timer').getByText('0:03').waitFor(); await act(p, 'recorder.stop').click(); const a = p.locator('.ProseMirror audio'); await a.waitFor(); await a.scrollIntoViewIfNeeded(); await p.waitForTimeout(1500) } }],
  ['company-details', 'owner', '/settings/company'],
  ['leaving', 'owner', '/settings/members', { then: async (p) => { await act(p, 'settings.members.options-for').click(); await act(p, 'settings.members.deactivate').click(); await p.getByRole('dialog').waitFor() } }],
  ['phone-home', 'owner', '/home', { phone: true }], ['phone-board', 'owner', `/boards/${ids.board}`, { phone: true }], ['phone-dashboard', 'owner', dashboard, { phone: true, dark: true }],
]
void (async () => {
  const b = await chromium.launch({ args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'] }), open = {}
  const page = async (who, o) => { const k = `${who}${o.phone ? ' phone' : ''}${o.dark ? ' dark' : ''}`; if (open[k]) return open[k]
    const c = await b.newContext({ viewport: o.phone ? { width: 390, height: 844 } : { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: o.dark ? 'dark' : 'light', reducedMotion: 'reduce' }); c.setDefaultTimeout(20000); const p = await c.newPage()
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/); return (open[k] = p) }
  let bad = 0; if (!process.env.SEEDED) await seed(await page('owner', {})); const quiet = new Set()
  for (const [name, who, at, o = {}] of LIST) { if (only && !only.includes(name)) continue
    try { const p = await page(who, o); await p.goto(d.url + (typeof at === 'string' ? at : await at(p))); await p.waitForLoadState('networkidle').catch(() => {}); await p.locator('main .animate-pulse').first().waitFor({ state: 'detached' }).catch(() => {}); await p.waitForTimeout(1200); if (!quiet.has(who)) { quiet.add(who); await p.locator('[data-action="shell.tip.no-more-tips"]').click({ timeout: 3000 }).catch(() => {}); await p.waitForTimeout(800) } await p.mouse.move(1, 1); if (o.then) { await o.then(p); await p.waitForTimeout(900) } await p.screenshot({ path: `${out}/${name}.png` }); console.log('ok  ', name) } catch (e) { bad++; console.log('FAIL', name, e.message.split('\n')[0]) } }
  await b.close(); process.exit(bad ? 1 : 0)
})()
