// Tabs, pages side by side, and the options on boards, columns and the workspace tree in a real browser. Run it like core.cjs:
//   node apps/web/e2e/panes.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], { ids } = d
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const is = (ok, why) => { if (!ok) throw new Error(why) }
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const until = async (fn, why, ms = 30_000) => { const end = Date.now() + ms; for (;;) { const v = await fn(); if (v) return v; if (Date.now() > end) throw new Error(why); await new Promise((r) => setTimeout(r, 500)) } }
const run = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who, view = { width: 1360, height: 860 }) => {
    const key = `${who}${view.width}`; if (people[key]) return people[key]
    const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: view, storageState: people[`${who}1360`] && await people[`${who}1360`].context().storageState() }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    if (!people[`${who}1360`]) { await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/) }
    return (people[key] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(...[s.who].flat()); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)) }
    if (shots && p) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  await b.close(); process.exit(failed ? 1 : 0)
}
const act = (p, id) => p.locator(`[data-action="${id}"]`), side = (p) => p.locator('[data-region="shell.beside"]'), tabs = (p) => act(p, 'shell.tab.open').count(), flow = {}
const grid = (p) => p.getByRole('treegrid').first(), row = (p, name) => p.locator('[role=row]').filter({ hasText: name }), head = (p, name) => p.locator('[role=columnheader]').filter({ hasText: name }).first()
const columnMenu = async (p, name) => { await head(p, name).hover(); await head(p, name).locator('[data-action="boards.column-header.options"]').click() }
const treeMenu = async (p) => { const r = p.locator(`aside [data-item="${flow.id}"]`); await r.hover(); await r.locator('[data-action="nav.board.options"]').click() }

