// Charts: suggestions, looks, column names, exports, every kind of chart, findings and dashboard settings. Run it like core.cjs:
//   node apps/web/e2e/charts.cjs demo.json [screenshot-dir]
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
    const c = await b.newContext({ viewport: { width: 1360, height: 860 }, acceptDownloads: true }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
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

const T = Date.now().toString(36), q = (source, measure, group_by, x = {}) => ({ query: { source, measure, group_by }, ...x }); let board, saved, at = 0
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), chart = (p, title) => p.locator(`section[aria-label="${title}"]`)
const phone = async (p, fn) => { await p.setViewportSize({ width: 390, height: 844 }); try { await fn() } finally { if (shots) await p.screenshot({ path: `${shots}/phone-${++at}.png` }); await p.setViewportSize({ width: 1360, height: 860 }) } }
const open = async (p, id) => { await p.goto(`${d.url}/dashboards/${id ?? board}`); await p.waitForLoadState('networkidle') }
const tile = async (p, title, entry) => { await chart(p, title).hover(); await chart(p, title).locator('[data-action="dashboards.tile.options-for"]').click(); await act(p, entry).click() }
const fills = (p, box) => box.locator('svg path[fill^="#"], svg .recharts-rectangle[fill^="#"]').evaluateAll((l) => l.map((e) => e.getAttribute('fill')))
const names = async (p, box) => is(!(await box.locator('button, input, select, a[href], [role=combobox]').evaluateAll((l) => l.filter((e) => e.offsetParent && !(e.getAttribute('aria-label') || e.getAttribute('title') || e.textContent.trim() || e.closest('label')?.textContent.trim() || e.labels?.length)).map((e) => e.outerHTML.slice(0, 120)))).length, 'a control has no name')

