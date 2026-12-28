// Changing values where a report shows them: one by one, by keyboard, pasted, filled down, many at once, taken back; and who may not. Run it like core.cjs:
//   node apps/web/e2e/values.cjs demo.json [screenshot-dir]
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
const T = Date.now().toString(36); let ids, near, rid, shut, board
const row = (p, name) => p.locator('tr[data-line]', { hasText: name }).first(), cell = (p, id, k) => p.locator(`tr[data-line="${id}"] [data-cell="${k}"]`)
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), box = (p) => p.locator('[data-region="reports.changeable"]').first()
const deal = (p, i) => api(p, 'GET', `/r/deals/${ids[i]}`), saved = async (p, i, f, v) => { for (let n = 0; n < 40; n++) { if (String((await deal(p, i))[f]) === String(v)) return; await p.waitForTimeout(100) } throw new Error(`${f} is ${(await deal(p, i))[f]}, not ${v}`) }
const open = async (p, id = rid) => { await p.goto(`${d.url}/reports/saved/${id}`); await p.locator('tr[data-line]').first().waitFor() }

step('a report with deals', 'owner', async (p) => {
  near = (await api(p, 'POST', '/r/companies', { name: `Harbour ${T}`, industry: 'Ships' })).id; const other = (await api(p, 'POST', '/r/companies', { name: `Hills ${T}` })).id; ids = []
  for (const [n, v, c] of [['Ash', 100, near], ['Birch', 200, near], ['Cedar', 300, other], ['Dogwood', 400, other]]) ids.push((await api(p, 'POST', '/r/deals', { name: `${n} ${T}`, value: v, company_id: c, source: `S${T}` })).id)
  const query = { source: 'deals', measures: [{ field: 'name' }, { field: 'value' }, { field: 'expected_close' }, { field: 'owner_id' }, { field: 'company_id.industry' }, { field: 'weighted_value' }].slice(0, 5), filter: { field: 'source', op: 'eq', value: `S${T}` }, sort: 'name' }
  rid = (await api(p, 'POST', '/saved_reports', { name: `Lines ${T}`, type: 'table', visibility: 'main', settings: { query, change: { on: true } } })).id; shut = (await api(p, 'POST', '/saved_reports', { name: `Closed ${T}`, type: 'table', visibility: 'main', settings: { query, change: { on: false } } })).id
  const b = await api(p, 'POST', '/dashboards/build', { name: `Wall ${T}`, visibility: 'main', everyone: 'view', widgets: [{ type: 'table', title: 'Lines', w: 12, h: 6, settings: { query, change: { on: true, fields: ['value'] } } }, { type: 'number', title: 'Sum', w: 4, h: 2, settings: { query: { source: 'deals', measure: { agg: 'sum', field: 'value' }, filter: query.filter }, change: { on: true } } }] }); board = b.id
})
step('the pencil shows near a line and a click changes a value', 'owner', async (p) => {
  await open(p); await row(p, `Ash ${T}`).hover(); const c = cell(p, ids[0], 'value'); await c.click(); const i = act(p, 'reports.change.value'); await i.waitFor(); is(await i.inputValue() !== '', 'the value is there to change'); await i.fill('150'); await i.press('Enter'); await saved(p, 0, 'value', 150)
  await p.waitForFunction((x) => document.activeElement?.dataset.cell === 'value' && document.activeElement.closest('tr').dataset.line === x, ids[1])
})
step('the name still opens the record', 'owner', async (p) => { const l = row(p, `Ash ${T}`).locator('a').first(); is(await l.count() === 1, 'a link'); is((await l.getAttribute('href')).includes(ids[0]), 'to the deal') })
step('typing on a cell, moving with keys and undo', 'owner', async (p) => {
  await cell(p, ids[1], 'value').focus(); await p.keyboard.type('250'); await p.keyboard.press('Tab'); await saved(p, 1, 'value', 250); await p.waitForFunction(() => document.activeElement?.dataset.cell === 'expected_close')
  await p.keyboard.press('ArrowLeft'); await p.waitForFunction(() => document.activeElement?.dataset.cell === 'value'); await p.keyboard.type('999'); await p.keyboard.press('Escape'); await p.waitForTimeout(300); await saved(p, 1, 'value', 250)
  await cell(p, ids[1], 'value').focus(); await p.keyboard.press('Control+z'); await saved(p, 1, 'value', 200); await act(p, 'reports.change.redo').click(); await saved(p, 1, 'value', 250)
})
step('a linked field says which record it changes, and all its lines follow', 'owner', async (p) => {
  await cell(p, ids[0], 'company_id.industry').click(); const b = p.locator('[data-region="reports.change"]'); await b.waitFor(); await b.getByText(`Harbour ${T}`).waitFor(); is(/2 lines/.test(await b.innerText()), await b.innerText()); await act(p, 'reports.change.value').fill('Boats'); await act(p, 'reports.change.value').press('Enter')
  await p.waitForFunction((l) => l.every((i) => document.querySelector(`tr[data-line="${i}"] [data-cell="company_id.industry"]`)?.textContent === 'Boats'), ids.slice(0, 2)); let at; for (let i = 0; i < 40 && (at = (await api(p, 'GET', `/r/companies/${near}`)).industry) !== 'Boats'; i++) await p.waitForTimeout(100); is(at === 'Boats', `the client says ${at}`)
})
step('a person is picked', 'owner', async (p) => { const m = await api(p, 'GET', '/org/members'), one = m.find((x) => x.active); await cell(p, ids[2], 'owner_id').click(); await p.locator(`[data-value="${one.user_id}"]`).click(); await saved(p, 2, 'owner_id', one.user_id) })
step('a block is pasted and a value filled down', 'owner', async (p) => {
  await p.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin: d.url }); await p.evaluate(() => navigator.clipboard.writeText('11\t2026-05-01\n12\t2026-05-02')); await cell(p, ids[0], 'value').focus(); await p.keyboard.press('Control+v'); await saved(p, 0, 'value', 11); await saved(p, 1, 'value', 12); await saved(p, 1, 'expected_close', '2026-05-02')
  await cell(p, ids[0], 'value').focus(); for (let i = 0; i < 3; i++) await p.keyboard.press('Shift+ArrowDown'); await act(p, 'reports.change.fill-down').click(); for (const i of [1, 2, 3]) await saved(p, i, 'value', 11); await act(p, 'reports.change.undo').click(); await saved(p, 3, 'value', 400)
})
step('several ticked lines at once, after saying how many', 'owner', async (p) => {
  await row(p, `Ash ${T}`).hover(); await act(p, 'reports.change.tick', ids[0]).click(); await act(p, 'reports.change.tick-all').click(); await act(p, 'reports.change.many').click(); await act(p, 'reports.change.field').click(); await p.locator('[data-value="value"]').click(); await act(p, 'reports.change.value').fill('77'); await act(p, 'reports.change.value').press('Enter')
  const b = act(p, 'reports.change.many-save'); await p.getByRole('dialog').getByText('4 records change').waitFor(); await b.click(); for (const i of [0, 1, 2, 3]) await saved(p, i, 'value', 77)
})
step('two people at once: both values, and a choice', 'owner', async (p) => {
  await open(p); await cell(p, ids[0], 'value').click(); await act(p, 'reports.change.value').waitFor(); await api(p, 'PATCH', `/r/deals/${ids[0]}`, { value: 5 }); await act(p, 'reports.change.value').fill('6'); await act(p, 'reports.change.value').press('Enter')
  const c = p.locator('[data-region="reports.change.clash"]'); await c.waitFor(); is((await deal(p, 0)).value == 5, 'nothing is overwritten'); await act(p, 'reports.change.use-mine').click(); await saved(p, 0, 'value', 6)
})
step('a report that is closed looks as it always did', 'owner', async (p) => { await p.goto(`${d.url}/reports/saved/${shut}`); await p.getByText(`Ash ${T}`).first().waitFor(); is(await p.locator('[data-cell]').count() === 0, 'nothing to change') })
step('on a dashboard only the chosen field, and the number follows', 'owner', async (p) => {
  await p.goto(`${d.url}/dashboards/${board}`); await cell(p, ids[0], 'value').waitFor(); is(await cell(p, ids[0], 'expected_close').count() === 0, 'only the value'); const sum = p.locator('section[aria-label="Sum"]'), before = await sum.innerText(); await cell(p, ids[0], 'value').click(); await act(p, 'reports.change.value').fill('1006'); await act(p, 'reports.change.value').press('Enter'); await saved(p, 0, 'value', 1006); for (let i = 0; i < 40 && (await sum.innerText()) === before; i++) await p.waitForTimeout(100); is((await sum.innerText()) !== before, 'the number follows')
})
step('in the records behind a figure', 'owner', async (p) => {
  await p.locator('section[aria-label="Sum"]').locator('button').filter({ hasText: /\d/ }).first().click(); const c = p.getByRole('dialog').locator(`tr[data-line="${ids[1]}"] [data-cell="value"]`); await c.waitFor(); await c.click(); await act(p, 'reports.change.value').fill('55'); await act(p, 'reports.change.value').press('Enter'); await saved(p, 1, 'value', 55); await p.keyboard.press('Escape')
})
step('a line that no longer fits the filter stays, marked', 'owner', async (p) => {
  const id = (await api(p, 'POST', '/saved_reports', { name: `Small ${T}`, type: 'table', visibility: 'private', settings: { query: { source: 'deals', measures: [{ field: 'name' }, { field: 'value' }], filter: { and: [{ field: 'source', op: 'eq', value: `S${T}` }, { field: 'value', op: 'lt', value: 100 }] } } } })).id
  await open(p, id); await cell(p, ids[1], 'value').click(); await act(p, 'reports.change.value').fill('5000'); await act(p, 'reports.change.value').press('Enter'); await saved(p, 1, 'value', 5000); await p.locator(`tr[data-line="${ids[1]}"]`).getByText('No longer fits the filter').waitFor({ state: 'attached' }); await p.reload(); await p.locator('tr[data-line]').first().waitFor(); is(await p.locator(`tr[data-line="${ids[1]}"]`).count() === 0, 'gone after a refresh')
})
step('the maker chooses who and which fields, with reasons', 'owner', async (p) => {
  await p.goto(`${d.url}/reports/saved/${shut}`); await act(p, 'reports.builder.done-editing').click(); await act(p, 'reports.builder.settings').click(); await act(p, 'reports.change-setting.who').click(); await p.locator('[data-value="all"]').click(); await act(p, 'reports.change-setting.every-field').click(); await act(p, 'reports.change-setting.field', 'created_at').waitFor(); is(await act(p, 'reports.change-setting.field', 'created_at').isDisabled(), 'can’t be chosen'); is(/Keystead sets this itself/.test(await p.locator('[data-region="reports.change-setting"]').innerText()), 'says why')
  await act(p, 'charts.table.column', 'value').first().click(); await act(p, 'reports.change.column', 'value').first().waitFor(); await p.keyboard.press('Escape'); await act(p, 'reports.builder.save-changes').click(); await p.getByText('Report saved').waitFor(); is((await api(p, 'GET', `/r/saved_reports/${shut}`)).settings.change.on === true, 'kept')
})
step('a search in each column', 'owner', async (p) => { for (let i = 0; i < 3; i++) await api(p, 'POST', '/r/deals', { name: `Elm ${i} ${T}`, value: i + 1, source: `S${T}` }); await open(p); await act(p, 'charts.table.find-row').click(); await act(p, 'charts.table.search-column', 'name').fill('ced'); await p.waitForFunction(() => document.querySelectorAll('tr[data-line]').length === 1) })
step('somebody with fewer rights', 'member', async (p) => { await p.goto(`${d.url}/reports/saved/${rid}`); await p.locator('[data-region="page.content"]').waitFor(); await p.waitForLoadState('networkidle'); const a = await api(p, 'POST', '/query/changeable', { source: 'deals', fields: ['value'], in: { report: rid } }).catch(() => null), n = await p.locator('[data-cell="value"]').count(); console.log('      may change:', !!a?.fields.value.can, 'cells:', n); is(!!a?.fields.value.can === n > 0, 'the page and the engine agree') })
step('on a phone', 'owner', async (p) => { await p.setViewportSize({ width: 390, height: 844 }); await open(p); await fits(p); await cell(p, ids[2], 'value').click(); await act(p, 'reports.change.value').fill('31'); await act(p, 'reports.change.value').press('Enter'); await saved(p, 2, 'value', 31); await p.setViewportSize({ width: 1440, height: 900 }) })
let plain
step('a report without a choice is only for those who may edit it', 'member', async (p, page) => {
  const o = await page('owner'), q = (await api(o, 'GET', `/saved_reports/${rid}`).catch(() => api(o, 'GET', `/r/saved_reports/${rid}`))).settings.query; plain = (await api(o, 'POST', '/saved_reports', { name: `Plain ${T}`, type: 'table', visibility: 'main', everyone: 'view', settings: { query: q } })).id
  await p.goto(`${d.url}/reports/saved/${plain}`); await p.getByText(`Birch ${T}`).first().waitFor(); await p.waitForLoadState('networkidle'); is(await p.locator('[data-cell]').count() === 0, 'nothing to change'); is(await act(p, 'reports.change.tick').count() === 0, 'nothing to tick')
  const e = await api(p, 'POST', '/r/deals/values', { update: [{ id: ids[1], value: 1 }], in: { report: plain } }).then(() => '', (x) => x.message); is(/ 403 /.test(e), `refused: ${e}`)
})
step('a guest changes nothing', 'client', async (p, page) => {
  const was = (await deal(await page('owner'), 1)).value; await p.goto(`${d.url}/reports/saved/${rid}`); await p.waitForTimeout(1500); is(await p.locator('[data-cell]').count() === 0, 'no cell to change')
  const e = await api(p, 'POST', '/r/deals/values', { update: [{ id: ids[1], value: 1 }] }).then((r) => (r.changed.length ? 'changed' : ' 403 '), (x) => x.message); is(/ 40[134] /.test(e), `refused: ${e}`); is((await deal(await page('owner'), 1)).value === was, 'the value stands')
})
step('an agent changes what its rights reach, and nothing else', 'owner', async (p) => {
  const make = async (rules) => { const a = await api(p, 'POST', '/agents', { name: `Helper ${T} ${Object.values(rules.areas).join('')}`, rules }), k = await api(p, 'POST', `/agents/${a.id}/key`, {}); return k.token ?? k.key }
  const put = async (key, value) => { const r = await fetch(`${d.url}/api/v1/r/deals/values`, { method: 'POST', headers: { authorization: `Bearer ${key}`, 'content-type': 'application/json' }, body: JSON.stringify({ update: [{ id: ids[1], value }], in: { report: rid } }) }); return [r.status, await r.json()] }
  const can = await make({ areas: { reports: 'view', crm: 'change' } }), look = await make({ areas: { reports: 'view', crm: 'view' } }); const [s, v] = await put(look, 1); is(s === 403, `looks only: ${s} ${JSON.stringify(v)}`); const [s2, v2] = await put(can, 4321); is(s2 === 200 && v2.changed.length === 1, `${s2} ${JSON.stringify(v2)}`); await saved(p, 1, 'value', 4321)
})
run()