step('pages open as tabs and an item docks beside the table', 'owner', async (p) => {
  await act(p, 'nav.my-work').click(); await p.waitForURL(/my-work/); await act(p, 'nav.projects').click(); await p.waitForURL(/projects/); await p.locator(`a[data-action="nav.board"][href="/boards/${ids.board}"]`).click(); await grid(p).waitFor(); is(await tabs(p) >= 4, 'a page did not become a tab')
  await act(p, 'boards.table-row.open').first().click({ force: true }); const panel = p.locator('[data-region="boards.item-panel.item"]'); await panel.waitFor()
  await until(async () => { const a = await panel.boundingBox(), g = await grid(p).boundingBox(); return a && g && g.x + g.width <= a.x + 2 }, 'the item covers the table', 5000); await act(p, 'boards.table-row.open').nth(2).click({ force: true }); await p.waitForURL(/item=/); await p.keyboard.press('Escape'); await panel.waitFor({ state: 'detached' })
})
step('a page beside keeps its own address, and both survive a reload', 'owner', async (p) => {
  const board = `/boards/${ids.board}`; await p.locator(`a[data-action="nav.board"][href="${board}"]`).click({ modifiers: ['Shift'] }); await side(p).getByRole('tab').nth(1).click(); await until(() => side(p).getByRole('tab').nth(1).getAttribute('aria-selected').then((v) => v === 'true'), 'the view beside did not change', 5000); is(!/view=/.test(p.url()), 'the page beside changed the address')
  await act(p, 'nav.projects').click({ modifiers: ['Shift'] }); await side(p).last().getByRole('heading', { name: 'Projects' }).waitFor(); const n = [await tabs(p), await side(p).count()]; await p.reload(); await side(p).last().getByRole('heading', { name: 'Projects' }).waitFor(); is(await tabs(p) === n[0] && await side(p).count() === n[1], 'the reload lost a page')
  await side(p).last().locator('[data-action="shell.beside.swap"]').click(); await p.waitForURL(/\/projects/); while (await side(p).count()) { const c = await side(p).count(); await side(p).last().locator('[data-action="shell.beside.close"]').click(); await until(async () => await side(p).count() < c, 'it did not close', 5000) }
})
step('tabs by keyboard and by right click', 'owner', async (p) => {
  await act(p, 'nav.time').click({ button: 'right' }); await act(p, 'link.tab').click(); await p.waitForURL(/\/time/); const n = await tabs(p); await p.keyboard.press('Alt+1'); await p.waitForURL((u) => !u.pathname.startsWith('/time')); await p.keyboard.press('Alt+w'); await until(async () => await tabs(p) === n - 1, 'Alt+W did not close the tab', 5000)
})
step('a new item opens at once', 'owner', async (p) => {
  const w = await api(p, 'GET', '/r/workspaces'); flow.id = (await api(p, 'POST', '/boards', { name: 'Garden plan', workspace_id: w.data[0].id, template: 'project_plan' })).id; await p.goto(`${d.url}/boards/${flow.id}`); await act(p, 'boards.new-item').click(); await p.waitForURL(/item=/); await act(p, 'boards.item-panel.name').fill('Order the seeds'); await p.keyboard.press('Enter'); await grid(p).getByText('Order the seeds').waitFor(); await p.keyboard.press('Escape')
  await row(p, 'Order the seeds').first().hover(); await row(p, 'Order the seeds').first().locator('[data-action="boards.table-row.more"]').click(); await act(p, 'boards.table.open-beside').click(); await side(p).getByText('Order the seeds').first().waitFor(); await side(p).locator('[data-action="shell.beside.close"]').click()
})
step('columns stay in view, fold, and give new items a value', 'owner', async (p) => {
  await columnMenu(p, 'Owner'); await act(p, 'boards.column-header.pin').click(); await grid(p).evaluate((e) => { e.scrollLeft = 500 }); await p.waitForTimeout(300); const g = await grid(p).boundingBox(), h = await head(p, 'Owner').boundingBox(); is(h.x > g.x + 200, 'the kept column scrolled away'); await grid(p).evaluate((e) => { e.scrollLeft = 0 })
  await columnMenu(p, 'Timeline'); await act(p, 'boards.column-header.fold').click(); await act(p, 'boards.column-header.unfold').click(); await head(p, 'Timeline').waitFor()
  await columnMenu(p, 'Status'); await act(p, 'boards.column-header.settings').click(); await p.getByLabel('New items start with').click(); await p.getByRole('option', { name: 'Working on it' }).click(); await act(p, 'boards.column-form.save-column').click(); await p.getByRole('dialog').waitFor({ state: 'hidden' })
  await act(p, 'boards.new-item').click(); await p.waitForURL(/item=/); const it = await api(p, 'GET', `/items/${new URL(p.url()).searchParams.get('item')}`); is(Object.values(it.cells).includes('working_on_it'), 'the new item has no starting value'); await p.keyboard.press('Escape')
})
step('a changed layout becomes a view of its own', 'owner', async (p) => {
  await act(p, 'boards.toolbar.group').click(); await p.getByRole('menuitem', { name: 'Status' }).click(); await p.getByRole('menu').waitFor({ state: 'detached' }); await act(p, 'boards.toolbar.group').click(); await act(p, 'boards.toolbar.hide-empty-groups').click(); await act(p, 'boards.toolbar.save-as-new-view').click(); await p.getByRole('tab', { name: 'Main table copy' }).waitFor()
})
step('a board is renamed, archived and brought back from the sidebar', 'owner', async (p) => {
  await treeMenu(p); await act(p, 'nav.board.rename').click(); await act(p, 'nav.name-dialog.name').fill('Garden and yard'); await act(p, 'nav.name-dialog.save').click(); await p.getByRole('heading', { name: 'Garden and yard' }).waitFor()
  await treeMenu(p); await act(p, 'nav.board.archive').click(); await p.locator(`aside [data-item="${flow.id}"]`).waitFor({ state: 'detached' }); await p.getByRole('button', { name: 'Undo' }).click(); await p.locator(`aside [data-item="${flow.id}"]`).waitFor()
})
step('a plan fits the screen, fills the window and becomes a picture', 'owner', async (p) => {
  await p.goto(`${d.url}/boards/${ids.board}`); await p.getByRole('tab', { name: 'Gantt' }).click(); await act(p, 'boards.gantt.fit').click(); await p.waitForTimeout(500); is(await p.locator('[data-bar]').count() > 3, 'the bars are out of sight')
  await act(p, 'shell.full-page').click(); const box = await p.locator('#board-view').boundingBox(); is(box.x === 0 && box.width === 1360, `not the whole window: ${JSON.stringify(box)}`); is(await p.evaluate(() => !!document.elementFromPoint(20, 400)?.closest('[data-full]')), 'something covers the page'); await act(p, 'boards.toolbar.filter').click(); await p.getByRole('dialog').waitFor(); await p.keyboard.press('Escape'); await p.getByRole('dialog').waitFor({ state: 'detached' }); is(await p.locator('[data-full]').count(), 'closing a menu left the full page'); await p.keyboard.press('Escape'); await until(async () => !await p.locator('[data-full]').count(), 'Escape did not leave the full page', 5000)
  const [file] = await Promise.all([p.waitForEvent('download'), act(p, 'boards.gantt.picture').click()]); flow.png = await file.path(); if (shots) await file.saveAs(`${shots}/plan.png`); is(/plan\.png$/.test(file.suggestedFilename()) && require('node:fs').statSync(flow.png).size > 20_000, 'the picture is empty')
})
step('G and a letter goes there, C creates', 'owner', async (p) => {
  await p.keyboard.press('Escape'); await p.evaluate(() => document.activeElement?.blur()); await p.keyboard.press('g'); await p.keyboard.press('p'); await p.waitForURL(/\/projects/); await p.keyboard.press('g'); await p.keyboard.press('i'); await p.waitForURL(/\/inbox/); await p.keyboard.press('g'); await p.keyboard.press('s'); await p.waitForURL(/\/settings/); await p.keyboard.press('c'); await p.getByRole('dialog').waitFor(); await p.keyboard.press('Escape')
})
step('people without rights see no way to change the tree', 'client', async (p) => { is(!await act(p, 'nav.place.options').count() && !await act(p, 'boards.new-item').count(), 'an outside person can change things') })
step('on a phone the tabs are a list', ['owner', { width: 390, height: 844 }], async (p) => { await p.goto(`${d.url}/boards/${ids.board}`); await act(p, 'shell.tabs.list').click(); await p.getByRole('menu').waitFor(); await fits(p) })

run()
