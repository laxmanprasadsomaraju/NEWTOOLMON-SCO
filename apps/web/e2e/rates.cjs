// People and prices, as an owner and as somebody without finance. Run it like core.cjs, with new demo data each time:
//   node apps/web/e2e/rates.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const call = (p, m, u, x) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return { status: r.status, body: await r.json().catch(() => null) } }, [m, u, x])
const api = async (p, m, u, x) => { const r = await call(p, m, u, x); if (r.status >= 400) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(r.body)}`); return r.body }
const is = (ok, why) => { if (!ok) throw new Error(why) }
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`)
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
let at = 0; const shot = async (p, name) => { if (shots) { await p.waitForTimeout(350); await p.screenshot({ path: `${shots}/${String(++at).padStart(2, '0')}-${name}.png` }) } }
const ZONE = 'Europe/Berlin', dayIn = (n = 0) => new Intl.DateTimeFormat('en-CA', { timeZone: ZONE }).format(Date.now() + n * 864e5)
const run_ = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2, timezoneId: ZONE }); c.setDefaultTimeout(12000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/)
    return (people[who] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)); if (p) await shot(p, `fail-${s.name.replace(/\W+/g, '-')}`) }
  }
  await b.close(); process.exit(failed ? 1 : 0)
}

const own = (p, id, item) => act(p, id, item).filter({ visible: true }).first(), row = (p, name) => p.locator('tr').filter({ hasText: name }).first()
const today = dayIn(), ahead = dayIn
const pick = async (p, box, text) => { await box.click(); await p.getByRole('listbox').last().getByRole('option', { name: text }).first().click() }
const kai = async (p) => (await api(p, 'GET', '/rates/people')).people.find((x) => x.name.startsWith('Kai'))

step('the overview shows level, cost, price, margin and gaps', 'owner', async (p) => { await p.goto(`${d.url}/people-prices`); await row(p, 'Kai Lindqvist').waitFor(); await row(p, 'Robin Hale').getByText('No cost, no price').waitFor(); await fits(p); await shot(p, 'overview') })
step('it sorts and filters', 'owner', async (p) => { await own(p, 'prices.page.sort', 'price').click(); await p.waitForURL(/sort=price/); await own(p, 'prices.page.sort', 'price').click(); await p.waitForURL(/sort=-price/); is((await p.locator('tbody tr').first().innerText()).includes('Ada'), 'the highest price is not first'); await pick(p, own(p, 'prices.page.missing'), 'No cost'); await p.waitForTimeout(300); is(await p.locator('tbody tr').count() === 1, 'the filter shows others too'); await p.goto(`${d.url}/people-prices`) })
step('a price changed in the table counts from today', 'owner', async (p) => { const k = await kai(p), f = own(p, 'prices.page.price', k.user_id); await f.fill('112'); const done = p.waitForResponse((r) => r.request().method() === 'PUT'); await f.press('Enter'); await done; const n = await kai(p); is(n.price === 112 && n.since === today, JSON.stringify(n)) })
step('a cost and a price come from a salary, and the salary is forgotten', 'owner', async (p) => {
  const k = await kai(p); await own(p, 'prices.page.open', k.user_id).click(); await own(p, 'prices.person.calculator').click(); await own(p, 'prices.cost.salary').fill('62000'); await p.getByText('Hours worked').waitFor(); await shot(p, 'calculator'); await own(p, 'prices.cost.more').click(); await p.locator('[data-action="prices.cost.field"][data-item="vacation_days"]').fill('30'); await p.waitForTimeout(700); await shot(p, 'calculator-details'); await own(p, 'prices.cost.use').click(); is(await own(p, 'prices.person.cost').inputValue() !== '55', 'the cost did not arrive'); is(!(await api(p, 'GET', `/rates/salaries/${k.user_id}`)).kept, 'the salary was kept') })
