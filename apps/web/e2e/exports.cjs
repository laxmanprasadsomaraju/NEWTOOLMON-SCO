// Dashboards and reports as files, by mail, at an address, in an earlier version and on another website; long charts, radar and tables. Run it like core.cjs:
//   node apps/web/e2e/exports.cjs demo.json [screenshot-dir]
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

const T = Date.now().toString(36), q = (source, measure, group_by, x = {}) => ({ query: { source, measure, group_by }, ...x }); let board, at = 0
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), chart = (p, title) => p.locator(`section[aria-label="${title}"]`)
const phone = async (p, fn) => { await p.setViewportSize({ width: 390, height: 844 }); try { await fn() } finally { if (shots) await p.screenshot({ path: `${shots}/phone-${++at}.png` }); await p.setViewportSize({ width: 1360, height: 860 }) } }
const open = async (p, id) => { await p.goto(`${d.url}/dashboards/${id ?? board}`); await p.waitForLoadState('networkidle') }
const fs = require('node:fs')
const option = async (p, id) => { await act(p, 'dashboards.dashboard-options').click(); await act(p, id).click() }
const got = async (p, id) => { await act(p, 'export.open').click(); const [f] = await Promise.all([p.waitForEvent('download', { timeout: 40000 }), act(p, id).click()]), at = await f.path(), b = fs.readFileSync(at); if (shots) fs.copyFileSync(at, `${shots}/${f.suggestedFilename()}`); return { name: f.suggestedFilename(), b } }
const filtered = (p) => JSON.parse(new URL(p.url()).searchParams.get('f') ?? '{}')

