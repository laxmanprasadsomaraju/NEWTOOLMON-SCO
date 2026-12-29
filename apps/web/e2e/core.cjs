// The browser lives in the demo company's time zone, so a run late in the evening sees the same day and week as the engine.
// The main journeys, clicked through in a real browser. Needs a running app and the output of tools/demo.mjs:
//   node tools/demo.mjs http://localhost:3000 > demo.json && node apps/web/e2e/core.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const run = async () => {
  const b = await chromium.launch({ args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'] }); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 }, acceptDownloads: true }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && p.bad.push(`${r.status()} ${r.url()}`))
    if (who !== 'visitor') { await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home/) }
    return (people[who] = p)
  }
  for (const s of steps) {
    const p = await page(s.who); p.bad.length = 0
    try { await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)) }
    if (shots) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  await b.close(); process.exit(failed ? 1 : 0)
}
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return r.json().catch(() => null) }, [method, path, body])

step('member claims an expense', 'member', async (p) => {
  await p.goto(`${d.url}/expenses`); await p.getByRole('button', { name: /new expense/i }).first().click(); const f = p.getByRole('dialog')
  await f.getByLabel(/what for/i).fill('Client lunch'); await f.getByLabel(/^amount/i).fill('38.50'); await f.getByRole('button', { name: /submit for approval/i }).click(); await p.getByRole('button', { name: /back to draft/i }).waitFor()
})
step('manager approves it from Home', 'manager', async (p) => { await p.goto(`${d.url}/home`); const row = p.getByText('Client lunch').first(); await row.waitFor(); await p.getByRole('button', { name: /^approve/i }).first().click(); await row.waitFor({ state: 'hidden' }) })
step('member sees the decision', 'member', async (p) => { await p.reload(); await p.getByText(/approved/i).first().waitFor() })
step('a change shows on a colleague’s screen without reload', 'member', async (p, page) => {
  await p.goto(`${d.url}/boards/${d.ids.board}`); await p.getByText('Proofread menu pages').first().waitFor(); const o = await page('owner'); await o.goto(`${d.url}/boards/${d.ids.board}`)
  await o.getByRole('button', { name: /add task/i }).or(o.getByPlaceholder(/add task/i)).first().click(); await o.keyboard.type('Typed live'); await o.keyboard.press('Enter'); await p.getByText('Typed live').first().waitFor()
})
step('open an item and comment', 'owner', async (p) => {
  const it = (await api(p, 'POST', `/boards/${d.ids.board}/items/query`, { q: 'Typed live' })).data[0]; await p.goto(`${d.url}/boards/${d.ids.board}?item=${it.id}`)
  await p.getByText(/write an update/i).last().click(); await p.locator('[contenteditable=true]').last().waitFor()
  await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Post update'); await p.keyboard.type('Looks good to me'); await p.getByRole('button', { name: /^(post|send|update|comment)/i }).last().click(); await p.getByText('Looks good to me').first().waitFor(); for (let n = 0; !(await api(p, 'GET', `/updates?object_type=item&object_id=${it.id}`)).data.length; n++) { if (n > 20) throw new Error('the comment was not saved'); await p.waitForTimeout(250) }
})
step('a voice note and the screen are recorded into a comment', 'owner', async (p) => {
  const it = (await api(p, 'POST', `/boards/${d.ids.board}/items/query`, { q: 'Typed live' })).data[0], act = (a) => p.locator(`[data-action="${a}"]`).last(); await p.getByText(/write an update/i).last().click()
  await act('recorder.voice').click(); await p.waitForTimeout(500); await act('recorder.discard').click(); await act('recorder.stop').waitFor({ state: 'hidden' }); if (await p.locator('[contenteditable=true] audio').count()) throw new Error('a recording thrown away was kept')
  await act('recorder.voice').click(); await p.getByRole('timer').getByText('0:02').waitFor(); await act('recorder.stop').click(); const heard = p.locator('.ProseMirror audio'); await heard.waitFor()
  await act('recorder.screen').click(); await p.getByRole('timer').getByText('0:02').waitFor(); await act('recorder.stop').click(); await p.locator('.ProseMirror video').waitFor(); await act('updates.send').click()
  await p.locator('.ProseMirror').last().waitFor({ state: 'hidden' }).catch(() => {}); const u = (await api(p, 'GET', `/updates?object_type=item&object_id=${it.id}`)).data.find((x) => x.body_text.includes('Voice note')); if (!u || !u.body_text.includes('Screen recording')) throw new Error('the comment lacks its recordings: ' + JSON.stringify(u))
  await p.reload(); const a = p.locator('.prose-ks audio').first(); await a.waitFor(); await p.waitForFunction(() => { const x = document.querySelector('.prose-ks audio'), v = document.querySelector('.prose-ks video'); return x && v && Number.isFinite(x.duration) && x.duration > 1 && Number.isFinite(v.duration) && v.duration > 1 })
  if (process.argv[3]) { await a.scrollIntoViewIfNeeded(); await p.screenshot({ path: `${process.argv[3]}/record.png` }) }
})
let link
step('client accepts a quote from a link', 'visitor', async (p, page) => {
  const o = await page('owner'); const q = (await api(o, 'GET', '/r/documents?filter=' + encodeURIComponent(JSON.stringify({ field: 'title', op: 'eq', value: 'Brand refresh' })))).data[0]; await api(o, 'POST', `/documents/${q.id}/send`, { silent: true })
  link = (await api(o, 'POST', '/share-links', { object_type: 'document', object_id: q.id, access: 'approve' })).url; await p.goto(link); await p.getByText('Brand workshop').waitFor()
  await p.getByLabel(/name/i).fill('Jonas Brandt'); await p.getByRole('button', { name: /accept/i }).click(); await p.getByText(/you accepted this quote/i).waitFor()
  const deal = (await api(o, 'GET', `/r/deals/${q.deal_id}`)); if (deal._labels.stage_id !== 'Won') throw new Error('the deal was not won')
})
step('turn a quote into a project', 'owner', async (p) => { const q = (await api(p, 'GET', '/r/documents?filter=' + encodeURIComponent(JSON.stringify({ field: 'title', op: 'eq', value: 'Brand refresh' })))).data[0]; await p.goto(`${d.url}/documents/${q.id}`); await p.getByRole('button', { name: /convert|create project/i }).first().click(); const m = p.getByRole('menuitem', { name: /project/i }); if (await m.isVisible({ timeout: 1500 }).catch(() => false)) await m.click(); await p.getByRole('dialog').getByRole('button', { name: /create|start/i }).last().click(); await p.waitForURL(/projects\//) })
// The timer first: on a Monday the week has no row yet.
step('start and stop the timer', 'member', async (p) => { await p.getByRole('button', { name: /start a timer/i }).click(); const stop = p.getByRole('button', { name: /stop/i }).first(); await stop.waitFor(); await stop.click(); await p.getByRole('button', { name: /start a timer/i }).waitFor() })
step('log time in the week grid', 'member', async (p) => { await p.goto(`${d.url}/time`); await p.getByRole('grid').or(p.locator('table')).first().waitFor(); const cell = p.locator('table input, [role=grid] input').first(); await cell.fill('1:30'); await cell.press('Enter'); await p.waitForTimeout(800); const w = await api(p, 'GET', '/time/week'); if (!JSON.stringify(w).includes('90')) throw new Error('90 minutes not saved') })
step('choose from a list inside a dialog with the mouse; Escape closes only the list', 'owner', async (p) => {
  await p.goto(`${d.url}/invoices`); await p.locator('[data-action="finance.invoices-page.invoice-from-work"]').click(); const f = p.getByRole('dialog', { name: /invoice from work/i }), box = f.getByLabel(/^Project/).first()
  await box.click(); await p.getByRole('option').first().waitFor(); await p.keyboard.press('Escape'); await p.getByRole('option').first().waitFor({ state: 'hidden' }); if (!(await f.isVisible())) throw new Error('Escape closed the dialog too')
  await box.click(); await p.getByRole('option', { name: 'Harbour website' }).click(); await f.getByText('Harbour website').waitFor(); await p.keyboard.press('Escape')
})
step('find things with the keyboard', 'owner', async (p) => { await p.goto(`${d.url}/home`); await p.getByText(/^Good /).waitFor(); await p.keyboard.press('Control+k'); await p.keyboard.type('Harbour'); await p.getByRole('option', { name: /^harbour coffee/i }).first().click(); await p.waitForURL(/companies\//) })
step('build a dashboard widget', 'owner', async (p) => { await p.goto(`${d.url}/dashboards`); await p.getByRole('button', { name: /new dashboard/i }).first().click(); await p.locator('[data-action="dashboards.list.open-name"][data-item=money]').click(); await p.locator('[data-action="dashboards.gallery.use"]').click(); await p.locator('[data-action="dashboards.list.create-dashboard"]').click(); await p.waitForURL(/dashboards\/[0-9a-f-]{36}/); await p.locator('[data-action="dashboards.dashboard-page.add-widget"]').or(p.locator('[data-action="dashboards.add-widget"]')).first().waitFor() })
step('import a spreadsheet', 'owner', async (p) => { await p.goto(`${d.url}/import`); await p.locator('input[type=file]').first().setInputFiles({ name: 'clients.csv', mimeType: 'text/csv', buffer: Buffer.from('Name,Website,Industry\nBlue Bakery,https://blue.example.com,Food\nGreen Gym,https://gym.example.com,Sport\n') }); await p.getByText('clients').first().waitFor(); await p.getByRole('button', { name: 'Check before importing' }).click(); await p.getByRole('button', { name: 'Import', exact: true }).click(); await p.getByText(/done|finished|imported|created/i).first().waitFor({ timeout: 15000 }) })
// A board without a view opens empty, however much is on it.
step('a list imported as a board opens with its items', 'owner', async (p) => { await p.goto(`${d.url}/import`); await p.locator('input[type=file]').first().setInputFiles({ name: 'garden.csv', mimeType: 'text/csv', buffer: Buffer.from('Item,State,Due\nDig the pond,Doing,2026-05-01\nPlant the hedge,Done,2026-05-09\n') }); await p.getByRole('button', { name: 'Check before importing' }).click(); await p.getByRole('button', { name: 'Import', exact: true }).click(); await p.getByRole('link', { name: 'Open boards' }).click({ timeout: 15000 }); await p.locator('main').getByRole('link', { name: 'garden' }).first().click(); await p.getByText('Plant the hedge').first().waitFor() })
step('a blank board opens with a table', 'owner', async (p) => { const id = await p.evaluate(async () => (await (await fetch('/api/v1/boards', { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify({ name: 'Empty one', template: 'blank' }) })).json()).id); await p.goto(`${d.url}/boards/${id}`); await p.getByText('Main table').first().waitFor() })
run()