step('it is set from a later day, and older prices stay', 'owner', async (p) => { await own(p, 'prices.person.starts-on').fill(ahead(20)); await own(p, 'prices.person.cost').fill('58'); await own(p, 'prices.person.price').fill('118'); await own(p, 'prices.person.note').fill('New contract'); await own(p, 'prices.person.save').click(); await p.getByText('New contract').waitFor(); await shot(p, 'person'); is((await kai(p)).price === 112, 'today moved'); await p.keyboard.press('Escape') })
step('levels are a list of your own', 'owner', async (p) => { await p.goto(`${d.url}/people-prices?tab=levels`); await p.getByText('Consultant').first().waitFor(); await shot(p, 'levels') })
step('many are raised after a look at what it does', 'owner', async (p) => { await p.goto(`${d.url}/people-prices`); await own(p, 'prices.page.raise').click(); await own(p, 'prices.many.by').fill('5'); await own(p, 'prices.many.name').fill('New year'); await shot(p, 'raise'); await own(p, 'prices.many.preview').click(); await p.getByText('What it does to planned work').waitFor(); await shot(p, 'raise-preview'); is((await api(p, 'GET', '/r/rate_changes?q=New')).data.every((x) => x.name !== 'New year'), 'looking has changed something'); await own(p, 'prices.many.apply').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' }) })
step('and undone while it is still to come', 'owner', async (p) => { await p.goto(`${d.url}/people-prices?tab=changes`); const l = p.locator('li').filter({ hasText: 'New year' }).first(); await l.waitFor(); await shot(p, 'changes'); await l.locator('[data-action="prices.changes.undo"]').click(); await p.getByRole('dialog').or(p.getByRole('alertdialog')).getByRole('button', { name: 'Undo it' }).click(); await l.getByText('Undone').waitFor() })
step('logged time gets new prices only after a look', 'owner', async (p) => { await own(p, 'prices.changes.reprice').click(); await own(p, 'prices.reprice.from').fill(ahead(-60)); await own(p, 'prices.reprice.preview').click(); await p.getByText(/approved, invoiced or locked/).waitFor(); await shot(p, 'reprice'); await own(p, 'prices.reprice.cancel').click() })
step('usual values are few', 'owner', async (p) => { await own(p, 'prices.page.tabs.usual').click(); await p.getByText('People see their own price').first().waitFor(); await shot(p, 'usual') })
step('a project has its own role, level and price, changed in place', 'owner', async (p) => {
  await p.goto(`${d.url}/projects/${d.ids.project}?tab=people`); const r = row(p, 'Kai Lindqvist'); await r.waitFor(); await shot(p, 'team'); const f = r.locator('[data-action="projects.team.price"]'); await f.fill('1040'); const done = p.waitForResponse((x) => x.request().method() === 'PATCH'); await f.press('Enter'); is((await done).ok(), 'not saved')
  await r.locator('[data-action="prices.why.open"]').click(); await p.getByText('The first one counts').waitFor(); await p.getByText(/1040 a day of 8 hours/).waitFor(); await shot(p, 'why'); await p.keyboard.press('Escape') })
step('a quote in hours asks for a role of a level', 'owner', async (p) => { await p.goto(`${d.url}/documents/${d.ids.shop}`); await own(p, 'finance.hours-grid.level', '2').waitFor(); await pick(p, own(p, 'finance.hours-grid.level', '2'), 'Senior'); await p.waitForTimeout(1500); const g = await api(p, 'GET', `/documents/${d.ids.shop}/grid`); is(g.rows[2].says === 'Senior Developer', JSON.stringify(g.rows[2])); await own(p, 'finance.hours-grid.level', '2').scrollIntoViewIfNeeded(); await shot(p, 'grid') })
step('rate cards have a price for a role of a level', 'owner', async (p) => { const [level] = (await api(p, 'GET', '/r/job_levels?sort=-position')).data, [role] = (await api(p, 'GET', '/r/job_roles')).data, card = await api(p, 'POST', '/r/rate_cards', { name: 'Harbour Coffee 2027', currency: 'EUR' })
  for (const [who, hourly] of [[{ job_level_id: level.id }, 175], [{ job_role_id: role.id }, 125], [{ job_role_id: role.id, job_level_id: level.id }, 160]]) await api(p, 'POST', '/r/rates', { rate_card_id: card.id, ...who, hourly })
  await p.goto(`${d.url}/products?tab=rates`); await p.getByText('By role and level').first().waitFor(); await p.waitForTimeout(500); await shot(p, 'cards') })
step('somebody without finance finds no prices', 'member', async (p) => { await p.goto(`${d.url}/people-prices`); await p.getByText(/have access to this/).waitFor(); await p.goto(`${d.url}/projects/${d.ids.project}?tab=people`); await p.getByText('Role here').waitFor(); is(!(await p.locator('main').innerText()).includes('1040') && !(await act(p, 'projects.team.price').count()), 'a price shows'); await shot(p, 'team-member'); is((await call(p, 'GET', '/rates/people')).status === 403, 'prices over the API') })
step('it fits a phone, and the dark', 'owner', async (p) => { await p.setViewportSize({ width: 390, height: 800 }); for (const [u, n] of [['/people-prices', 'phone'], [`/projects/${d.ids.project}?tab=people`, 'phone-team']]) { await p.goto(d.url + u); await row(p, 'Kai Lindqvist').waitFor(); await fits(p); await shot(p, n) } await p.goto(`${d.url}/people-prices`); await own(p, 'prices.page.raise').click(); await p.waitForTimeout(300); await fits(p); await shot(p, 'phone-raise'); await p.setViewportSize({ width: 1360, height: 860 }); await p.evaluate(() => { document.documentElement.classList.add('dark'); document.documentElement.dataset.theme = 'dark' }); await p.goto(`${d.url}/people-prices?person=${(await kai(p)).user_id}`); await p.evaluate(() => { document.documentElement.classList.add('dark'); document.documentElement.dataset.theme = 'dark' }); await p.getByText('Over time').waitFor(); await shot(p, 'dark') })
run_()
