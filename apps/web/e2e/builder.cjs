// Building reports by click, from the keyboard and on a phone, and laying out the records behind a figure. Run it like core.cjs:
//   node apps/web/e2e/builder.cjs demo.json [screenshot-dir]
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
    // What was clicked, what had the focus and how the export button stood, for when a step fails.
    await p.addInitScript(() => { const l = window.__trail = [], note = (m) => { l.push(`${Math.round(performance.now())} ${m}`); if (l.length > 80) l.shift() }; let was = ''
      for (const e of ['pointerdown', 'click', 'focusin', 'blur']) addEventListener(e, (v) => note(`${e} ${v.target?.dataset?.action ?? v.target?.getAttribute?.('role') ?? v.target?.tagName ?? 'window'}`), true)
      new MutationObserver(() => { const b = document.querySelector('[data-action="export.open"]'), x = b ? `${b.dataset.state}${b.disabled ? ' disabled' : ''}, ${document.querySelectorAll('[role=menu]').length} menus` : 'not there'; if (x !== was) note(`export button ${was = x}`) }).observe(document, { subtree: true, childList: true, attributes: true }) })
    
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/)
    return (people[who] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)); if (p) console.log('      then:', (await p.evaluate(() => window.__trail?.slice(-24).join(' | ')).catch(() => '')) ?? '', await p.evaluate(() => { const f = document.activeElement, b = document.querySelector('[data-action="export.open"]'); return JSON.stringify({ at: location.pathname, focus: f?.dataset?.action ?? f?.tagName, menus: document.querySelectorAll('[role=menu]').length, dialogs: document.querySelectorAll('[role=dialog]').length, exportButton: b && `${b.dataset.state}${b.disabled ? ', disabled' : ''}`, says: [...document.querySelectorAll('[role=alert], [data-sonner-toast], [role=status]')].map((x) => x.textContent?.trim()).filter(Boolean).slice(0, 4) }) }).catch(() => 'no page')) }
    if (shots && p) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  await b.close(); process.exit(failed ? 1 : 0)
}

