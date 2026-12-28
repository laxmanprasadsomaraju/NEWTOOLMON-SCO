// The day somebody leaves, the emergency stop, and what owners see about backups and updates, in a real browser:
//   node apps/web/e2e/safety.cjs demo.json [screenshot-dir]
// It makes an organisation of its own, so the server needs OPEN_SIGNUP=true. With DATABASE_URL it also shows backups; with RELEASES_URL=http://127.0.0.1:8197/latest on the engine, a newer version.
const { chromium } = require('playwright'), { execFileSync } = require('node:child_process'), http = require('node:http')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], db = process.env.DATABASE_URL, password = 'correct horse battery', tag = Date.now().toString(36), mail = (n) => `${n}-${tag}@example.com`
const steps = []; let failed = 0
const step = (name, who, fn, o = {}) => steps.push({ name, who, fn, ...o })
const is = (ok, why) => { if (!ok) throw new Error(why) }
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} → ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const act = (p, id) => p.locator(`[data-action="${id}"]`), item = (p, id) => p.locator(`[data-item="${id}"]`)
const shot = async (p, name) => { if (shots) { await p.waitForTimeout(350); await p.screenshot({ path: `${shots}/${name}.png` }) } }
const sql = (q) => execFileSync('psql', [db, '-Atqc', `set app.system = 'on'; ${q}`], { encoding: 'utf8' }).trim()
const world = {}
const run = async () => {
  const b = await chromium.launch(), people = {}
  const fresh = async (o = {}) => { const c = await b.newContext({ timezoneId: 'Europe/Berlin', locale: 'en-GB', viewport: { width: 1360, height: 900 }, deviceScaleFactor: 2, ...o }); c.setDefaultTimeout(12000); const p = await c.newPage(); p.bad = []; p.on('pageerror', (e) => p.bad.push(e.message)); return p }
  const join = async (name, role) => { const inv = await api(people.owner, 'POST', '/org/invites', { email: mail(name.split(' ')[0].toLowerCase()), role }); const p = await fresh(); await p.goto(`${d.url}/login`); const me = await api(p, 'POST', `/auth/invite/${inv.url.split('/').pop()}`, { name, password }); p.id = me.user_id; return p }
  people.owner = await fresh(); await people.owner.goto(`${d.url}/login`); await api(people.owner, 'POST', '/auth/register', { name: 'Olivia Owner', email: mail('olivia'), password, org_name: 'Harbour Consulting' })
  people.ann = await join('Ann Berger', 'admin'); people.bob = await join('Bob Stone', 'manager')
  // Ann has a bit of everything.
  const a = people.ann, c = await api(a, 'POST', '/r/companies', { name: 'Northwind Ltd' }); world.project = (await api(a, 'POST', '/r/projects', { name: 'Harbour crane', company_id: c.id, manager_id: a.id, status: 'active' })).id; await api(a, 'POST', '/r/projects', { name: 'Office move', manager_id: a.id, status: 'active' })
  const doc = await api(a, 'POST', '/r/docs', { title: 'Plan for the client' }); world.link = (await api(a, 'POST', '/share-links', { object_type: 'doc', object_id: doc.id })).url
  world.token = (await api(a, 'POST', '/auth/tokens', { name: 'Timesheet script', scope: 'write' })).token; await api(a, 'POST', '/agents', { name: 'Invoice helper', template: 'look-only' }); await api(a, 'POST', '/calendar-feed', {}); await api(a, 'POST', '/calendar/booking-links', { name: 'Meet Ann' })
  await api(a, 'POST', '/webhooks', { url: 'https://hooks.example.com/ann' })
  for (const s of steps) {
    if (s.needs && !s.needs()) { console.log('left out:', s.name); continue }
    const p = people[s.who]
    try { p.bad.length = 0; await s.fn(p, fresh, people); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 8).join('\n      ')); await shot(p, `fail-${s.name.replace(/\W+/g, '-')}`) }
  }
  await b.close(); process.exit(failed ? 1 : 0)
}
const status = (p, url) => p.evaluate(async (u) => (await fetch(u, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' })).status, `/api/v1/public/share/${url.split('/').pop()}`)
const prove = async (p) => { await act(p, 'settings.emergency.proof').fill(password); await act(p, 'settings.emergency.go').click(); await act(p, 'settings.emergency.proof').waitFor({ state: 'detached' }) }

step('everything outside is shut and the page says so', 'owner', async (p, fresh) => {
  await p.goto(`${d.url}/settings/emergency`); await item(p, 'outside').waitFor(); is(await act(p, 'settings.emergency.switch-off').isDisabled(), 'nothing is chosen yet'); await shot(p, 'emergency-stop')
  await item(p, 'outside').getByRole('checkbox').click(); await item(p, 'agents').getByRole('checkbox').click(); await act(p, 'settings.emergency.note').fill('A laptop was stolen'); await act(p, 'settings.emergency.switch-off').click()
  await act(p, 'settings.emergency.proof').fill('wrong password'); await act(p, 'settings.emergency.go').click(); await p.getByText('incorrect').waitFor(); await shot(p, 'emergency-stop-confirm'); await prove(p)
  await p.locator('[data-region="shell.stopped"]').getByText('public links and guests').waitFor(); await p.getByText('Switched off now').waitFor(); await fits(p); await shot(p, 'emergency-stop-on')
  is((await status(p, world.link)) === 503, 'the link still opens'); const out = await fresh(); await out.goto(world.link); await out.getByText('switched off for now').first().waitFor(); await shot(out, 'public-link-while-stopped')
  is((await p.evaluate(async (t) => (await fetch('/api/v1/auth/me', { headers: { authorization: `Bearer ${t}` }, credentials: 'omit' })).status, world.token)) === 403, 'a token still works')
})
step('everybody sees the banner, on a phone and in the dark too', 'bob', async (p) => {
  await p.goto(`${d.url}/home`); await p.locator('[data-region="shell.stopped"]').waitFor(); is(!(await act(p, 'shell.stopped.open').count()), 'a manager is led where they may not go'); await shot(p, 'banner'); await p.setViewportSize({ width: 390, height: 800 }); await fits(p); await p.emulateMedia({ colorScheme: 'dark' }); await shot(p, 'banner-phone-dark'); await p.emulateMedia({ colorScheme: 'light' }); await p.setViewportSize({ width: 1360, height: 900 })
})
step('everybody else out, and back in without signing in', 'owner', async (p, _, people) => {
  const bob = people.bob; await p.goto(`${d.url}/settings/emergency`); await item(p, 'people').getByRole('checkbox').first().click(); await act(p, 'settings.emergency.switch-off').click(); await prove(p)
  await bob.getByRole('heading', { name: 'Closed for now' }).waitFor(); await shot(bob, 'closed-for-now'); await p.reload(); await p.getByText('Switched off now').waitFor()
  for (let n = 3; n > 0; n--) { await act(p, 'settings.emergency.switch-on').first().click(); await prove(p); await p.waitForFunction((k) => document.querySelectorAll('[data-action="settings.emergency.switch-on"]').length === k, n - 1) }
  await p.locator('[data-region="shell.stopped"]').waitFor({ state: 'detached' }); is((await status(p, world.link)) === 200, 'the link is still shut'); await act(bob, 'shell.closed.retry').click(); await bob.locator('[data-region="shell.top-bar"]').waitFor()
})
step('one project', 'owner', async (p, _, people) => {
  await p.goto(`${d.url}/settings/emergency`); await item(p, 'project').getByRole('checkbox').click(); is(await act(p, 'settings.emergency.switch-off').isDisabled(), 'which project?'); await act(p, 'settings.emergency.project').click(); await p.getByRole('option', { name: 'Harbour crane' }).or(p.getByText('Harbour crane')).first().click(); await act(p, 'settings.emergency.switch-off').click(); await prove(p)
  const n = async () => (await api(people.bob, 'GET', '/r/projects')).data.map((x) => x.name).sort().join(); is((await n()) === 'Office move', `Bob sees ${await n()}`); is((await api(p, 'GET', '/r/projects')).total === 2, 'the owner has to see both')
  await act(p, 'settings.emergency.switch-on').click(); await prove(p); await p.waitForFunction(() => !document.querySelector('[data-action="settings.emergency.switch-on"]')); is((await n()).includes('Harbour crane'), 'it is not back')
})
step('admins may look at the stop but not use it, and nobody but owners sees the server', 'ann', async (p, _, people) => {
  const no = (who, at) => who.goto(`${d.url}/settings/${at}`).then(() => who.getByText("You can't change this").waitFor()); await no(p, 'server'); await no(people.bob, 'server'); await no(people.bob, 'emergency')
  await p.goto(`${d.url}/settings/emergency`); await p.getByText('Only owners can do this').waitFor(); is(!(await act(p, 'settings.emergency.switch-off').count()) && await item(p, 'outside').getByRole('checkbox').isDisabled(), 'an admin is offered the stop')
})
step('the stop by keyboard alone', 'owner', async (p) => {
  const tab = async (id) => { for (let n = 0; n < 120; n++) { if (await p.evaluate((x) => { const e = document.activeElement; return !!e && (e.closest(`[data-action="${x}"]`) !== null) }, id)) return; await p.keyboard.press('Tab') } throw new Error(`Tab never reaches ${id}`) }
  await p.goto(`${d.url}/settings/emergency`); await item(p, 'outside').waitFor(); await item(p, 'sending').getByRole('checkbox').focus(); await p.keyboard.press('Space'); await tab('settings.emergency.switch-off'); await p.keyboard.press('Enter'); await act(p, 'settings.emergency.proof').waitFor()
  await tab('settings.emergency.proof'); await p.keyboard.type(password); await tab('settings.emergency.go'); await p.keyboard.press('Enter'); await act(p, 'settings.emergency.switch-on').waitFor(); await tab('settings.emergency.switch-on'); await p.keyboard.press('Enter'); await act(p, 'settings.emergency.proof').waitFor(); await tab('settings.emergency.proof'); await p.keyboard.type(password); await tab('settings.emergency.go'); await p.keyboard.press('Enter'); await act(p, 'settings.emergency.switch-on').waitFor({ state: 'detached' })
})
step('somebody leaves, in one dialog', 'owner', async (p, _, people) => {
  await p.goto(`${d.url}/settings/members`); await act(p, 'settings.members.options-for').first().click(); await act(p, 'settings.members.deactivate').click(); await p.getByRole('dialog').getByText('Access tokens (1)').waitFor(); await shot(p, 'leaver-dialog')
  await act(p, 'settings.leave.to').click(); await p.getByRole('option', { name: /Bob Stone/ }).click()
  await p.setViewportSize({ width: 390, height: 800 }); await fits(p); await shot(p, 'leaver-dialog-phone'); await p.setViewportSize({ width: 1360, height: 900 }); await shot(p, 'leaver-dialog-to')
  await act(p, 'settings.leave.end').click(); await act(p, 'settings.leave.done').waitFor(); await shot(p, 'leaver-done')
  is((await people.ann.evaluate(async () => (await fetch('/api/v1/auth/me')).status)) === 401, 'Ann is still in'); is((await status(p, world.link)) === 404, 'her link still opens'); is((await api(people.bob, 'GET', `/r/projects/${world.project}`)).manager_id === people.bob.id, 'Bob has not got the project')
  await act(p, 'settings.leave.undo').click(); await p.waitForTimeout(500); const m = (await api(p, 'GET', '/org/members')).data ?? (await api(p, 'GET', '/org/members')); is(m.find((x) => x.user_id === people.ann.id).active, 'she cannot come back')
})
step('backups and updates', 'owner', async (p) => {
  await p.goto(`${d.url}/settings/server`); await item(p, 'backup').waitFor(); if (db) { sql("delete from core.server_runs; "); await p.reload(); await p.getByText('No backup is known').waitFor(); await shot(p, 'backups-none') }
  if (db) sql("insert into core.server_runs (kind, started_at, finished_at, ok, bytes, detail) values ('backup', now() - interval '5 hours', now() - interval '5 hours', true, 734003200, 'keystead-20261228T001500Z'), ('practice', now() - interval '3 days', now() - interval '3 days', true, null, 'keystead-20261225T001500Z: 1 organisation(s), 52 people and 1840 files could be read')")
  const s = http.createServer((q, r) => { r.setHeader('content-type', 'application/json'); r.end(JSON.stringify({ tag_name: 'v0.9.0', body: 'Boards open faster.\nThe calendar shows public holidays.', html_url: 'https://example.com/releases/0.9.0', published_at: '2026-12-20T09:00:00Z' })) }).listen(8197, '127.0.0.1')
  await p.reload(); if (db) await p.getByText('The last backup is recent').waitFor(); await act(p, 'settings.server.look').click(); await item(p, 'version').getByText(/is out|Tried/).waitFor(); s.close(); await fits(p); await shot(p, 'backups-and-updates'); await p.setViewportSize({ width: 390, height: 800 }); await fits(p); await shot(p, 'backups-phone'); await p.setViewportSize({ width: 1360, height: 900 })
})
run()
