// Bundles, the client portal, reports and previews in a real browser. Run it like core.cjs:
//   node apps/web/e2e/access.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright'), { randomUUID } = require('node:crypto')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], { ids } = d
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

step('an admin makes a bundle and gives it to someone', 'owner', async (p) => {
  await p.goto(`${d.url}/settings/bundles`); await p.getByText('Consultant').first().waitFor(); await p.getByRole('button', { name: /new bundle/i }).first().click(); const f = p.getByRole('dialog')
  await f.getByLabel('Name', { exact: true }).fill('Bookkeeping help'); await f.getByRole('button', { name: /^(save|create)/i }).click(); const who = p.getByRole('dialog', { name: 'Who has Bookkeeping help' }); await who.getByRole('button', { name: 'Save' }).click(); await who.waitFor({ state: 'hidden' }); await p.getByText('Bookkeeping help').first().waitFor()
})
step('a consultant sees their own clients only', 'consultant', async (p) => {
  await p.goto(`${d.url}/companies`); await p.getByRole('heading', { name: 'Companies' }).first().waitFor(); const seen = (await api(p, 'GET', '/r/companies?limit=50')).total, all = 4
  is(seen < all, `sees ${seen} of ${all}`); is(!(await p.getByText('Atlas Mobility').count()), 'a client out of reach is listed')
})
step('a client lands on their own page', 'client', async (p) => { await p.goto(`${d.url}/home`); await p.waitForURL(/portal/); await p.getByRole('link', { name: /./ }).filter({ hasText: /project|website|refresh|%|tasks/i }).first().waitFor(); is(!(await p.getByRole('link', { name: 'Companies' }).count()), 'team navigation shows') })
step('a client reads their project and writes', 'client', async (p) => {
  await p.goto(`${d.url}/portal/projects/${ids.project}`); await p.getByLabel('Your message').fill('Looks good to us.'); const sent = p.waitForResponse((r) => r.request().method() === 'POST' && (r.request().postData() ?? '').includes('Looks good to us.')); await p.getByRole('button', { name: 'Send' }).click(); is((await sent).ok(), 'the message was not taken'); await p.waitForFunction(() => document.querySelector('[aria-label="Your message"]')?.value === ''); await p.getByText('Looks good to us.').waitFor(); await fits(p)
})
step('a client reads an invoice', 'client', async (p) => { await p.goto(`${d.url}/portal/documents/${ids.invoice}`); await p.getByRole('button', { name: /print/i }).waitFor() })
step('a client can open nothing else', 'client', async (p) => {
  for (const u of ['companies', 'reports', 'settings/members', `projects/${ids.project}`, 'planner']) { await p.goto(`${d.url}/${u}`); await p.waitForLoadState('networkidle'); is(!/Atlas Mobility|Fennel care plan/.test(await p.locator('body').innerText()), `${u} shows other clients`) }
  const got = await p.evaluate(async () => Promise.all(['/r/companies', '/r/projects', '/r/documents', '/org/members', '/reports/profitability'].map(async (u) => { const r = await fetch(`/api/v1${u}`); return r.ok ? ((v) => (v.data ?? v.filter((x) => x.name !== 'Mina Okafor')).length)(await r.json()) : 0 }))); is(got.join() === '0,0,0,0,0', `answers ${got}`)
})
step('the team answers and previews what the client sees', 'owner', async (p) => {
  await p.goto(`${d.url}/projects/${ids.project}`); await p.getByRole('tab', { name: 'Client', exact: true }).click(); await p.getByText('Looks good to us.').waitFor(); await p.getByRole('button', { name: 'See what they see' }).click(); await p.getByRole('dialog').getByText(/tasks/i).first().waitFor()
})
step('a ready-made report opens and is kept', 'owner', async (p) => {
  await p.goto(`${d.url}/reports`); await p.getByLabel('Find a report').fill('overdue'); await p.locator('a[href*="/reports/ready/"]').first().click(); await p.waitForURL(/reports\/(ready|.)/); await p.getByRole('button', { name: 'Save report' }).click()
  const f = p.getByRole('dialog'); await f.getByLabel('Name', { exact: true }).fill('Late work'); await f.getByRole('button', { name: 'Save report' }).click(); await p.waitForURL(/reports\/saved/); await p.goto(`${d.url}/reports`); await p.getByText('Late work').first().waitFor()
})
step('every ready-made report works', 'owner', async (p) => {
  await p.goto(`${d.url}/reports`); await p.getByLabel('Find a report').waitFor(); const links = [...new Set(await p.locator('main a[href^="/reports/"]').evaluateAll((a) => a.map((x) => x.getAttribute('href'))))]; is(links.length > 30, `only ${links.length} reports`)
  const wrong = [], q = [...links]; await Promise.all([1, 2, 3].map(async () => { const t = await p.context().newPage(); while (q.length) { const u = q.shift(), bad = []; const h = (r) => r.status() >= 400 && bad.push(`${r.status()} ${new URL(r.url()).pathname}`); t.on('response', h); await t.goto(d.url + u); await t.waitForLoadState('networkidle').catch(() => {}); if (bad.length || /went wrong|not found/i.test(await t.locator('main').first().innerText())) wrong.push(`${u} ${bad}`); t.off('response', h) } await t.close() }))
  is(!wrong.length, wrong.join('; '))
})
step('a report is built from nothing', 'owner', async (p) => { await p.goto(`${d.url}/reports/new`); await p.getByRole('heading').first().waitFor(); await fits(p) })
step('links and files show in place', 'owner', async (p) => {
  const link = (href, text = href) => ({ type: 'paragraph', content: [{ type: 'text', text, marks: [{ type: 'link', attrs: { href } }] }] })
  const doc = await api(p, 'POST', '/r/docs', { title: 'Links', content: { type: 'doc', content: [link('https://www.youtube.com/watch?v=aqz-KE-bpKQ'), link('https://example.com/clip.mp4'), link('https://www.figma.com/file/abc123/Design')] } })
  await p.goto(`${d.url}/docs/${doc.id}`); await p.getByText('YouTube').first().waitFor(); await p.getByText('Figma').first().waitFor(); is(!(await p.locator('iframe').count()), 'something outside loaded before anyone asked')
})
step('a client finds what waits for their signature', 'owner', async (p, page) => {
  const [who, f] = [randomUUID(), randomUUID()], a = await api(p, 'POST', '/r/agreements', { title: 'Working terms', company_id: ids.company, content: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'We agree.' }] }, { type: 'paragraph', content: [{ type: 'field', attrs: { id: 's1' } }] }] } })
  await api(p, 'PUT', `/agreements/${a.id}/recipients`, [{ id: who, name: 'Mina Okafor', email: d.client, sign_order: 1 }]); await api(p, 'PUT', `/agreements/${a.id}/fields`, [{ id: f, recipient_id: who, kind: 'signature', label: 'Sign', node_id: 's1' }]); await api(p, 'POST', `/agreements/${a.id}/send`, {})
  const c = await page('client'); await c.goto(`${d.url}/portal`); await c.getByRole('button', { name: /review and sign working terms/i }).click(); await c.waitForURL(/\/sign\//); await c.getByText('We agree.').first().waitFor()
})
step('a link in a message is shown', 'client', async (p) => { await p.goto(`${d.url}/portal/projects/${ids.project}`); await p.getByLabel('Your message').fill('See https://www.youtube.com/watch?v=aqz-KE-bpKQ.'); await p.getByRole('button', { name: 'Send' }).click(); await p.getByRole('button', { name: 'Show here' }).first().waitFor() })
step('the portal fits a phone', 'client', async (p) => { await p.setViewportSize({ width: 390, height: 800 }); for (const u of ['portal', `portal/projects/${ids.project}`, `portal/documents/${ids.invoice}`]) { await p.goto(`${d.url}/${u}`); await p.waitForLoadState('networkidle'); await fits(p) } })
void run()
