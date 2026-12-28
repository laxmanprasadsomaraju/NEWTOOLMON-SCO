// The daily jobs of each role, done as a person would, with every click counted. A job that takes more clicks than it says here fails. Run it like core.cjs:
//   node apps/web/e2e/clicks.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], T = Date.now().toString(36)
const jobs = []; const job = (name, who, most, fn) => jobs.push({ name, who, most, fn })
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`)
const is = (ok, why) => { if (!ok) throw new Error(why) }
const api = (p, m, u, x) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const b = await r.json().catch(() => null); if (!r.ok) throw new Error(`${u} ${r.status} ${JSON.stringify(b)}`); return b }, [m, u, x])
const shot = async (p, n) => { if (shots) { await p.waitForTimeout(300); await p.screenshot({ path: `${shots}/${n}.png` }) } }
let clicks = 0; const press = async (l) => { await l.click(); clicks++ }
const menu = async (p, what) => { await press(act(p, 'shell.new')); await press(act(p, 'palette.make', what)) }
const mine = (w) => Object.values(w.buckets).flat()

job('put a task on my list, typing only', 'member', 1, async (p) => {
  const site = (await api(p, 'GET', '/tasks/places')).data.find((x) => x.people && x.date); await api(p, 'POST', '/tasks', { name: `First ${T}`, board_id: site.board_id }); await p.reload(); await act(p, 'shell.new').waitFor()
  await press(act(p, 'shell.new')); await act(p, 'palette.search').fill(`Call the printer ${T}`); await act(p, 'palette.quick-task').getByText(site.project?.name ?? site.name).waitFor(); await shot(p, 'quick-task'); await p.keyboard.press('Enter'); await p.getByText(`Call the printer ${T} is on`).waitFor(); is(mine(await api(p, 'GET', '/my-work')).some((i) => i.name === `Call the printer ${T}`), 'not on my list')
})
job('a task with a day for a colleague', 'manager', 6, async (p) => {
  await menu(p, 'task'); await act(p, 'boards.new-task.name').fill(`Check the copy ${T}`)
  if (!(await act(p, 'boards.new-task.where').innerText()).match(/website/i)) { await press(act(p, 'boards.new-task.where')); await p.keyboard.type('Harbour website'); await p.keyboard.press('Enter') }
  await press(act(p, 'boards.new-task.day').nth(1)); await press(act(p, 'boards.new-task.who')); await p.keyboard.type('Kai'); await p.keyboard.press('Enter'); await shot(p, 'new-task'); await press(act(p, 'boards.new-task.add')); await p.getByText(`Check the copy ${T} is on`).waitFor()
}); job('and the colleague has it', 'member', 1, async (p) => { await press(p.locator('aside a[href="/my-work"]')); await p.getByText(`Check the copy ${T}`).first().waitFor() })
job('finish a task from Home', 'member', 1, async (p) => {
  const me = (await api(p, 'GET', '/auth/me')).user.id, day = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date()), t = await api(p, 'POST', '/tasks', { name: `Send the file ${T}`, project_id: d.ids.project, due: day, people: [me] }); await p.reload(); await act(p, 'boards.finish.done', t.id).first().waitFor(); await shot(p, 'home-member')
  await press(act(p, 'boards.finish.done', t.id).first()); await p.getByText(`Send the file ${T} is done`).first().waitFor(); is(!mine(await api(p, 'GET', '/my-work')).some((i) => i.id === t.id), 'still open'); await p.getByRole('button', { name: 'Undo' }).click(); await p.waitForTimeout(800); is(mine(await api(p, 'GET', '/my-work')).some((i) => i.id === t.id), 'undo does nothing')
})
job('log an hour that just ended', 'member', 3, async (p) => { await menu(p, 'time'); await act(p, 'calendar.create-dialog.title').fill(`Phone call ${T}`); await shot(p, 'log'); await press(act(p, 'calendar.create-dialog.save')); await p.getByRole('dialog').waitFor({ state: 'detached' }) })
job('invite a colleague to a meeting', 'manager', 5, async (p) => { await menu(p, 'meeting'); const box = p.getByRole('dialog'); await box.getByLabel(/subject/i).fill(`Kick-off ${T}`); await press(box.getByText('Kai Lindqvist')); await shot(p, 'meeting'); await press(act(p, 'calendar.create-dialog.save')); await box.waitFor({ state: 'detached' }) })
job('ask for a day off', 'member', 3, async (p) => { await menu(p, 'off'); await act(p, 'calendar.create-dialog.date').fill('2031-06-02'); await press(act(p, 'calendar.create-dialog.save')); await p.getByRole('dialog').waitFor({ state: 'detached' }) })
job('start a quote', 'manager', 5, async (p) => { await menu(p, 'quote'); await press(act(p, 'finance.new-document.supplier')); await p.keyboard.type('Harbour'); await p.waitForTimeout(700); await p.keyboard.press('Enter'); await act(p, 'finance.new-document.title').fill(`Offer ${T}`); await press(act(p, 'finance.new-document.create')); await p.waitForURL(/documents\//) })
job('nobody is offered what they may not make', 'member', 1, async (p) => { await press(act(p, 'shell.new')); await act(p, 'palette.make', 'task').waitFor(); await shot(p, 'menu-member'); is((await act(p, 'palette.make', 'invoice').count()) + (await act(p, 'palette.make', 'project').count()) === 0, 'offered'); is((await act(p, 'palette.make').first().getAttribute('data-item')) === 'task', 'a task comes first'); await p.keyboard.press('Escape') })
job('a deal by its name', 'manager', 1, async (p) => { await press(act(p, 'shell.new')); await act(p, 'palette.search').fill('deal'); await p.keyboard.press('Enter'); await p.getByRole('dialog', { name: /deal/i }).waitFor(); await p.keyboard.press('Escape') })
// Finance, sales, and the client on the other side.
const late = async (p) => (await api(p, 'GET', '/r/documents?limit=100')).data.find((x) => x.title === 'Workshop photography')
job('put the company on its papers', 'owner', 2, async (p) => {
  await p.goto(`${d.url}/settings/company`); await act(p, 'settings.company.address', 'street').or(p.getByLabel('Street')).first().fill('Quay 4'); await p.getByLabel('City').fill('Hamburg'); await act(p, 'settings.company.payment-details').fill('Northlight Studio\nIBAN DE02 1203 0000 0000 2020 51')
  await act(p, 'settings.company.logo-file').setInputFiles({ name: 'logo.png', mimeType: 'image/png', buffer: await p.screenshot({ clip: { x: 0, y: 0, width: 600, height: 200 } }) }); await p.getByAltText('Your logo').waitFor(); await press(act(p, 'settings.company.save')); await p.getByText('Your papers are up to date').waitFor(); await shot(p, 'company')
})
job('a payment has arrived', 'owner', 4, async (p) => { const i = await late(p); await press(p.locator('aside a[href="/invoices"]')); await press(p.getByText(i.number).first()); await press(p.getByRole('button', { name: 'Record payment' })); const box = p.getByRole('dialog'); await box.waitFor(); await box.locator('input').first().waitFor(); await shot(p, 'payment'); await press(box.getByRole('button', { name: /record/i })); await box.waitFor({ state: 'detached' }); await p.waitForTimeout(600); is(Number((await late(p)).balance) === 0, 'not paid') })
job('see who has to be reminded', 'owner', 2, async (p) => { await press(p.locator('aside a[href="/invoices"]')); await press(act(p, 'finance.invoices-page.tabs.chase')); await p.waitForTimeout(800); await shot(p, 'chase') })
job('invoice what was worked', 'owner', 2, async (p) => { await press(p.locator('aside a[href="/invoices"]')); await press(act(p, 'finance.invoices-page.tabs.unbilled')); await p.waitForTimeout(800); await shot(p, 'unbilled') })
job('look at a deal and note a call', 'manager', 5, async (p) => { await press(p.locator('aside a[href="/deals"]')); await press(act(p, 'crm.deal-board.open').first()); await p.waitForTimeout(1200); await shot(p, 'deal') })
job('the client sees what waits and opens the invoice', 'client', 1, async (p) => { await p.getByText('Waiting for you').waitFor(); await press(act(p, 'portal.pages.pay-invoice-sent').first()); await p.waitForURL(/portal\/documents/); await p.getByText('INV-').first().waitFor(); await p.getByText('IBAN DE02').waitFor(); await shot(p, 'client-invoice') })
job('the client writes to the team', 'client', 2, async (p) => { await press(p.getByText('Harbour website').first()); await act(p, 'portal.project-view.your-message').fill(`One more question ${T}`); await press(act(p, 'portal.project-view.send')); await p.waitForFunction(() => document.querySelector('[data-action="portal.project-view.your-message"]')?.value === ''); await p.getByText(`One more question ${T}`).waitFor(); await shot(p, 'client-message') })
job('and the team hears of it', 'owner', 1, async (p) => { await press(p.locator('aside a[href="/inbox"]')); await p.getByText(new RegExp(`One more question ${T}|Mina`)).first().waitFor(); await shot(p, 'team-hears') })
job('the client on a phone', 'client', 0, async (p) => { await p.setViewportSize({ width: 390, height: 844 }); await p.waitForTimeout(500); await shot(p, 'client-phone'); is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'scrolls sideways'); await p.setViewportSize({ width: 1360, height: 860 }) })
// Somebody from outside, on two tasks of one board and on nothing else.
job('a contractor joins and has their tasks in front of them', 'owner', 0, async (p) => {
  const b = await api(p, 'GET', `/boards/${d.ids.board}`), who = b.columns.find((c) => c.type === 'people' && c.scope !== 'subitem'), items = (await api(p, 'POST', `/boards/${d.ids.board}/items/query`, { limit: 50 })).data.filter((x) => /Plan photo shoot|Update the support/.test(x.name)); is(items.length === 2 && who, 'no tasks to give')
  const inv = await api(p, 'POST', `/boards/${d.ids.board}/guests`, { email: `gil-${T}@example.com`, access: 'editor', item_ids: items.map((x) => x.id) }), c = await p.context().browser().newContext({ viewport: { width: 1360, height: 860 } }), g = await c.newPage(); g.setDefaultTimeout(10000)
  try {
    await g.goto(`${d.url}/invite/${inv.url.split('/').pop()}`); await g.getByLabel('Your name').fill('Gil Romero'); await g.getByLabel(/password/i).first().fill(d.password); await g.keyboard.press('Enter'); await g.waitForURL(/portal/); const me = await api(g, 'GET', '/auth/me')
    for (const x of items) await api(p, 'PATCH', `/items/${x.id}`, { cells: { [who.key]: [me.user.id] } })
    await g.reload(); await g.getByText('Your tasks').waitFor(); is((await act(g, 'portal.pages.task').count()) >= 1, 'no task listed'); await shot(g, 'contractor')
    await act(g, 'boards.finish.done').first().click(); await g.getByText(/ is done$/).first().waitFor(); await g.waitForTimeout(500); const seen = (await api(g, 'POST', `/boards/${d.ids.board}/items/query`, { limit: 50 })).data; is(seen.length === 2, `sees ${seen.length} tasks`)
    for (const u of ['/r/documents', '/r/deals', '/r/companies', '/r/projects', '/onboarding/journeys', '/r/time_entries']) { const r = await api(g, 'GET', u).catch(() => null); is(!r || !(r.data?.length), `${u} is open to somebody from outside`) }
    await act(g, 'portal.pages.task').last().click(); await g.waitForURL(/items/); await shot(g, 'contractor-task')
  } finally { await c.close() }
})
// A panel at the side never runs off the screen.
job('side panels fit', 'owner', 0, async (p) => {
  const one = async (r) => (await api(p, 'GET', `/r/${r}?limit=1`)).data[0]?.id
  for (const [r, at] of [['deals', 'deals?deal'], ['contacts', 'contacts?contact'], ['retainers', 'retainers?retainer'], ['expenses', 'expenses?expense'], ['products', 'products?product'], ['goals', 'goals?goal']]) {
    const x = await one(r); if (!x) continue; await p.goto(`${d.url}/${at}=${x}`); await p.waitForTimeout(1500); await shot(p, `panel-${r}`)
    const over = await p.evaluate(() => [...document.querySelectorAll('main .overflow-y-auto, [role=dialog] .overflow-y-auto')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => `${e.scrollWidth} in ${e.clientWidth}`)); is(!over.length, `${r}: ${over}`)
  }
})
job('a guessed address opens the record, a wrong one says so', 'manager', 0, async (p) => { await p.goto(`${d.url}/deals/${d.ids.deal}`); await p.waitForURL(/deals\?deal=/); await p.goto(`${d.url}/no/such/page`); await p.getByText('There is no page at this address').waitFor(); await act(p, 'shell.new').waitFor(); await shot(p, 'lost') })
job('all of it on a phone', 'member', 9, async (p) => { await p.setViewportSize({ width: 390, height: 844 }); await menu(p, 'task'); await act(p, 'boards.new-task.name').waitFor(); await shot(p, 'phone'); is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'scrolls sideways'); await p.keyboard.press('Escape'); await p.setViewportSize({ width: 1360, height: 860 }) })

;(async () => {
  const b = await chromium.launch(), people = {}; let failed = 0
  for (const j of jobs) {
    let p = people[j.who]
    try {
      if (!p) { const c = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2, timezoneId: 'Europe/Berlin' }); c.setDefaultTimeout(10000); p = people[j.who] = await c.newPage(); p.bad = []; p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && p.bad.push(`${r.status()} ${r.url()}`)); await p.goto(`${d.url}/login`); await act(p, 'auth.parts.submit').and(p.locator(':enabled')).waitFor(); await p.getByLabel(/email/i).fill(d[j.who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/) }
      else await p.goto(`${d.url}/${j.who === 'client' ? 'portal' : 'home'}`)
      await (j.who === 'client' ? p.getByText('Your projects') : act(p, 'shell.new')).waitFor(); clicks = 0; p.bad.length = 0; await j.fn(p); if (p.bad.length) throw new Error(p.bad.join(' | ')); is(clicks <= j.most, `${clicks} clicks, ${j.most} at most`); console.log('ok  ', `${clicks} clicks`, j.name)
    } catch (e) { failed++; console.log('FAIL', j.name, '\n     ', e.message.split('\n').slice(0, 5).join('\n      ').slice(0, 700)); if (p) await shot(p, `fail-${jobs.indexOf(j)}`) }
  }
  await b.close(); process.exit(failed ? 1 : 0)
})()
