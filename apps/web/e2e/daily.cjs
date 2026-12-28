// The pages people open every day: my week, ready to invoice. Run it like core.cjs:
//   node apps/web/e2e/daily.cjs demo.json [screenshot-dir]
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

const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`); let at = 0
const phone = async (p, fn) => { await p.setViewportSize({ width: 390, height: 844 }); try { await fn() } finally { if (shots) await p.screenshot({ path: `${shots}/daily-phone-${++at}.png` }); await p.setViewportSize({ width: 1360, height: 860 }) } }
const minutes = async (p, start) => (await api(p, 'GET', `/time/my-week${start ? `?start=${start}` : ''}`)).minutes

step('my week proposes and logs only what is pressed', 'member', async (p) => {
  const day = new Date(Date.now() - 864e5).toISOString().slice(0, 10), before = await minutes(p, day); const m = await api(p, 'POST', '/r/activities', { kind: 'meeting', subject: 'Walk-through', starts_at: `${day}T15:00:00Z`, ends_at: `${day}T15:30:00Z` })
  await p.goto(`${d.url}/my-week?start=${day}`); const row = p.locator('li, div').filter({ has: act(p, 'time.my-week.accept') }).filter({ hasText: 'Walk-through' }).last(); await row.waitFor(); is(await minutes(p, day) === before, 'looking at the page logged something')
  await act(row, 'time.my-week.accept').click(); await p.waitForFunction(async ([s, b]) => (await (await fetch(`/api/v1/time/my-week?start=${s}`, { headers: { 'x-keystead': '1' } })).json()).minutes === b + 30, [day, before]); await api(p, 'DELETE', `/r/activities/${m.id}`)
  await phone(p, () => fits(p))
})
step('home shows the week and links to it', 'member', async (p) => { await p.goto(`${d.url}/home`); await p.locator('a[href="/my-week"]').last().click(); await act(p, 'time.my-week.earlier').waitFor() })
step('ready to invoice says what is in the way and makes one draft', 'manager', async (p) => {
  await p.goto(`${d.url}/ready-to-invoice`); const row = p.locator('li[data-item]').filter({ hasText: 'Menu redesign' }).first(); await row.getByText('Production isn’t completed yet').waitFor(); await phone(p, () => fits(p))
  await act(row, 'finance.ready.make-draft').click(); await p.waitForURL(/documents\/[0-9a-f-]{36}/); const made = p.url().split('/').pop(); const v = await api(p, 'GET', '/invoices/ready'), r = v.projects.find((x) => x.name === 'Menu redesign'); is(!r.ready.any && r.drafts.some((x) => x.id === made), 'it can be drafted a second time')
  await api(p, 'DELETE', `/r/documents/${made}`)
})
step('somebody without money rights sees no amounts and no button', 'member', async (p) => { await p.goto(`${d.url}/ready-to-invoice`); await p.getByText('This page is for people who run a project').waitFor(); is(!(await act(p, 'finance.ready.make-draft').count()), 'a member can draft') })
step('chase: a note and a promise are kept, the reminder is only prepared', 'owner', async (p) => {
  await p.goto(`${d.url}/to-chase`); const row = p.locator('li[data-item]').filter({ hasText: 'days late' }).first(); await row.getByText('Promised for').waitFor(); const id = await row.getAttribute('data-item'), was = (await api(p, 'GET', `/r/documents/${id}`)).last_reminded_at
  await act(row, 'finance.chase.write-note').click(); const day = new Date(Date.now() + 5 * 864e5).toISOString().slice(0, 10); await act(p, 'finance.chase.promised').fill(day); await act(p, 'finance.chase.note').fill('Paying on Friday'); await act(p, 'finance.chase.note-save').click(); await row.getByText('Paying on Friday').waitFor(); await row.getByText('Promised by').waitFor()
  await act(row, 'finance.chase.remind').click(); await act(p, 'finance.doc-dialogs.message').waitFor(); await act(p, 'finance.doc-dialogs.cancel').click(); is((await api(p, 'GET', `/r/documents/${id}`)).last_reminded_at === was, 'opening the mail sent it'); await phone(p, () => fits(p))
})
step('leave: what is left, and a request that is too long is refused', 'member', async (p) => {
  await p.goto(`${d.url}/time-off`); await p.getByText(/days left/).first().waitFor(); await act(p, 'time.time-off-page.request-time-off').click(); const f = p.getByRole('dialog'), y = new Date().getFullYear() + 1
  await f.getByLabel(/Start date/).fill(`${y}-05-03`); await f.getByLabel(/End date/).fill(`${y}-05-07`); await f.getByText(/^Takes/).waitFor(); await f.getByLabel(/End date/).fill(`${y}-08-30`); await f.getByText(/more than is left/).waitFor(); await act(p, 'records.save-changes').click(); await f.getByText(/Ask a manager/).nth(1).waitFor(); await phone(p, () => fits(p))
})
step('leave: a manager changes one person and goes back to the rule', 'manager', async (p) => {
  await p.goto(`${d.url}/time-off?tab=leave`); const row = p.locator('tr[data-item]').filter({ hasText: 'Priya Nair' }).first(); await act(row, 'time.leave.change-person').click(); await p.getByRole('dialog').getByLabel(/Days this year/).fill('31'); await act(p, 'records.save-changes').click(); await row.getByText('31 *').waitFor()
  await act(row, 'time.leave.reset-person').click(); await p.getByRole('alertdialog').or(p.getByRole('dialog')).getByRole('button', { name: 'Remove' }).click(); await row.getByText('31 *').waitFor({ state: 'detached' })
})
step('expected at completion: figures say how they are made and open', 'owner', async (p) => {
  await p.goto(`${d.url}/projects/${d.ids.project}?tab=budget`); const f = p.locator('li[data-item="cost_ahead"]'); await f.waitFor(); await f.getByText('cost rate').waitFor(); const v = await api(p, 'GET', `/projects/${d.ids.project}/expected`), n = Number(v.figures.find((x) => x.key === 'cost_ahead').value); is(n > 0, 'the bookings cost nothing')
  await act(f, 'projects.expected.open').click(); await p.getByText('Booking').first().waitFor(); await p.keyboard.press('Escape'); await phone(p, () => fits(p)); await p.goto(`${d.url}/reports/expected`); await p.getByText('Expected margin').first().waitFor()
})
step('expected at completion: hours only without rights to money', 'member', async (p) => { await p.goto(`${d.url}/projects/${d.ids.project}?tab=budget`); await p.locator('li[data-item="hours_end"]').waitFor(); is(!(await p.locator('li[data-item="cost_ahead"]').count()), 'a member sees costs') })
run()
