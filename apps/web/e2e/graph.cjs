// Connections: the picture, the list, expanding, filtering, the way between two records, keyboard, phone and dark. Run it like core.cjs:
//   node apps/web/e2e/graph.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const is = (ok, why) => { if (!ok) throw new Error(why) }
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const shot = async (p, name) => { if (shots) await p.screenshot({ path: `${shots}/${name}.png` }) }
const T = Date.now().toString(36), dots = (p) => p.locator('[data-action="graph.picture.record"]'), dot = (p, id) => p.locator(`[data-action="graph.picture.record"][data-item="${id}"]`)
let co, deal, ct, pr

step('a client is drawn with what belongs to it', 'owner', async (p) => {
  co = await api(p, 'POST', '/r/companies', { name: `Alder ${T}`, kind: 'client' }); ct = await api(p, 'POST', '/r/contacts', { first_name: 'Ida', last_name: `Berg${T}`, company_id: co.id }); deal = await api(p, 'POST', '/r/deals', { name: `Refit ${T}`, company_id: co.id, contact_id: ct.id }); pr = await api(p, 'POST', '/r/projects', { name: `Shop ${T}`, company_id: co.id, deal_id: deal.id })
  for (let i = 0; i < 20; i++) await api(p, 'POST', '/r/contacts', { first_name: `Guest${i}`, last_name: T, company_id: co.id })
  await p.goto(`${d.url}/graph?at=company:${co.id}`); await dot(p, co.id).waitFor(); for (const x of [deal, pr]) await dot(p, x.id).waitFor(); await p.getByRole('button', { name: '9 more contacts' }).waitFor(); await fits(p)
})
step('more of one kind comes in on request', 'owner', async (p) => { const n = await dots(p).count(); await p.getByRole('button', { name: '9 more contacts' }).click(); await p.waitForFunction((k) => document.querySelectorAll('[data-action="graph.picture.record"]').length === k, n + 9); is(!(await p.getByRole('button', { name: /more contacts/ }).count()), 'it still offers more') })
step('a kind can be switched off and on', 'owner', async (p) => { const k = p.locator('[data-action="graph.explorer.kind"][data-value="contact"]'), n = await dots(p).count(); await k.click(); is((await dots(p).count()) === n - 21, 'contacts are still there'); await k.click(); is((await dots(p).count()) === n, 'they did not come back') })
step('selecting tells how it is connected, and opens it beside', 'owner', async (p) => {
  await dot(p, pr.id).click(); const a = p.locator('[data-region="graph.selected"]'); await a.getByRole('heading', { name: `Shop ${T}` }).waitFor(); await a.getByRole('button', { name: `Refit ${T}` }).waitFor(); await a.getByRole('button', { name: 'Show its connections' }).click(); await a.getByRole('button', { name: 'Show its connections' }).waitFor({ state: 'hidden' })
  await a.getByRole('button', { name: 'Open beside' }).click(); await p.locator('[data-pane]').getByRole('heading', { name: `Shop ${T}` }).first().waitFor(); await shot(p, 'graph-beside')
})
step('the way between two records is shown step by step', 'owner', async (p) => {
  await p.goto(`${d.url}/graph?at=contact:${ct.id}`); await dot(p, ct.id).waitFor(); await p.locator('[data-action="graph.explorer.connected-to"]').click(); await p.keyboard.type(`Shop ${T}`); await p.getByRole('option', { name: new RegExp(`Shop ${T}`) }).click(); await p.getByText(`2 steps to Shop ${T}`).waitFor(); is((await p.locator('[data-action="graph.explorer.step"]').count()) === 3, 'not three records on the way')
  await p.goto(`${d.url}/graph?at=contact:${ct.id}&to=project:${pr.id}`); await p.getByText(`2 steps to Shop ${T}`).waitFor()
})
step('it works from the keyboard', 'owner', async (p) => { await p.goto(`${d.url}/graph?at=company:${co.id}`); await dot(p, co.id).focus(); await p.keyboard.press('ArrowDown'); const id = await p.evaluate(() => document.activeElement.getAttribute('data-item')); is(id && id !== co.id, 'the arrow went nowhere'); is((await dot(p, id).getAttribute('aria-pressed')) === 'true', 'not selected'); await p.keyboard.press('Enter'); await p.locator('[data-region="graph.selected"]').getByRole('button', { name: 'Show its connections' }).waitFor({ state: 'hidden' }); is((await p.locator('[data-action="graph.picture.record"][tabindex="0"]').count()) === 1, 'more than one stop for the Tab key') })
step('the list has the same records', 'owner', async (p) => { const n = await dots(p).count(); await p.locator('[data-action="graph.explorer.view"][data-value="list"]').click(); is((await p.locator('[data-action="graph.explorer.row"]').count()) === n, 'the list differs'); await p.locator(`[data-item="${deal.id}"] [data-action="graph.explorer.row"]`).click(); await p.locator('[data-region="graph.selected"]').getByRole('heading', { name: `Refit ${T}` }).waitFor() })
step('it starts with what changed last', 'owner', async (p) => { await p.goto(`${d.url}/graph`); await dots(p).first().waitFor(); is((await dots(p).count()) > 5, 'hardly anything'); await p.locator('[data-action="graph.find"]').click(); await p.keyboard.type(`Alder ${T}`); await p.getByRole('option').first().click(); await p.waitForURL(new RegExp(co.id)); await dot(p, co.id).waitFor() })
step('client, project, deal and item pages have it too', 'owner', async (p) => {
  for (const [u, id] of [[`/companies/${co.id}`, co.id], [`/projects/${pr.id}`, pr.id], [`/deals?deal=${deal.id}`, deal.id]]) { await p.goto(d.url + u); await p.getByRole('tab', { name: 'Connections' }).click(); await dot(p, id).waitFor(); await fits(p) }
  const it = (await api(p, 'GET', '/graph/search?q=e&kinds=item')).nodes[0] ?? (await api(p, 'GET', '/graph?kinds=item')).nodes.find((n) => n.type === 'item'); if (!it) return; await p.goto(`${d.url}/items/${it.id}`); await p.getByRole('tab', { name: 'Connections' }).click(); await dot(p, it.id).waitFor()
})
step('five hundred records stay quick', 'owner', async (p) => {
  const n = 480; await p.route('**/api/v1/graph', async (r) => { const nodes = Array.from({ length: n }, (_, i) => ({ id: `00000000-0000-4000-8000-${String(i).padStart(12, '0')}`, type: ['company', 'project', 'deal', 'contact', 'item', 'user', 'doc'][i % 7], title: `Record number ${i}`, detail: null, url: null })); await r.fulfill({ json: { nodes, edges: nodes.slice(1).map((x, i) => ({ from: x.id, to: nodes[Math.floor(i / 9)].id, key: 'k', name: 'Client', source: { type: 'deal', id: x.id, field: 'company_id' } })), more: [] } }) })
  await p.goto(`${d.url}/graph`); await dots(p).nth(n - 1).waitFor({ state: 'attached' }); const ms = await p.evaluate(async () => { const s = document.querySelector('[data-action="graph.picture.record"]').closest('svg'), r = s.getBoundingClientRect(); const run = async (f) => { let own = 0; const t = performance.now(); for (let i = 0; i < 30; i++) { const a = performance.now(); f(i); own += performance.now() - a; await new Promise(requestAnimationFrame) } return { frame: (performance.now() - t) / 30, own: own / 30 } }; const idle = await run(() => {}), zoom = await run((i) => s.dispatchEvent(new WheelEvent('wheel', { deltaY: i % 2 ? 100 : -100, clientX: r.x + 200, clientY: r.y + 200, bubbles: true, cancelable: true }))); return { idle: idle.frame, frame: zoom.frame, own: zoom.own } }); console.log(`      zooming takes ${ms.frame.toFixed(1)} ms a frame, ${ms.own.toFixed(1)} of it our own script; an empty frame takes ${ms.idle.toFixed(1)}`); await shot(p, 'graph-500'); await p.unroute('**/api/v1/graph'); is(ms.own < 16 && ms.frame < Math.max(60, ms.idle * 4), 'zooming is slow') // against an empty frame, so a busy machine alone does not fail it
})
step('it fits a phone, light and dark', 'owner', async (p) => { await p.setViewportSize({ width: 390, height: 844 }); await p.goto(`${d.url}/graph?at=company:${co.id}`); await dot(p, co.id).waitFor(); await fits(p); await shot(p, 'graph-phone'); await p.setViewportSize({ width: 1360, height: 860 }); await p.evaluate(() => document.documentElement.classList.add('dark')); await p.waitForTimeout(300); await shot(p, 'graph-dark') })
step('someone without finance access sees no quote', 'member', async (p, page) => { const o = await page('owner'), q = await api(o, 'POST', '/r/documents', { kind: 'quote', company_id: co.id }); await p.goto(`${d.url}/graph?at=company:${co.id}`); await dot(p, co.id).waitFor(); is(!(await dot(p, q.id).count()), 'the quote is drawn'); is(!(await p.locator('[data-action="graph.explorer.kind"][data-value="document"]').count()), 'its kind is named') })

const run = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 } }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    await p.goto(`${d.url}/login`); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/); return (people[who] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)) }
    if (shots && p) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  await b.close(); process.exit(failed ? 1 : 0)
}
run()
