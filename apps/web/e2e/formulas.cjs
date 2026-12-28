// Formulas in reports: picked from the list, typed with completion, checked while writing, kept for a table. Run it like core.cjs:
//   node apps/web/e2e/formulas.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright'), model = require('./model.cjs')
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

const T = Date.now().toString(36), act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`), made = []
const shot = async (p, name) => { if (shots) await p.screenshot({ path: `${shots}/formula-${name}.png` }) }
/** Presses count as clicks, so the walk can say how many a report takes. */
let clicks = 0; const press = async (l) => { clicks++; await l.first().click() }
const tbl = (p, k) => p.locator(`[data-action="reports.question.table.option"][data-value="${k}"]`)
const start = async (p, table) => { await p.goto(`${d.url}/reports/new`); clicks = 0; await press(tbl(p, table)); await act(p, 'reports.fields.add').first().waitFor() }
const save = async (p, name) => { await act(p, 'reports.builder.save-report').click(); await act(p, 'reports.builder.save-dialog.name').fill(name); await act(p, 'reports.builder.save-dialog.save-report-2').click(); await p.waitForURL(/reports\/saved\//); const id = p.url().split('/saved/')[1].split('?')[0]; made.push(id); return id }
const box = (p) => p.locator('[data-region="reports.formula.dialog"]'), text = (p) => act(p, 'reports.formula.text'), said = async (p, r) => { await box(p).getByText(r).first().waitFor() }
const open = async (p, table) => { await start(p, table); await act(p, 'reports.formula.add').first().click(); await box(p).waitFor(); await box(p).locator('[data-action="reports.formula.option"][data-item="SUM"]').waitFor() }
const selected = (p) => text(p).evaluate((e) => e.value.slice(e.selectionStart, e.selectionEnd)), pick = async (p, item) => { await box(p).locator(`[data-action="reports.formula.option"][data-item="${item}"]`).first().click() }

step('a function from the list, its slots with Tab, dates first', 'owner', async (p) => {
  await open(p, 'projects'); await act(p, 'reports.formula.name').fill('Days planned'); await act(p, 'reports.formula.search').fill('date_diff'); await pick(p, 'DATE_DIFF'); is((await selected(p)) === '‹from›', await selected(p))
  const kinds = await p.locator('[role=group][aria-label=Fields] [data-action="reports.formula.option"]').evaluateAll((l) => l.slice(0, 2).map((e) => e.textContent)); is(kinds.every((k) => /date|created|changed|updated|start|due|end/i.test(k)), kinds.join()); await shot(p, 'slots')
  await pick(p, 'start_date'); await p.keyboard.press('Tab'); is((await selected(p)) === '‹to›', await selected(p)); await pick(p, 'due_date'); await said(p, /Worked out for each record/); await p.locator('[data-region="reports.formula.examples"] tbody tr').first().waitFor(); await shot(p, 'record')
  await act(p, 'reports.formula.save').click(); await box(p).waitFor({ state: 'detached' }); await p.locator('[data-region="reports.question.show"] [data-item="formula.days_planned"]').first().waitFor(); await fits(p)
})
step('typed with completion, from the keyboard alone', 'owner', async (p) => {
  await open(p, 'time_entries'); await text(p).focus(); await p.keyboard.type('sumi'); await p.keyboard.press('Enter'); is((await text(p).inputValue()).startsWith('SUMIF('), await text(p).inputValue()); await p.keyboard.type('{bill'); await p.keyboard.press('Enter'); await p.keyboard.press('Tab'); await p.keyboard.type('{minu'); await p.keyboard.press('Enter')
  is(/^SUMIF\(\{Billable\}, \{Minutes\}\)$/.test(await text(p).inputValue()), await text(p).inputValue()); await p.keyboard.type(') / SUM({Minutes})'); await said(p, /Worked out on totals/); await act(p, 'reports.formula.name').fill('Billable part'); await shot(p, 'totals')
  is(/%/.test(await p.locator('[data-region="reports.formula.examples"]').innerText()), 'a share is not shown in percent'); await act(p, 'reports.formula.save').click(); await box(p).waitFor({ state: 'detached' }); await act(p, 'reports.fields.add', 'project_id').click(); await p.locator('.recharts-surface').first().waitFor(); await shot(p, 'chart')
  const id = await save(p, `Billable ${T}`); await p.reload(); await p.locator('.recharts-surface').first().waitFor(); const r = await api(p, 'GET', `/saved_reports/${id}/run`); kept = await api(p, 'GET', `/r/saved_reports/${id}`); is(kept.settings.query.formulas[0].key === 'billable_part', 'the formula is not kept with the report'); const rows = (r.rows ?? r.data?.rows ?? []).filter((x) => x.value !== null); is(rows.length > 1 && rows.every((x) => x.value >= 0 && x.value <= 100) && rows.some((x) => x.value > 1), `not shares: ${JSON.stringify(r).slice(0, 300)}`)
})
step('mistakes are said at their place, and a share per record is put right', 'owner', async (p) => {
  await open(p, 'projects'); await text(p).fill('1 + {Nope}'); await said(p, /no field/); is((await box(p).locator('.decoration-wavy').innerText()) === '{Nope}', 'marked at the wrong place'); is(await act(p, 'reports.formula.save').isDisabled(), 'a wrong one can be saved'); await shot(p, 'wrong')
  await text(p).fill('SUM({Budget hours}) / {Budget hours}'); await said(p, /differs from record to record/)
  await text(p).fill('{Budget hours} / {Budget hours}'); await act(p, 'reports.formula.better').click(); is((await text(p).inputValue()).startsWith('SUM('), await text(p).inputValue()); await said(p, /Worked out on totals/)
})
step('useful ones are offered and one is kept for the table', 'owner', async (p) => {
  await open(p, 'projects'); await act(p, 'reports.formula.suggestion').first().waitFor(); await shot(p, 'start'); await act(p, 'reports.formula.suggestion').first().click(); await said(p, /Worked out/); await act(p, 'reports.formula.name').fill(`Kept ${T}`); await act(p, 'reports.formula.keep').check(); await shot(p, 'keep')
  await act(p, 'reports.formula.save').click(); await box(p).waitFor({ state: 'detached' }); await start(p, 'projects'); const row = p.locator('[data-action="reports.formula.put"]').filter({ hasText: `Kept ${T}` }); await row.first().waitFor(); await row.first().click(); const id = await save(p, `Uses kept ${T}`)
  await p.goto(`${d.url}/reports/saved/${id}`); await act(p, 'reports.builder.edit').or(p.getByRole('button', { name: /^edit/i })).first().click(); await act(p, 'reports.formula.edit').first().click(); await said(p, /Used in/); await text(p).fill('1'); await said(p, /Worked out for/); await act(p, 'reports.formula.save').click(); await p.getByText('This formula is in use').waitFor(); await shot(p, 'in-use'); await p.keyboard.press('Escape'); await p.keyboard.press('Escape')
})
step('a formula is dragged into the report, and back out of the way', 'owner', async (p) => {
  await start(p, 'time_entries'); await act(p, 'reports.formula.add').first().click(); await box(p).waitFor(); await text(p).fill('{Minutes} / 60'); await act(p, 'reports.formula.name').fill('In hours'); await said(p, /Worked out for each/); await act(p, 'reports.formula.save').click(); await box(p).waitFor({ state: 'detached' })
  // Taken out of the report first, so that the drag is what puts it there.
  const chip = (w) => p.locator(`[data-region="reports.question.${w}"] [data-item="formula.in_hours"]`), row = act(p, 'reports.formula.put', 'formula.in_hours'); await chip('show').first().waitFor(); await act(p, 'reports.question.remove', 'formula.in_hours').first().click(); await chip('show').first().waitFor({ state: 'detached' })
  const to = async (well) => { const a = await row.boundingBox(), z = await p.locator(`[data-region="reports.question.${well}"]`).boundingBox(); await p.mouse.move(a.x + 20, a.y + 10); await p.mouse.down(); await p.mouse.move(a.x + 60, a.y + 20, { steps: 4 }); await p.mouse.move(z.x + z.width - 30, z.y + z.height - 12, { steps: 8 }); await shot(p, `drag-${well}`); await p.mouse.up(); /* the drag library swallows clicks in the first 50 ms after a drop, faster than anybody clicks */ await p.waitForTimeout(120) }
  await to('show'); await chip('show').first().waitFor(); is((await chip('group').count()) === 0, 'dropped in the wrong place'); await act(p, 'reports.fields.add', 'project_id').click(); await p.locator('.recharts-surface').first().waitFor(); await shot(p, 'dragged')
})
step('said in words, with a stand-in for the provider', 'owner', async (p) => {
  const ai = await model.listen(); try {
    await api(p, 'PUT', '/assistant/connection', { provider: 'other', address: model.address, key: 'sk-stand-in', model: 'stand-in' }); is((await api(p, 'POST', '/assistant/connection/test', {})).ok, 'the stand-in does not answer'); await api(p, 'PATCH', '/assistant/settings', { enabled: true }); ai.seen.length = 0
    await open(p, 'projects'); const words = act(p, 'reports.formula.words'); await words.fill('What is the weather'); await act(p, 'reports.formula.describe').click(); await said(p, /Nothing here tells the weather/); await words.fill('How many days does a project take'); await p.keyboard.press('Enter')
    await said(p, /Worked out for each record/); is(/^DATE_DIFF\(/.test(await text(p).inputValue()), await text(p).inputValue()); is((await act(p, 'reports.formula.name').inputValue()) === 'Days it takes', 'without its name'); await p.locator('[data-region="reports.formula.examples"] tbody tr').first().waitFor(); await shot(p, 'words')
    const sent = JSON.stringify(ai.seen), names = (await api(p, 'GET', '/r/projects?limit=20')).data.map((x) => x.name); is(ai.seen.length === 3 && names.length > 2 && !names.some((n) => sent.includes(n)), `records went out, or ${ai.seen.length} requests`); await act(p, 'reports.formula.save').click(); await box(p).waitFor({ state: 'detached' }); await p.locator('[data-region="reports.question.show"] [data-item="formula.days_it_takes"]').first().waitFor()
  } finally { await api(p, 'PATCH', '/assistant/settings', { enabled: false }).catch(() => {}); await api(p, 'DELETE', '/assistant/connection').catch(() => {}); ai.stop() }
})
step('on a phone', 'owner', async (p) => { await p.setViewportSize({ width: 380, height: 760 }); await open(p, 'projects'); await text(p).fill('UPPER({Name})'); await said(p, /Worked out for each/); await fits(p); const w = await box(p).evaluate((e) => e.scrollWidth <= e.clientWidth + 1); is(w, 'the box scrolls sideways'); await shot(p, 'phone'); await p.setViewportSize({ width: 1360, height: 860 }) })
step('dark', 'owner', async (p) => { await p.emulateMedia({ colorScheme: 'dark' }); await p.evaluate(() => { document.documentElement.dataset.theme = 'dark'; document.documentElement.classList.add('dark') }); await act(p, 'reports.formula.search').count(); await shot(p, 'dark') })
step('tidy up', 'owner', async (p) => { for (const id of made) await api(p, 'DELETE', `/r/saved_reports/${id}`); const l = await api(p, 'GET', '/formulas?source=projects'); for (const f of l.data) await api(p, 'DELETE', `/formulas/${f.id}?anyway=true`) })
run()