step('a new report starts with charts that suit the data', 'owner', async (p) => {
  await p.goto(`${d.url}/reports/new`); await p.getByRole('heading', { name: 'What do you want to know?' }).waitFor(); await act(p, 'source-picker.data-source').first().click(); await p.getByRole('option', { name: /^Time entries|^Time$/ }).first().click().catch(async () => { await p.keyboard.type('time'); await p.keyboard.press('Enter') })
  const offered = act(p, 'charts.suggest.pick'); await offered.nth(3).waitFor(); is((await p.locator('[data-region="charts.suggest"] li p').allInnerTexts()).length >= 12, 'a suggestion has no reason'); if (shots) { await p.waitForLoadState('networkidle'); await p.screenshot({ path: `${shots}/offers.png` }) }
  await act(p, 'charts.suggest.pick').first().waitFor(); const titles = (await p.locator('[data-region="charts.suggest"] li p').allInnerTexts()).join(' '); is(/Total time/.test(titles) && !/Total bill rate/.test(titles), 'it adds up rates')
  await p.locator('[data-region="charts.suggest"] button[data-item="bar"], [data-region="charts.suggest"] button[data-item="hbar"]').first().click(); await p.getByRole('tab', { name: 'Look' }).waitFor(); await names(p, p.locator('main').first())
  await act(p, 'reports.builder.suggest').click(); await act(p, 'charts.suggest.poor').click(); is(/\w/.test(await act(p, 'charts.suggest.anyway').first().locator('..').innerText()), 'no reason for a poor fit'); if (shots) await p.screenshot({ path: `${shots}/dialog.png` }); await p.keyboard.press('Escape')
})
step('the look of a report: palette, one bar, title, labels, undo', 'owner', async (p) => {
  await p.getByRole('tab', { name: 'Look' }).click(); const pic = p.locator('main figure').first(); await pic.locator('svg').first().waitFor()
  await act(p, 'charts.look.palette', 'vivid').scrollIntoViewIfNeeded(); await act(p, 'charts.look.palette', 'vivid').click(); await act(p, 'charts.look.color-by').click(); await p.getByRole('option', { name: 'A colour each' }).click(); await p.waitForTimeout(300); is(new Set(await fills(p, pic)).size > 1, 'the bars did not get a colour each')
  const one = p.locator('[data-region="charts.look"] ul [data-action="charts.color.open"]').first(); await one.click(); await act(p, 'charts.color.code').fill('#123456'); await p.keyboard.press('Escape'); await p.waitForTimeout(300); is((await fills(p, pic)).includes('#123456'), 'the picked colour is not on its bar')
  await act(p, 'charts.undo').first().click(); await p.waitForTimeout(300); is(!(await fills(p, pic)).includes('#123456'), 'undo did nothing'); await act(p, 'charts.redo').first().click(); await p.waitForTimeout(300); is((await fills(p, pic)).includes('#123456'), 'redo did nothing')
  await act(p, 'charts.look.part', 'titles').click(); await act(p, 'charts.look.title').fill(`Our hours ${T}`); await act(p, 'charts.look.note').fill('Counted from time entries'); await act(p, 'charts.look.align', 'center').click(); await p.locator('main').getByText(`Our hours ${T}`).first().waitFor()
  await act(p, 'charts.look.part', 'labels').click(); await act(p, 'charts.look.labels').click(); await p.getByRole('option', { name: 'None' }).click().catch(() => p.keyboard.press('Escape')); await p.waitForTimeout(300)
})
step('a column is renamed in the report and the field keeps its name', 'owner', async (p) => {
  const fig = p.locator('section[aria-label="Figures"]'); await fig.locator('[data-action="charts.table.column"]').first().click(); await act(p, 'charts.table.rename').fill('Colleague'); await act(p, 'charts.table.align', 'right').click(); await p.keyboard.press('Escape'); await fig.getByRole('columnheader', { name: /Colleague/ }).waitFor()
  await act(p, 'reports.builder.save-report').click(); await act(p, 'reports.builder.save-dialog.name').fill(`Hours ${T}`); await act(p, 'reports.builder.save-dialog.save-report').or(act(p, 'reports.builder.save-dialog.save-report-2')).last().click(); await p.waitForURL(/reports\/saved\//); saved = p.url().split('/').pop()
  const r = await api(p, 'GET', `/r/saved_reports/${saved}`); is(r.settings.look.columns.some((c) => c.label === 'Colleague') && Object.values(r.settings.look.values).includes('#123456'), 'the look was not saved'); await p.reload(); await p.locator('section[aria-label="Figures"]').getByRole('columnheader', { name: /Colleague/ }).waitFor()
  is(!JSON.stringify(await api(p, 'POST', '/query', r.settings.query)).includes('Colleague'), 'the real field was renamed')
})
step('the report as a drawing, a picture and a table', 'owner', async (p) => {
  for (const [entry, end] of [['export.svg', '.svg'], ['export.png', '.png'], ['export.csv', '.csv'], ['export.pdf', '.pdf'], ['export.excel', '.xlsx']]) { await act(p, 'export.open').click(); const [f] = await Promise.all([p.waitForEvent('download'), act(p, entry).click()]); is(f.suggestedFilename().endsWith(end), f.suggestedFilename()); const data = require('node:fs').readFileSync(await f.path()); is(data.length > 20, `an empty ${end}`); if (end === '.svg') is(/<svg/.test(data) && /rgb\(18, ?52, ?86\)|#123456/.test(data) && data.includes(`Our hours ${T}`), 'the drawing misses the title or the colours'); if (shots) await f.saveAs(`${shots}/export${end}`) }
})
step('a menu opened again right after a quick choice stays open', 'owner', async (p) => {
  await p.route('**/api/v1/exports', (r) => r.fulfill({ status: 200, body: 'x', headers: { 'content-disposition': "attachment; filename*=UTF-8''a.csv" } }))
  await p.goto(`${d.url}/reports/saved/${saved}`); const b = act(p, 'export.open'); await b.click(); const at = await b.boundingBox(), item = await act(p, 'export.csv').boundingBox(), press = (r) => p.mouse.click(r.x + r.width / 2, r.y + r.height / 2); await p.keyboard.press('Escape'); await p.waitForTimeout(200)
  for (let i = 0; i < 10; i++) { await press(at); await p.locator('[role=menu]').waitFor({ state: 'attached' }); await press(item); await p.waitForFunction(() => !document.querySelector('[data-action="export.open"]').disabled); await press(at); await p.waitForTimeout(250); is(await p.locator('[role=menu][data-state=open]').count(), 'the menu closed itself'); await p.keyboard.press('Escape'); await p.waitForTimeout(200) }
  await p.unroute('**/api/v1/exports')
})
step('every kind of chart draws on a dashboard', 'owner', async (p) => {
  const te = 'time_entries', S = 'sum:minutes', W = (type, settings, w = 4, h = 3) => ({ type, title: `C ${type}`, settings, w, h })
  board = (await api(p, 'POST', '/dashboards/build', { name: `Charts ${T}`, widgets: [W('bar', q(te, S, ['user_id'])), W('hbar', q('deals', 'sum:value', ['company_id'])), W('stacked_bar', q(te, S, ['date:month', 'project_id'])), W('grouped_bar', q(te, S, ['date:month', 'user_id'])), W('share_bar', q(te, S, ['user_id', 'project_id'])), W('line', q(te, S, ['date:week'], { lines: [{ of: 'average' }] })), W('area', q(te, S, ['date:week'])), W('combo', q(te, S, ['project_id'], { second: { measure: 'count' } })), W('donut', q(te, S, ['project_id'])), W('pie', q('tasks', 'count', ['status'])), W('funnel', q('deals', 'count', ['stage_id'])), W('bullet', q(te, S, ['user_id'], { target: 3000 })), W('scatter', q(te, S, ['project_id'], { second: { measure: 'count' } })), W('heatmap', q(te, S, ['user_id', 'project_id'])), W('waterfall', q('deals', 'sum:value', ['company_id'])), W('treemap', q('deals', 'sum:value', ['company_id'])), W('sankey', q(te, S, ['user_id', 'project_id'])), W('histogram', q(te, 'median:minutes', [])), W('box', q(te, 'median:minutes', ['user_id'])), W('change', q(te, S, ['project_id'])), W('multiples', q(te, S, ['date:week', 'user_id'])), W('pivot', q(te, S, ['project_id', 'date:month'])), W('table', q(te, S, ['project_id', 'user_id'])), W('calendar_heat', q(te, S, ['date:day'])), W('gauge', q('deals', 'sum:value', [], { target: 100000 })), W('number', q(te, S, [], { trend: true }))] })).id
  await open(p); const n = await p.locator('section[aria-label^="C "]').count(); is(n === 26, `${n} charts`); const bad = p.locator('section[aria-label^="C "]').filter({ hasText: /couldn.t|went wrong|not available/i }); is(!(await bad.count()), 'a chart failed'); await fits(p)
})
step('the same chart as a table, and the records behind a bar', 'owner', async (p) => {
  await tile(p, 'C bar', 'dashboards.tile.as-table'); await chart(p, 'C bar').getByRole('table').first().waitFor(); await tile(p, 'C bar', 'dashboards.tile.as-table'); await chart(p, 'C bar').locator('figure svg').first().waitFor()
  await chart(p, 'C bar').locator('.recharts-bar-rectangle path').first().click(); await p.getByRole('menuitem').first().waitFor(); await p.keyboard.press('Escape'); await p.getByRole('menuitem').first().waitFor({ state: 'hidden' }); await p.mouse.move(700, 100)
  await chart(p, 'C bar').locator('.recharts-surface').first().focus(); await p.waitForTimeout(200); await p.keyboard.press('ArrowRight'); await p.waitForTimeout(200); await p.keyboard.press('ArrowRight'); await chart(p, 'C bar').locator('.recharts-tooltip-wrapper').getByText(/\d/).first().waitFor(); await p.keyboard.press('Enter'); await p.getByRole('menuitem').first().waitFor(); await p.keyboard.press('Escape'); await p.getByRole('menuitem').first().waitFor({ state: 'hidden' })
  // At the last bar the keys still show it again after its box was hidden.
  for (const k of ['ArrowRight', 'ArrowRight', 'ArrowLeft', 'ArrowLeft']) { await p.mouse.move(700, 100); await p.mouse.move(5, 5); await chart(p, 'C bar').locator('.recharts-surface').first().focus(); await p.keyboard.press(k); await chart(p, 'C bar').locator('.recharts-tooltip-wrapper').getByText(/\d/).first().waitFor() }
})
step('a legend entry hides its part and the others keep their colour', 'owner', async (p) => {
  const c = chart(p, 'C grouped_bar'), keys = c.locator('[data-action="charts.legend.toggle"]'); await keys.first().waitFor(); if (await keys.count() < 2) return
  const colour = () => keys.nth(1).locator('span').first().evaluate((e) => e.style.background), was = await colour(); await keys.first().click(); is(await keys.first().getAttribute('aria-pressed') === 'false' && await colour() === was, 'the colours moved'); await keys.first().click()
})
step('colours stay with their client when a filter changes', 'owner', async (p) => {
  const c = chart(p, 'C donut'), of = async () => Object.fromEntries(await c.locator('[data-legend] li').evaluateAll((l) => l.map((e) => [e.dataset.item, e.querySelector('span')?.style.background]))), was = await of()
  await act(p, 'dashboards.filters.period').click(); await p.getByRole('option').nth(4).click(); await p.waitForLoadState('networkidle'); await p.waitForTimeout(400); const now = await of(); for (const k of Object.keys(now)) if (k !== 'Other' && was[k]) is(now[k] === was[k], `${k} changed its colour`)
})
step('what stands out, with the records', 'owner', async (p) => {
  await open(p); await tile(p, 'C bar', 'dashboards.tile.findings'); const f = p.getByRole('dialog'); await f.waitFor(); await p.waitForLoadState('networkidle'); await p.waitForTimeout(400); if (shots) await p.screenshot({ path: `${shots}/findings.png` }); is(!/because|caused|due to/i.test(await f.innerText()), 'a finding claims a cause'); if (await act(p, 'charts.findings.records').count()) { await act(p, 'charts.findings.records').first().click(); await p.waitForTimeout(500) } await p.keyboard.press('Escape')
})
step('the settings of a dashboard: tried live, dropped, saved, reset', 'owner', async (p) => {
  await open(p); const c = chart(p, 'C bar'), was = (await fills(p, c))[0], go = async () => { await act(p, 'dashboards.dashboard-options').click(); await act(p, 'dashboards.settings').click(); await act(p, 'dashboards.settings.save').waitFor() }
  await go(); await names(p, p.getByRole('dialog')); await act(p, 'dashboards.settings.palette', 'earth').click(); await p.waitForTimeout(400); const tried = (await fills(p, c))[0]; is(tried !== was, 'no live preview'); if (shots) await p.screenshot({ path: `${shots}/settings.png` }); await act(p, 'dashboards.settings.cancel').click(); await p.waitForTimeout(400); is((await fills(p, c))[0] === was, 'cancel kept it')
  await go(); await act(p, 'dashboards.settings.palette', 'earth').click(); await act(p, 'dashboards.settings.density').click(); await p.getByRole('option', { name: 'Tight' }).click(); await act(p, 'dashboards.settings.save').click(); await p.waitForTimeout(800); await p.reload(); await p.waitForLoadState('networkidle'); is((await fills(p, c))[0] === tried, 'it was not saved')
})
step('someone who may only look sees the same palette', 'consultant', async (p) => { await open(p); const seen = await fills(p, chart(p, 'C hbar')), ours = (await api(p, 'GET', `/r/dashboards/${board}`)).settings.look; is(ours.palette === 'earth', 'the settings did not arrive'); is(!seen.length || seen[0] === '#7c4a03' || seen.every((c) => c === seen[0]), 'other colours') })
step('the charts fit a phone, in the dark', 'owner', async (p) => phone(p, async () => { await p.emulateMedia({ colorScheme: 'dark' }); for (const u of [`/dashboards/${board}`, `/reports/saved/${saved}`, '/reports/new']) { await p.goto(d.url + u); await p.waitForLoadState('networkidle'); await p.waitForTimeout(300); await fits(p); is(await p.evaluate(() => [...document.querySelectorAll('main section, main figure')].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)), `a chart is cut off on ${u}`); if (shots) await p.screenshot({ path: `${shots}/phone${u.replace(/\W+/g, '-').slice(0, 16)}.png` }) } }))
step('tidied up', 'owner', async (p) => { await p.emulateMedia({ colorScheme: 'light' }); await api(p, 'DELETE', `/r/dashboards/${board}`); await api(p, 'DELETE', `/r/saved_reports/${saved}`) })
void run()
