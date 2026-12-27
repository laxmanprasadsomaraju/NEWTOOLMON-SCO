// Building a dashboard: the panel to add things from, linked reports, pictures and web pages, locked filters, live figures, folders and lists. Run it like core.cjs:
//   node apps/web/e2e/dashboards.cjs demo.json [screenshot-dir]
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
    const c = await b.newContext({ viewport: { width: 1440, height: 900 } }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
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
const T = Date.now().toString(36); let board, near, secret, folder
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), tile = (p, title) => p.locator(`section[aria-label="${title}"]`)
const open = async (p) => { await p.goto(`${d.url}/dashboards/${board}`); await p.locator('[data-region="page.content"]').waitFor(); await p.waitForLoadState('networkidle') }
const widgets = async (p) => (await api(p, 'GET', `/r/widgets?limit=200&filter=${encodeURIComponent(JSON.stringify({ field: 'dashboard_id', op: 'eq', value: board }))}`)).data
const option = async (p, id) => { await act(p, 'dashboards.dashboard-options').click(); await act(p, id).click() }

step('a dashboard and reports to put on it', 'owner', async (p) => {
  near = (await api(p, 'POST', '/r/companies', { name: `Harbour ${T}` })).id; const far = (await api(p, 'POST', '/r/companies', { name: `Hills ${T}` })).id
  await api(p, 'POST', '/r/deals', { name: `One ${T}`, value: 1200, company_id: near, source: `Src${T}` }); await api(p, 'POST', '/r/deals', { name: `Two ${T}`, value: 300, company_id: far, source: `Src${T}` })
  const settings = { query: { source: 'deals', measure: { agg: 'sum', field: 'value' }, filter: { field: 'source', op: 'eq', value: `Src${T}` } } }
  folder = (await api(p, 'POST', '/report-folders', { name: `Sales ${T}`, visibility: 'main' })).id; const open_ = (await api(p, 'POST', '/saved_reports', { name: `Pipeline ${T}`, type: 'number', visibility: 'main', settings })).id
  secret = (await api(p, 'POST', '/saved_reports', { name: `Hush ${T}`, type: 'number', visibility: 'private', settings })).id; await api(p, 'POST', '/pages/batch', { action: 'move', folder_id: folder, items: [{ kind: 'saved_report', id: open_ }] })
  board = (await api(p, 'POST', '/dashboards/build', { name: `Built ${T}`, visibility: 'main', everyone: 'view', filters: [{ key: 'client', kind: 'record', of: 'companies', label: 'Client' }], widgets: [{ type: 'bar', title: 'Wide', settings: { query: { source: 'deals', measure: { agg: 'count' }, group_by: [{ field: 'source' }] } }, w: 6, h: 4 }] })).id
})
step('a report from its folder goes on with a press', 'owner', async (p) => {
  await open(p); await act(p, 'dashboards.add-widget').click(); await act(p, 'dashboards.add-panel.folder', folder).click(); await act(p, 'dashboards.add-panel.item').filter({ hasText: `Pipeline ${T}` }).click()
  await tile(p, `Pipeline ${T}`).getByText(/1[.,]5/).first().waitFor(); const w = (await widgets(p)).find((x) => x.settings.report_id); is(w && w.x === 6 && w.y === 0, `not in the first gap: ${JSON.stringify(w)}`); is(await tile(p, `Pipeline ${T}`).locator('[data-region="dashboards.linked"]').count() === 1, 'nothing says it is linked')
})
step('a ready-made widget is dragged to its place', 'owner', async (p) => {
  await act(p, 'dashboards.add-panel.tabs').first().getByText('Ready-made').or(p.getByRole('tab', { name: 'Ready-made' })).first().click(); const i = act(p, 'dashboards.add-panel.item').first(), from = await i.boundingBox(), before = (await widgets(p)).length, wide = await p.locator('[data-widget]').first().boundingBox()
  await p.mouse.move(from.x + 40, from.y + 12); await p.mouse.down(); await p.mouse.move(wide.x + 200, wide.y + 60, { steps: 8 }); await p.mouse.move(wide.x + 20, wide.y + 10, { steps: 6 }); await p.locator('[data-region="dashboards.landing"]').waitFor(); if (shots) await p.screenshot({ path: `${shots}/dragging.png` }); await p.mouse.up()
  await p.waitForFunction((n) => document.querySelectorAll('[data-widget]').length > n, before); const l = await widgets(p); is(l.length === before + 1, 'nothing was added'); const top = l.filter((w) => w.x === 0 && w.y === 0); is(top.length === 1 && top[0].title !== 'Wide', `it is not where it was dropped: ${JSON.stringify(l.map((w) => [w.title, w.x, w.y, w.w, w.h]))}`)
  await p.waitForTimeout(300); await i.hover(); await p.mouse.down(); await p.mouse.move(wide.x + 200, wide.y + 60, { steps: 5 }); await p.keyboard.press('Escape'); await p.mouse.up(); await p.waitForTimeout(400); is((await widgets(p)).length === before + 1, 'Escape added it all the same')
})
step('the panel is searched and used with the keyboard', 'owner', async (p) => {
  await act(p, 'dashboards.add-panel.search').fill('picture'); await act(p, 'dashboards.add-panel.item', 'image').focus(); await p.keyboard.press('Enter'); await act(p, 'dashboards.picture.address').fill('http://x.example/a.png'); is(await act(p, 'dashboards.config.add-to-dashboard').isDisabled(), 'an address without https is taken')
  await act(p, 'dashboards.picture.address').fill(''); await act(p, 'dashboards.picture.file').setInputFiles({ name: 'our-logo.png', mimeType: 'image/png', buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64') }); await p.getByRole('dialog').locator('img[alt="our logo"]').waitFor(); await act(p, 'dashboards.config.add-to-dashboard').click(); await p.locator('[data-widget] img[alt="our logo"]').waitFor()
})
step('a web page stays in its frame', 'owner', async (p) => {
  await act(p, 'dashboards.add-panel.search').fill('web page'); await act(p, 'dashboards.add-panel.item', 'embed').click(); await act(p, 'dashboards.config.page-address').fill('https://example.com/'); await act(p, 'dashboards.config.add-to-dashboard').click(); const f = p.locator('[data-widget] iframe'); await f.waitFor(); is(!/navigation/.test(await f.getAttribute('sandbox')), 'it may move the page')
})
step('figures are switched off while arranging', 'owner', async (p) => {
  await act(p, 'dashboards.add-panel.close').click(); await act(p, 'dashboards.live-figures').click(); let asked = 0; const count = (r) => { if (r.url().endsWith('/dashboards/preview')) asked++ }; p.on('request', count); await p.reload(); await p.getByText('Figures are off while you arrange').waitFor(); await p.waitForTimeout(800); is(asked === 0, `${asked} questions were asked`); if (shots) await p.screenshot({ path: `${shots}/off.png` })
  await act(p, 'dashboards.live-figures').click(); await tile(p, `Pipeline ${T}`).getByText(/1[.,]5/).first().waitFor(); p.off('request', count)
})
step('a filter gets help text and a lock', 'owner', async (p) => {
  await option(p, 'dashboards.set-up-filters'); await act(p, 'dashboards.filter-setup.about').fill('Whose work this is'); await act(p, 'dashboards.filter-setup.lock').click(); const v = p.locator('[data-region="dashboards.filter-setup.value"]'); await act(v, 'dashboards.filters.record').click(); await p.keyboard.type(`Harbour ${T}`); await p.getByRole('option', { name: `Harbour ${T}` }).click(); await p.keyboard.press('Escape'); if (shots) await p.screenshot({ path: `${shots}/filters.png` })
  await act(p, 'dashboards.filter-setup.save').click(); await p.locator('[data-region="dashboards.locked-filter"]').filter({ hasText: `Harbour ${T}` }).waitFor(); await tile(p, `Pipeline ${T}`).getByText(/1[.,]2/).first().waitFor()
})
step('a reader sees the lock and can’t get round it with an address', 'member', async (p) => {
  await p.goto(`${d.url}/dashboards/${board}?f=${encodeURIComponent(JSON.stringify({ more: { client: [] } }))}`); await p.locator('[data-region="dashboards.locked-filter"]').waitFor(); await tile(p, `Pipeline ${T}`).getByText(/1[.,]2/).first().waitFor(); is(await act(p, 'dashboards.add-widget').count() === 0 && await act(p, 'dashboards.live-figures').count() === 0, 'a reader may build')
})
step('a private report stays hidden from others', 'owner', async (p, page) => {
  await api(p, 'POST', `/dashboards/${board}/reports`, { report_id: secret }); const m = await page('member'); await open(m); await m.getByText('This report was deleted or isn’t open to you').waitFor(); is(!(await m.content()).includes(`Hush ${T}`), 'its name shows'); if (shots) await m.screenshot({ path: `${shots}/closed.png` })
})
step('the owner looks at it as a reader does', 'owner', async (p) => {
  await open(p); await option(p, 'dashboards.as-reader'); await act(p, 'dashboards.back-to-editing').waitFor(); is(await act(p, 'dashboards.add-widget').count() === 0 && await act(p, 'dashboards.live-figures').count() === 0, 'the means to build still show'); await act(p, 'dashboards.back-to-editing').click(); await act(p, 'dashboards.add-widget').waitFor()
})
step('a link is turned into a copy', 'owner', async (p) => {
  await open(p); const t = tile(p, `Pipeline ${T}`); await t.hover(); await act(t, 'dashboards.tile.options-for').click(); await act(p, 'dashboards.tile.unlink').click(); await t.locator('[data-region="dashboards.linked"]').waitFor({ state: 'detached' }); is((await widgets(p)).filter((w) => w.settings.report_id).length === 1, 'it is still linked')
})
step('dashboards in folders: made, moved, found, deleted and brought back', 'owner', async (p) => {
  await p.goto(`${d.url}/dashboards`); await act(p, 'pages.folders.new').click(); await act(p, 'pages.folder.name').fill(`Folder ${T}`); await act(p, 'pages.folder.save').click(); await p.getByText('Nothing in here yet').waitFor(); await act(p, 'pages.folders.all', 'all').click()
  await act(p, 'pages.list.search').fill(`Built ${T}`); await act(p, 'pages.list.select', board).click(); await act(p, 'pages.list.move-selected').click(); await act(p, 'pages.folder.pick').click(); await p.getByRole('option', { name: `Folder ${T}` }).click(); await act(p, 'pages.list.move-here').click(); await act(p, 'pages.folders.open').filter({ hasText: `Folder ${T}` }).click(); await act(p, 'pages.list.open', board).waitFor(); if (shots) await p.screenshot({ path: `${shots}/list.png` })
  await act(p, 'pages.list.options', board).click(); await act(p, 'pages.list.delete').click(); await p.getByRole('dialog').or(p.getByRole('alertdialog')).getByRole('button', { name: 'Delete' }).click(); await act(p, 'pages.list.open', board).waitFor({ state: 'detached' }); await act(p, 'pages.list.trash').click(); await act(p, 'pages.list.restore', board).click(); await act(p, 'pages.list.leave-trash').click(); await act(p, 'pages.list.open', board).waitFor()
})
step('who may open a report, and saved reports in folders', 'owner', async (p) => {
  await p.goto(`${d.url}/reports/saved`); await act(p, 'pages.folders.open', folder).click(); await act(p, 'pages.list.open').filter({ hasText: `Pipeline ${T}` }).waitFor(); await act(p, 'pages.folders.all', 'all').click(); await act(p, 'pages.list.search').fill(`Hush ${T}`); await act(p, 'pages.list.options', secret).click(); await act(p, 'pages.list.who').click(); await p.getByText('Has no access. Only the people below do.').waitFor(); if (shots) await p.screenshot({ path: `${shots}/access.png` }); await p.keyboard.press('Escape')
})
step('what somebody else changed waits on a public link', 'owner', async (p, page) => {
  const sum = (x) => ({ query: { source: 'deals', measure: 'sum:value', ...x } }), b = await api(p, 'POST', '/dashboards/build', { name: `Outside ${T}`, visibility: 'main', everyone: 'edit', widgets: [{ type: 'number', title: 'Worth', settings: sum({ filter: { field: 'name', op: 'eq', value: 'nobody' } }) }] })
  const l = await api(p, 'POST', '/share-links', { object_type: 'dashboard', object_id: b.id }), w = (await api(p, 'GET', `/dashboards/${b.id}/definition`)).widgets[0].id, m = await page('member'); await api(m, 'PATCH', `/r/widgets/${w}`, { settings: sum() })
  const v = await p.context().browser().newContext({ viewport: { width: 1000, height: 700 } }), o = await v.newPage(); await o.goto(`${d.url}/s/${l.token}`); await o.getByText('This part isn’t available here').waitFor()
  await p.goto(`${d.url}/dashboards/${b.id}`); await act(p, 'dashboards.share').click(); await act(p, 'dashboards.access.public-links').click(); const note = p.locator('[data-region="dashboards.waiting"]'); await note.getByText('One part waits for you').waitFor(); if (shots) await p.screenshot({ path: `${shots}/waiting.png` })
  await act(p, 'dashboards.waiting.show').click(); await note.waitFor({ state: 'detached' }); await o.reload(); await o.getByText('Worth').first().waitFor(); await o.waitForTimeout(800); is(!(await o.getByText('This part isn’t available here').count()), 'still held back'); if (shots) await o.screenshot({ path: `${shots}/outside.png` }); await v.close(); await api(p, 'DELETE', `/r/dashboards/${b.id}`)
})
step('on a phone', 'owner', async (p) => {
  await p.setViewportSize({ width: 390, height: 844 }); try { await p.goto(`${d.url}/dashboards`); await act(p, 'pages.list.open').first().waitFor(); await fits(p); await open(p); await act(p, 'dashboards.add-widget').click(); await act(p, 'dashboards.add-panel.search').waitFor(); await fits(p); if (shots) await p.screenshot({ path: `${shots}/phone.png` }) } finally { await p.setViewportSize({ width: 1440, height: 900 }) }
})
run()