const T = Date.now().toString(36), act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), made = []
const shot = async (p, name) => { if (shots) await p.screenshot({ path: `${shots}/builder-${name}.png` }) }
/** Presses count as clicks, so the walk can say how many a report takes. */
let clicks = 0; const press = async (l) => { clicks++; await l.first().click() }
const tbl = (p, k) => p.locator(`[data-action="reports.question.table.option"][data-value="${k}"]`)
const start = async (p, table) => { await p.goto(`${d.url}/reports/new`); clicks = 0; await press(tbl(p, table)); await act(p, 'reports.fields.add').first().waitFor() }
const kind = async (p, name) => { await p.waitForFunction((n) => document.querySelector('[data-action="reports.question.kinds"]')?.textContent.startsWith(n), name) }
const chips = (p, well) => p.locator(`[data-region="reports.question.${well}"] [data-action="reports.question.field"]`).evaluateAll((l) => l.map((e) => e.textContent))
const drawn = async (p) => { await p.locator('.recharts-surface').first().waitFor(); is(!(await p.getByText('Nothing to show').count()), 'nothing drawn') }
const save = async (p, name) => { await act(p, 'reports.builder.save-report').click(); await act(p, 'reports.builder.save-dialog.name').fill(name); await act(p, 'reports.builder.save-dialog.save-report-2').click(); await p.waitForURL(/reports\/saved\//); const id = p.url().split('/saved/')[1].split('?')[0]; made.push(id); return id }
const open = async (p) => act(p, 'reports.fields.open-link', 'project_id').click()

step('hours by project take three clicks', 'owner', async (p) => { 
  // The layout somebody chose for a table stays theirs, so an earlier run of this walk, copied into every new report, is taken out first.
  await api(p, 'PUT', '/query/records', { source: 'time_entries', records: null }); await api(p, 'PUT', '/query/records/default', { source: 'time_entries', records: null })
  await start(p, 'time_entries'); await press(act(p, 'reports.fields.add', 'project_id')); await press(act(p, 'reports.fields.add', 'minutes')); await drawn(p); await kind(p, 'Bar chart'); is(clicks === 3, `${clicks} clicks`); is((await chips(p, 'show')).join() === 'Total Minutes', (await chips(p, 'show')).join()); await shot(p, 'hours'); await fits(p) })
step('money by month and client takes four', 'owner', async (p) => { await start(p, 'documents'); await press(act(p, 'reports.fields.add', 'total')); await press(act(p, 'reports.fields.add', 'issue_date')); await press(act(p, 'reports.fields.add', 'company_id')); await kind(p, 'Stacked bars'); await drawn(p); is(clicks === 4, `${clicks} clicks`); await shot(p, 'money') })
step('a list of projects with the owner of their client takes five', 'owner', async (p) => { await start(p, 'projects'); await press(act(p, 'reports.fields.add', 'name')); await press(act(p, 'reports.fields.add', 'company_id')); await press(act(p, 'reports.fields.open-link', 'company_id')); await press(act(p, 'reports.fields.add', 'company_id.owner_id')); await kind(p, 'Summary table'); is(clicks === 5, `${clicks} clicks`); await p.locator('tbody tr').nth(1).waitFor(); await p.waitForFunction(() => document.querySelectorAll('thead th').length === 3); await shot(p, 'list') })
step('several figures stand side by side, and what does not suit says why', 'owner', async (p) => {
  await start(p, 'time_entries'); await act(p, 'reports.fields.add', 'date').click(); await act(p, 'reports.fields.add', 'minutes').click(); await act(p, 'reports.fields.add-count').click(); await kind(p, 'Line chart'); await drawn(p); await shot(p, 'two-figures')
  await act(p, 'reports.question.kinds').click(); is(/one figure only/.test(await act(p, 'reports.question.kind', 'pie').innerText()), 'no reason for the pie'); is(await act(p, 'reports.question.kind', 'pie').isDisabled(), 'the pie can be picked'); await shot(p, 'kinds'); await act(p, 'reports.question.kind', 'grouped_bar').click(); await kind(p, 'Bars side by side')
  await act(p, 'reports.question.remove', 'count').click(); await kind(p, 'Line chart'); await act(p, 'charts.undo').click(); await kind(p, 'Bars side by side'); is((await chips(p, 'show')).length === 2, 'undo took too much')
})
step('names, average and order from the menu of a field', 'owner', async (p) => {
  await start(p, 'time_entries'); await act(p, 'reports.fields.add', 'project_id').click(); await act(p, 'reports.fields.add', 'minutes').click(); await act(p, 'reports.question.field', 'minutes').click(); await act(p, 'reports.question.worked-out-as', 'avg').click(); await act(p, 'reports.question.name').fill('Usual length'); await shot(p, 'menu'); await act(p, 'reports.question.sort-up').click(); await p.keyboard.press('Escape'); is((await chips(p, 'show'))[0] === 'Usual length', 'no name'); await drawn(p); await p.locator('th', { hasText: 'Usual length' }).first().waitFor()
})
step('a filter with brackets, by click and by letters', 'owner', async (p) => {
  await start(p, 'projects'); await act(p, 'reports.fields.add', 'status').click(); await act(p, 'reports.builder.settings').click(); const side = p.locator('aside[aria-label="Edit report"]')
  for (let i = 0; i < 3; i++) { await side.locator('[data-action="filter-builder.add-condition"]').first().click(); await side.locator('[data-action="filter-builder.comparison"]').nth(i).click(); await p.getByRole('option', { name: i ? 'is not empty' : 'contains', exact: true }).click(); if (!i) await side.locator('[data-action="filter-builder.value-input.value-6"]').fill('a') }
  await side.locator('[data-action="filter-builder.into-brackets"]').last().click(); await side.locator('[data-action="filter-builder.write-order"]').click(); const o = side.locator('[data-action="filter-builder.order"]'); is((await o.inputValue()) === 'A and (B or C)', await o.inputValue()); await o.fill('(A and B) or'); await side.getByRole('alert').waitFor(); await o.fill('(A and B) or C'); is(!(await side.getByRole('alert').count()), 'still wrong'); await shot(p, 'filter')
})
step('built from the keyboard alone', 'owner', async (p) => {
  await p.goto(`${d.url}/reports/new`); const go = async (l) => { await l.first().focus(); await p.keyboard.press('Enter') }; await go(tbl(p, 'time_entries')); await go(act(p, 'reports.fields.add', 'project_id')); await go(act(p, 'reports.fields.add', 'minutes')); await drawn(p)
  await act(p, 'reports.fields.add', 'billable').focus(); await p.keyboard.press('Space'); await p.waitForTimeout(150); for (let i = 0; i < 6; i++) { await p.keyboard.press('ArrowDown'); await p.waitForTimeout(80) } await p.keyboard.press('Space'); await p.waitForTimeout(200); is((await chips(p, 'group')).length === 2, `group has ${await chips(p, 'group')}, show has ${await chips(p, 'show')}`)
})
step('dragged with the mouse', 'owner', async (p) => {
  await start(p, 'time_entries'); const to = async (l, well) => { const a = await l.boundingBox(), b = await p.locator(`[data-region="reports.question.${well}"]`).boundingBox(); await p.mouse.move(a.x + 20, a.y + 10); await p.mouse.down(); await p.mouse.move(a.x + 60, a.y + 20, { steps: 4 }); await p.mouse.move(b.x + b.width - 30, b.y + b.height - 12, { steps: 8 }); await p.mouse.up() }
  const still = async () => { let was = '', now = ''; do { was = now; await p.waitForTimeout(200); now = JSON.stringify([await p.locator('[data-region="reports.question.group"]').boundingBox(), await act(p, 'reports.fields.add', 'minutes').boundingBox()]) } while (was !== now) } // the page moves while the report is drawn
  await still(); await to(act(p, 'reports.fields.add', 'user_id'), 'group'); await still(); await to(act(p, 'reports.fields.add', 'minutes'), 'show'); await drawn(p); is((await chips(p, 'group')).length === 1 && (await chips(p, 'show')).length === 1, 'not dropped')
})
step('saved, reopened and copied', 'owner', async (p) => { await start(p, 'time_entries'); await open(p); await act(p, 'reports.fields.add', 'project_id.company_id').click(); await act(p, 'reports.fields.add', 'minutes').click(); await act(p, 'reports.fields.add-count').click(); await drawn(p); await save(p, `Hours per client ${T}`); await drawn(p); await act(p, 'reports.builder.duplicate').click(); await p.getByRole('heading', { name: `Hours per client ${T} copy` }).waitFor(); made.push(p.url().split('/saved/')[1].split('?')[0]); await shot(p, 'saved') })
step('the records behind a bar keep their layout', 'owner', async (p) => {
  await p.goto(`${d.url}/reports/saved/${made[0]}`); await drawn(p); await act(p, 'charts.table.open', 'value').first().click(); const box = p.locator('[data-region="dashboards.drill.open-title"]'); await box.locator('tbody tr').first().waitFor(); is(/Total/.test(await box.innerText()), 'the figure behind a total is another one')
  await act(p, 'reports.drill.columns').click(); await act(p, 'reports.fields.add', 'billable').click(); await p.keyboard.press('Escape'); await box.locator('th[data-item="billable"]').waitFor(); const sort = act(p, 'reports.drill.sort', 'date'); for (const way of ['ascending', 'descending', null]) { await sort.click(); const now = () => box.locator('th[data-item="date"]').getAttribute('aria-sort'); for (let i = 0; i < 20 && (await now()) !== way; i++) await p.waitForTimeout(150); is((await now()) === way, `sorted not ${way}`) }
  await sort.click(); await box.locator('th[data-item="billable"]').hover(); await act(p, 'reports.drill.column-menu', 'billable').click(); const order = () => box.locator('thead th').evaluateAll((l) => l.map((x) => x.dataset.item)), before = (await order()).indexOf('billable'); await act(p, 'reports.drill.column-left').click(); await p.keyboard.press('Escape'); for (let i = 0; i < 20 && (await order()).indexOf('billable') === before; i++) await p.waitForTimeout(150); const was = await order(); is(was.indexOf('billable') === before - 1, 'the column stayed'); await act(p, 'reports.drill.save-layout').click(); await p.waitForTimeout(700); await shot(p, 'records')
  await p.reload(); await drawn(p); await act(p, 'charts.table.open', 'value').first().click(); await box.locator('th[data-item="billable"]').waitFor(); is((await order()).join() === was.join(), `${await order()} is not ${was}`)
})
step('one dashboard filter reaches every table through its links, and says where it can’t', 'owner', async (p) => {
  const projects = (await api(p, 'GET', '/r/projects?limit=5')).data, one = projects.find((x) => x.company_id); for (const x of projects) await api(p, 'POST', '/r/risks', { project_id: x.id, title: `Late ${T}` })
  const b = await api(p, 'POST', '/dashboards/build', { name: `Linked ${T}`, filters: [{ key: 'period', kind: 'period', label: 'Period' }], widgets: [{ type: 'number', title: 'Risks', settings: { query: { source: 'risks', measure: 'count' } } }, { type: 'number', title: 'Teams', settings: { query: { source: 'teams', measure: 'count' } } }] })
  await p.goto(`${d.url}/dashboards/${b.id}`); await act(p, 'dashboards.dashboard-options').click(); await act(p, 'dashboards.set-up-filters').click(); await act(p, 'dashboards.filter-setup.add').click(); await act(p, 'dashboards.filter-setup.add-clients').click()
  const list = p.locator('section[aria-label="Widgets it filters"]'); await list.getByText('Project › Company').waitFor(); await list.getByText('Teams has no record of this kind to go by').waitFor(); await p.waitForTimeout(400); await shot(p, 'filters'); await act(p, 'dashboards.filter-setup.save').click(); await act(p, 'dashboards.filter-setup.save').waitFor({ state: 'detached' })
  const seen = await api(p, 'POST', `/dashboards/${b.id}/figures`, { filters: { more: { client: [one.company_id] } } }); is(JSON.stringify(seen).includes('project_id.company_id'), 'the filter went nowhere'); await phone(p, async () => { await p.reload(); await p.waitForLoadState('networkidle'); await fits(p) }); await api(p, 'DELETE', `/r/dashboards/${b.id}`)
})
const phone = async (p, fn) => { await p.setViewportSize({ width: 390, height: 844 }); try { await fn() } finally { await p.setViewportSize({ width: 1360, height: 860 }) } }
step('on a phone', 'owner', async (p) => phone(p, async () => { await start(p, 'time_entries'); await press(act(p, 'reports.fields.add', 'project_id')); await press(act(p, 'reports.fields.add', 'minutes')); await shot(p, 'phone-fields'); await act(p, 'reports.builder.see-report').click(); await drawn(p); await fits(p); await p.waitForTimeout(500); await shot(p, 'phone') }))
step('in the dark', 'owner', async (p) => { await p.emulateMedia({ colorScheme: 'dark' }); await start(p, 'time_entries'); await act(p, 'reports.fields.add', 'date').click(); await act(p, 'reports.fields.add', 'minutes').click(); await act(p, 'reports.fields.add', 'project_id').click(); await drawn(p); await act(p, 'reports.builder.settings').click(); await shot(p, 'dark'); await p.emulateMedia({ colorScheme: 'light' }) })
step('tidied up', 'owner', async (p) => { for (const id of made) await api(p, 'DELETE', `/r/saved_reports/${id}`) })
void run()