step('a page with a long line, a radar and tables', 'owner', async (p) => {
  const days = (n) => { const x = new Date(Date.now() - n * 864e5); return x.toISOString().slice(0, 10) }, co = (await api(p, 'POST', '/r/companies', { name: `Pages ${T}` })).id
  await Promise.all([0, 1, 2, 3].map(async (k) => { for (let i = k; i < 24; i += 4) await api(p, 'POST', '/r/deals', { name: `Deal ${i} ${T}`, value: 500 + i * 137, company_id: co, source: ['Web', 'Fair', 'Friend', 'Phone'][i % 4], expected_close: days(i * 9) }) }))
  board = (await api(p, 'POST', '/dashboards/build', { name: `Pages ${T}`, filters: [{ key: 'client', kind: 'record', of: 'companies', label: 'Client' }], widgets: [
    { type: 'line', title: 'Long line', settings: q('deals', 'sum:value', ['expected_close:day']), w: 12, h: 5 }, { type: 'radar', title: 'Round', settings: q('deals', 'sum:value', ['source']), w: 6, h: 5 }, { type: 'table', title: 'By source', settings: q('deals', 'sum:value', ['source']), w: 6, h: 5 }, { type: 'list', title: 'All deals', settings: { source: 'deals', columns: ['name', 'source', 'value', 'expected_close'], sort: '-value' }, w: 12, h: 6 }] })).id
  await open(p); await chart(p, 'Round').locator('figure svg').first().waitFor(); is(await p.locator('section [data-range]').count() === 1, 'the long line has no strip'); await fits(p)
})
step('looking closer at a long line, with the keyboard', 'owner', async (p) => {
  const c = chart(p, 'Long line'), g = act(c, 'charts.range.from'), was = await g.getAttribute('aria-valuetext'); await g.focus(); for (let i = 0; i < 3; i++) await p.keyboard.press('Shift+ArrowRight'); is(await g.getAttribute('aria-valuetext') !== was, 'the keys did nothing')
  const m = act(c, 'charts.range.move'), box = await m.boundingBox(); await p.mouse.move(box.x + box.width / 2, box.y + 10); await p.mouse.down(); await p.mouse.move(box.x + box.width / 2 - 120, box.y + 10, { steps: 4 }); await p.mouse.up(); if (shots) await p.screenshot({ path: `${shots}/closer.png` }); await act(c, 'charts.range.all').click(); is(await g.getAttribute('aria-valuetext') === was, 'it did not go back')
})
step('a table is searched, filtered, sorted, grouped and pinned, and a link opens the same', 'owner', async (p) => {
  const c = chart(p, 'All deals'), rows = () => c.locator('tbody tr').count(), all = await rows(); await act(c, 'charts.table.search').fill('Deal 1'); await p.waitForTimeout(500); is(await rows() < all, 'search did nothing'); await act(c, 'charts.table.search').fill(''); await p.waitForTimeout(400)
  await c.locator('thead th').nth(1).hover(); await act(c, 'charts.table.column', 'source').click(); await act(p, 'charts.table.value', 'Web').click(); await act(p, 'charts.table.value', 'Fair').click(); await act(p, 'charts.table.group').click(); await p.keyboard.press('Escape'); await p.waitForTimeout(500); if (shots) await p.screenshot({ path: `${shots}/grouped.png`, fullPage: true })
  const text = await c.locator('tbody').innerText(); is(/Web/.test(text) && /Fair/.test(text) && !/Friend|Phone/.test(text), 'the column filter did not hold'); const f = filtered(p); is(Object.values(f.tables ?? {})[0]?.group === 'source', 'the address misses the table'); await p.reload(); await c.locator('tbody').waitFor(); await p.waitForTimeout(700); is(!/Friend|Phone/.test(await c.locator('tbody').innerText()), 'the link opens another view')
  const names = await p.locator('[data-action^="charts.table."]').evaluateAll((l) => l.filter((e) => !(e.getAttribute('aria-label') || e.innerText || e.getAttribute('title') || e.labels?.length || e.closest('label'))).length); is(!names, `${names} controls without a name`)
})
step('the page as PDF, Excel, CSV and picture, with what is on screen', 'owner', async (p) => {
  const pdf = await got(p, 'export.pdf'); is(pdf.name.endsWith('.pdf') && pdf.b.subarray(0, 5).toString() === '%PDF-', pdf.name); const x = await got(p, 'export.excel'); is(x.name.endsWith('.xlsx') && x.b.subarray(0, 2).toString() === 'PK', x.name); const z = await got(p, 'export.csv'); is(z.name.endsWith('.zip'), z.name); const s = (await got(p, 'export.svg')).b.toString(); is(s.startsWith('<svg') && s.includes('Round') && s.includes('Deal '), 'the drawing misses something')
  await act(p, 'export.open').click(); await act(p, 'export.options').click(); await act(p, 'export.orientation').click(); await p.getByRole('option', { name: 'Portrait' }).click(); if (shots) await p.screenshot({ path: `${shots}/options.png` }); const [f] = await Promise.all([p.waitForEvent('download', { timeout: 40000 }), act(p, 'export.make').click()]); if (shots) await f.saveAs(`${shots}/portrait.pdf`)
})
step('mailed every week, also to somebody outside', 'owner', async (p) => {
  await option(p, 'dashboards.email-it'); await act(p, 'dashboards.schedules.add').click(); await act(p, 'dashboards.schedules.outside').fill('client@example.com'); await p.getByRole('note').filter({ hasText: 'may see' }).waitFor(); if (shots) await p.screenshot({ path: `${shots}/schedule-form.png` }); await act(p, 'dashboards.schedules.save').click(); await act(p, 'dashboards.schedules.send-me').waitFor()
  const l = (await api(p, 'GET', `/dashboards/${board}/schedules`)).data; is(l.length === 1 && l[0].outside[0] === 'client@example.com', JSON.stringify(l)); await act(p, 'dashboards.schedules.remove').click(); await act(p, 'dashboards.schedules.remove').waitFor({ state: 'detached' }); await p.keyboard.press('Escape')
})
step('an address of its own, and the one before still leads there', 'owner', async (p) => {
  const name = async (n) => { await act(p, 'dashboards.address.name').fill(n); await act(p, 'dashboards.address.save').click(); await p.getByRole('dialog').getByText('Address changed').or(p.getByText('Address changed')).first().waitFor(); await p.waitForTimeout(400) }
  await option(p, 'dashboards.address'); await name(`pages-${T}`); await name(`better-${T}`); if (shots) await p.screenshot({ path: `${shots}/address.png` }); await p.keyboard.press('Escape'); await p.goto(`${d.url}/d/pages-${T}`); await p.waitForURL(new RegExp(`/d/better-${T}`)); await chart(p, 'Round').waitFor(); await p.goto(`${d.url}/d/nothing-${T}`); await p.getByText('This address leads nowhere').waitFor()
})
step('a change is in the history and can be taken back', 'owner', async (p) => {
  await api(p, 'PATCH', `/dashboards/${board}/parts`, { name: `Pages again ${T}`, change: [{ id: (await api(p, 'GET', `/dashboards/${board}/definition`)).widgets.find((w) => w.title === 'Round').id, title: 'Rounder' }] }); await open(p); await chart(p, 'Rounder').waitFor(); await option(p, 'dashboards.history'); await act(p, 'dashboards.history.compare').last().click(); await p.waitForTimeout(500); if (shots) await p.screenshot({ path: `${shots}/history.png` })
  await act(p, 'dashboards.history.go-back').first().click(); await p.waitForTimeout(900); await p.keyboard.press('Escape'); await open(p); await chart(p, 'Round').waitFor(); is((await api(p, 'GET', `/r/dashboards/${board}`)).name === `Pages ${T}`, 'the name stayed')
})
step('a public link opens on the website it was made for and on no other', 'owner', async (p) => {
  await act(p, 'dashboards.share').first().click(); await act(p, 'dashboards.access.public-links').click(); await act(p, 'share-dialog.words').fill('For our client'); await act(p, 'share-dialog.websites').fill('https://www.client.example'); if (shots) await p.screenshot({ path: `${shots}/link.png` }); await act(p, 'share-dialog.create-link').click(); const u = await p.getByRole('status').locator('input').first().inputValue(); is(/\/s\/for-our-client-[\w-]{40,}$/.test(u), u); await p.keyboard.press('Escape')
  // The websites aren't real: the browser is given a page for each, and may go from them to this machine.
  const token = u.split('/').pop(), own = await chromium.launch({ args: ['--disable-features=LocalNetworkAccessChecks'] }), c = await own.newContext(), v = await c.newPage(); await c.route(/^https:\/\/www\.(client|other)\.example\//, (r) => r.fulfill({ contentType: 'text/html', body: `<iframe src="${d.url}/e/${token}" width="900" height="700"></iframe>` }))
  try { await v.goto('https://www.client.example/'); await v.frameLocator('iframe').getByText('By source').first().waitFor({ timeout: 15000 }); if (shots) await v.screenshot({ path: `${shots}/embedded.png` }); await v.goto('https://www.other.example/'); await v.waitForTimeout(2500); is(!(await v.frameLocator('iframe').getByText('By source').count()), 'another website shows it'); const r = await v.request.get(`${d.url}/s/${token}`); is(/frame-ancestors 'self'/.test(r.headers()['content-security-policy'] ?? ''), 'the page itself can be framed') } finally { await own.close() }
})
step('admins see who opened what, and define colours for everyone', 'owner', async (p) => {
  await p.goto(`${d.url}/settings/protection?tab=log`); const s = p.locator('section').filter({ hasText: 'Opened dashboards and reports' }).last(); await s.getByText(/Embedded in a page/).first().waitFor(); if (shots) await p.screenshot({ path: `${shots}/opens.png`, fullPage: true })
  await p.goto(`${d.url}/settings/organisation`); await act(p, 'settings.palettes.add').click(); await act(p, 'settings.palettes.name').last().fill(`House ${T}`); await act(p, 'settings.palettes.save').click(); await act(p, 'settings.palettes.save').waitFor({ state: 'detached' }); await act(p, 'settings.palettes.add').scrollIntoViewIfNeeded(); if (shots) await p.screenshot({ path: `${shots}/palettes.png` })
  await open(p); await option(p, 'dashboards.settings'); await p.getByRole('dialog').getByText(`House ${T}`).waitFor(); if (shots) await p.screenshot({ path: `${shots}/pick-palette.png` }); await act(p, 'dashboards.settings.cancel').click()
})
step('it fits a phone, light and dark', 'owner', async (p) => { for (const colorScheme of ['light', 'dark']) await phone(p, async () => { await p.emulateMedia({ colorScheme }); await open(p); await p.waitForTimeout(500); await fits(p); if (shots) await p.screenshot({ path: `${shots}/phone-full-${colorScheme}.png`, fullPage: true }) }); await open(p); await p.waitForTimeout(500); if (shots) await p.screenshot({ path: `${shots}/dark.png`, fullPage: true }) })
step('tidied up', 'owner', async (p) => { await p.emulateMedia({ colorScheme: 'light' }); await api(p, 'DELETE', `/r/dashboards/${board}`); await api(p, 'PATCH', '/org', { settings: { brand_palettes: [] } }) })
void run()
