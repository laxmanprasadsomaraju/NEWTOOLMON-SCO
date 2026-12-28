// The money of a consulting company: maximums, parts of a fixed price, client orders, approvals and quotes in hours. Run it like core.cjs:
//   node apps/web/e2e/money.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const is = (ok, why) => { if (!ok) throw new Error(why) }
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const run = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 }, acceptDownloads: true }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/)
    return (people[who] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)) }
    if (shots && p) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  await b.close(); process.exit(failed ? 1 : 0)
}

const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}:visible`); let at = 0
/** Every screen also holds on a phone and in the dark. */
const looks = async (p) => {
  await p.setViewportSize({ width: 390, height: 844 }); try { await p.waitForTimeout(300); await fits(p); if (shots) await p.screenshot({ path: `${shots}/money-phone-${++at}.png` }) } finally { await p.setViewportSize({ width: 1360, height: 860 }) }
  if (shots) { const was = await p.evaluate(() => document.documentElement.className); await p.evaluate(() => document.documentElement.classList.add('dark')); await p.waitForTimeout(200); await p.screenshot({ path: `${shots}/money-dark-${at}.png` }); await p.evaluate((c) => { document.documentElement.className = c }, was) }
}
const saved = async (p) => { await p.waitForTimeout(700); await p.waitForFunction(() => ![...document.querySelectorAll('[role=status]')].some((x) => x.textContent === 'Saving')) }

step('a maximum shows what is used and when it runs out', 'manager', async (p) => {
  await p.goto(`${d.url}/projects/${d.ids.support}?tab=budget`); await p.getByText(/At the present pace it runs out on/).waitFor(); await looks(p)
  await act(p, 'projects.cap.change').click(); await act(p, 'projects.cap.amount').fill('5000'); await act(p, 'projects.cap.save').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' }); const v = await api(p, 'GET', `/projects/${d.ids.support}/cap`); is(Number(v.cap) === 5000 && v.levels.join() === '75,90', JSON.stringify(v))
})
step('a member sees how much is used, never the amounts', 'member', async (p) => { const v = await api(p, 'GET', `/projects/${d.ids.support}/cap`); is(v.used === undefined && v.cap === undefined && v.used_pct !== undefined, JSON.stringify(v)); await p.goto(`${d.url}/projects/${d.ids.support}?tab=budget`); await p.getByText(/% used/).first().waitFor(); is(!(await act(p, 'projects.cap.change').count()), 'a member can change it') })
step('a part that is ready goes on one draft, once', 'manager', async (p) => {
  await p.goto(`${d.url}/projects/${d.ids.loyalty}?tab=budget`); await act(p, 'projects.plan.invoice').first().waitFor(); await looks(p); await act(p, 'projects.plan.change').click(); await p.getByRole('dialog').waitFor(); await looks(p); await p.keyboard.press('Escape')
  await act(p, 'projects.plan.invoice').first().click(); await p.waitForURL(/documents\/[0-9a-f-]{36}/); const id = p.url().split('/').pop().slice(0, 36); await p.goto(`${d.url}/projects/${d.ids.loyalty}?tab=budget`); await p.getByText('On a draft').first().waitFor(); is(!(await p.locator('li, tr, div[data-item]').filter({ hasText: 'On a draft' }).last().locator('[data-action="projects.plan.invoice"]').count()), 'it can be invoiced again'); await api(p, 'DELETE', `/r/documents/${id}`)
})
step('client orders say what is left and which one ends', 'owner', async (p) => {
  await p.goto(`${d.url}/invoices?tab=orders`); const row = p.locator('[data-item]').filter({ hasText: 'PO-4711' }).first(); await row.waitFor(); await looks(p); await p.goto(`${d.url}/invoices?tab=orders&order=${d.ids.order}`); await p.getByRole('dialog').getByLabel(/number/i).first().waitFor(); await looks(p)
  await p.goto(`${d.url}/documents/${d.ids.invoice}`); await p.getByText('PO-4711').first().waitFor()
})
step('a big discount asks for approval first, and only the one asked can say yes', 'owner', async (p, page) => {
  const q = await api(p, 'POST', '/r/documents', { kind: 'quote', title: 'Spring campaign', company_id: d.ids.company, discount_pct: 20 }); await api(p, 'PUT', `/documents/${q.id}/lines`, [{ name: 'Campaign', quantity: 1, unit_price: 3000 }]); await p.goto(`${d.url}/documents/${q.id}`); await p.getByText('Needs Ada Moreno').waitFor(); is(!(await p.getByRole('button', { name: 'Send quote' }).count()), 'sending is offered'); await looks(p)
  await p.getByRole('button', { name: 'Request approval' }).first().click(); await p.getByRole('dialog').getByText('Ada Moreno').first().waitFor(); await act(p, 'finance.doc-dialogs.submit').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' })
  const a = await page('manager'); await a.goto(`${d.url}/inbox?tab=approvals`); await a.getByText('Spring campaign').first().waitFor(); await a.goto(`${d.url}/documents/${q.id}`); await a.getByRole('button', { name: 'Approve' }).first().click(); if (await a.getByRole('dialog').count()) await a.getByRole('dialog').getByRole('button', { name: 'Approve' }).click(); await a.waitForTimeout(800)
  is((await api(p, 'GET', `/r/documents/${q.id}`)).status === 'approved', 'it is not approved'); await p.reload(); await p.getByRole('button', { name: 'Send quote' }).first().waitFor()
})
step('a rule is written, tried and paused', 'owner', async (p) => {
  await p.goto(`${d.url}/settings/approvals`); await p.getByText('Big discounts').waitFor(); await looks(p); await act(p, 'settings.approvals.new').click(); await act(p, 'settings.approvals.name').fill('Large invoices'); await act(p, 'settings.approvals.kind', 'quote').click(); await act(p, 'settings.approvals.kind', 'invoice').click(); await act(p, 'settings.approvals.total').fill('50000'); await looks(p); await act(p, 'settings.approvals.save').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' })
  const li = p.locator('li[data-item]').filter({ hasText: 'Large invoices' }); await li.getByText(/Approved by any manager/).waitFor(); await li.locator('[data-action="settings.approvals.edit"]').click(); await p.getByText(/As saved, it holds for/).waitFor(); await p.keyboard.press('Escape'); await li.locator('[data-action="settings.approvals.active"]').click(); await p.waitForTimeout(400); const r = (await api(p, 'GET', '/r/approval_rules?limit=50')).data.find((x) => x.name === 'Large invoices'); is(r.active === false && r.kinds.join() === 'invoice', JSON.stringify(r))
})
step('somebody away has a stand-in', 'manager', async (p) => {
  await p.goto(`${d.url}/settings/approvals`); await act(p, 'settings.approvals.stand-in-new').click(); await act(p, 'settings.approvals.stand-in-who').click(); await p.getByRole('option', { name: 'Robin Hale' }).click(); await looks(p); await act(p, 'settings.approvals.stand-in-save').click(); await p.getByText('stands in for you').waitFor(); await act(p, 'settings.approvals.stand-in-remove').first().click(); await p.getByText('stands in for you').waitFor({ state: 'detached' })
})
step('hours in a grid become the lines, and the keyboard moves through them', 'owner', async (p) => {
  await p.goto(`${d.url}/documents/${d.ids.shop}`); await act(p, 'finance.hours-grid.add-row').waitFor(); const cell = p.locator('[data-cell="1:4"]'); await cell.fill('10'); await cell.press('Enter'); is(await p.evaluate(() => document.activeElement.dataset.cell) === '2:4', 'Enter does not go down'); await saved(p); const g = await api(p, 'GET', `/documents/${d.ids.shop}/grid`), v = await api(p, 'GET', `/documents/${d.ids.shop}/full`); is(Number(g.total.hours) === 266 && !g.lines_changed, JSON.stringify(g.total)); is(Math.abs(Number(v.document.subtotal) - Number(g.net.price)) < 0.001, 'the lines say something else'); await looks(p)
  await act(p, 'finance.hours-grid.add-row').click(); await saved(p); await act(p, 'finance.hours-grid.row-menu', '3').click(); await act(p, 'finance.hours-grid.row-remove').click(); await saved(p); is((await api(p, 'GET', `/documents/${d.ids.shop}/grid`)).rows.length === 3, 'the row is still there')
})
step('a quote starts its hours by week or phase', 'manager', async (p) => {
  const q = await api(p, 'POST', '/r/documents', { kind: 'quote', title: 'Audit', company_id: d.ids.company }); await p.goto(`${d.url}/documents/${q.id}`); await act(p, 'finance.hours-grid.by-phase').click(); await saved(p); const c = p.locator('[data-cell="0:0"]'); await c.fill('16'); await c.press('Tab'); await saved(p); await act(p, 'finance.hours-grid.phase', '0').click(); await act(p, 'finance.hours-grid.phase-name').fill('Interviews'); await saved(p); await p.keyboard.press('Escape'); const g = await api(p, 'GET', `/documents/${q.id}/grid`); is(g.unit === 'phase' && g.columns[0].name === 'Interviews' && Number(g.total.hours) === 16, JSON.stringify(g)); await looks(p); await api(p, 'DELETE', `/r/documents/${q.id}`)
})
step('somebody without money rights gets no price, cost or margin', 'member', async (p) => { for (const u of [`/documents/${d.ids.shop}/grid`, `/documents/${d.ids.shop}/full`, '/client-orders', '/r/approval_rules']) { const s = await p.evaluate((x) => fetch(`/api/v1${x}`, { headers: { 'x-keystead': '1' } }).then((r) => r.status), u); is(s === 403 || s === 404, `${u} answered ${s}`) } })
run()
