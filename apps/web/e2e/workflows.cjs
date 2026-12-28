// Workflows, approvals, alerts and personal delivery in a real browser. Run it like core.cjs:
//   node apps/web/e2e/workflows.cjs demo.json [screenshot-dir]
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
const phone = { width: 390, height: 844 }, flow = {}
const pick = async (p, box, label, option) => { await box.getByLabel(label, { exact: true }).click(); await p.getByRole('option', { name: option }).first().click() }
const add = async (p, at, type) => { await p.locator(`[data-item="${at}"][aria-label="Add a step here"]`).click(); await p.getByRole('dialog').locator(`[data-item="${type}"]`).click(); await p.getByRole('dialog').waitFor({ state: 'hidden' }) }
const saved = (p) => p.getByText(/^(Draft saved|Unpublished changes saved)$/).waitFor()

step('a workflow is built by hand and published', 'owner', async (p) => {
  await p.goto(`${d.url}/automations`); await p.getByRole('heading', { name: 'Automate' }).waitFor(); await p.getByRole('main').getByRole('button', { name: 'New', exact: true }).click(); await p.getByRole('menuitem', { name: /^Workflow/ }).click()
  let f = p.getByRole('dialog', { name: 'New workflow' }); await f.getByLabel('Name').fill('Review before launch'); await pick(p, f, 'Board', /Studio tasks/); await f.getByRole('button', { name: 'Open the builder' }).click(); await p.waitForURL(/automations\/[0-9a-f-]{36}/); flow.hand = p.url().split('/').pop()
  await p.locator('[data-node][data-item="trigger-0"]').click(); await p.getByRole('dialog').locator('[data-item="item_created"]').click()
  await add(p, 'top-flow-0', 'approval'); const side = p.getByRole('complementary', { name: 'Ask for approval' }); await side.getByLabel(/^Question/).fill('May “{item.name}” go live?')
  await side.locator('[data-action="automations.step-field.choose-people"]').first().click(); await p.getByRole('option', { name: 'Ada Moreno' }).click(); await p.keyboard.press('Escape')
  await add(p, 'approval-approved-0', 'post_update'); await p.getByRole('complementary', { name: 'Post a comment' }).getByRole('textbox').first().fill('Approved by {approval.by}.')
  await add(p, 'approval-declined-0', 'post_update'); await p.getByRole('complementary', { name: 'Post a comment' }).getByRole('textbox').first().fill('Not yet: {approval.note}')
  await saved(p); await p.getByRole('button', { name: 'Publish' }).click(); f = p.getByRole('dialog'); await f.getByRole('heading', { name: 'Publish and switch on?' }).waitFor(); await f.getByRole('button', { name: 'Publish' }).click(); await p.locator('#main').getByText('Live, version 1').waitFor(); await p.getByRole('button', { name: /^Review before launch/ }).first().waitFor(); is(!(await p.getByRole('button', { name: /^Live, version/ }).count()), 'the tab is named after the status'); await fits(p)
})
step('a test shows the way and changes nothing', 'owner', async (p) => {
  const before = (await api(p, 'GET', '/workflow-approvals?status=pending')).total; await p.getByRole('button', { name: 'Test' }).click(); const f = p.getByRole('dialog'); await f.getByLabel('Item', { exact: true }).click(); await p.getByRole('option').first().click()
  await f.getByLabel(/^Answer to/).click(); await p.getByRole('option', { name: 'Declined' }).click(); await f.getByRole('button', { name: 'Test' }).click(); await f.getByText('It gets to the end.').waitFor(); is(await f.locator('li[data-item="post_update_2"]').count(), 'the declined path was not taken'); is((await api(p, 'GET', '/workflow-approvals?status=pending')).total === before, 'a test asked someone')
})
step('problems are named and lead to the step', 'owner', async (p) => {
  await p.goto(`${d.url}/automations/${flow.hand}`); await add(p, 'top-flow-1', 'notify'); await saved(p); await p.getByRole('button', { name: 'Publish' }).click(); const f = p.getByRole('dialog', { name: 'Not ready yet' }); await f.waitFor(); await f.locator('li button').first().click(); await p.getByRole('complementary', { name: /notif/i }).waitFor()
  await p.getByRole('button', { name: 'More', exact: true }).click(); await p.getByRole('menuitem', { name: 'Discard changes' }).click(); await p.getByRole('dialog').getByRole('button', { name: 'Discard changes' }).click(); await p.locator('[data-node][data-item="notify"]').waitFor({ state: 'detached' })
})
step('the keyboard reaches every step', 'owner', async (p) => {
  await p.locator('[data-node]').first().focus(); const seen = []; for (let i = 0; i < 6; i++) { seen.push(await p.evaluate(() => document.activeElement?.dataset.item)); await p.keyboard.press('ArrowDown') }
  is(['trigger-0', 'approval', 'post_update', 'post_update_2'].every((x) => seen.includes(x)), `went through ${seen}`)
})
step('someone is asked and answers in the inbox', 'manager', async (p, page) => {
  const owner = await page('owner'), item = await api(owner, 'POST', `/boards/${ids.board}/items`, { name: 'Spring campaign' }); flow.item = item.id
  const ask = await until(async () => (await api(p, 'GET', '/workflow-approvals?status=pending')).data[0], 'nobody was asked'); flow.ask = ask.id
  await p.goto(`${d.url}/home`); await p.getByText('May “Spring campaign” go live?').first().waitFor(); await p.goto(`${d.url}/inbox?tab=approvals&approval=${ask.id}`); const row = p.locator(`[data-item="w${ask.id}"]`); await row.waitFor(); await row.getByRole('button', { name: 'Reject' }).click()
  await p.getByLabel('Reason').fill('Prices are missing'); await p.getByRole('dialog').getByRole('button', { name: 'Reject' }).click(); await row.waitFor({ state: 'detached' }); await p.getByText('declined').first().waitFor()
  await until(async () => (await api(owner, 'GET', `/updates?object_type=item&object_id=${item.id}`)).data.some((u) => u.body_text === 'Not yet: Prices are missing'), 'the declined path did not run')
})
step('a run is read step by step', 'owner', async (p) => {
  await p.goto(`${d.url}/automations?tab=runs&of=${flow.hand}`); await p.getByRole('button', { name: /Spring campaign/ }).first().click(); const f = p.getByRole('dialog'); await f.getByText('Not yet: Prices are missing').first().waitFor().catch(() => f.locator('li[data-item="post_update_2"]').waitFor()); is((await f.locator('ol > li').count()) >= 2, 'steps are missing')
})
step('an earlier version comes back as a draft', 'owner', async (p) => {
  await p.goto(`${d.url}/automations/${flow.hand}`); await p.getByRole('button', { name: 'More', exact: true }).click(); await p.getByRole('menuitem', { name: 'Versions' }).click(); const f = p.getByRole('dialog', { name: 'Versions' }); await f.getByText('Version 1 (published)').waitFor(); await f.getByRole('button', { name: 'Bring back as a draft' }).click(); await f.waitFor({ state: 'hidden' }); is(await p.getByRole('button', { name: 'Publish' }).isEnabled(), 'there is nothing to publish')
})
step('every template opens as a draft', 'owner', async (p) => {
  await p.goto(`${d.url}/automations?tab=templates`); await p.getByRole('heading', { name: 'Workflows' }).waitFor(); const { templates } = await api(p, 'GET', '/automations/catalog'); is(templates.length >= 8, `${templates.length} templates`)
  for (const t of templates) {
    await p.goto(`${d.url}/automations?tab=templates`); await p.locator(`button[data-item="${t.key}"]`).click(); const f = p.getByRole('dialog'); const board = f.getByLabel(/^Board/); if (await board.count()) { await board.click(); await p.getByRole('option', { name: /Studio tasks/ }).click() }
    await f.getByRole('button', { name: 'Open the builder' }).click(); await p.waitForURL(/automations\/[0-9a-f-]{36}/); await p.locator('[data-node]').nth(2).waitFor(); is(!(await p.getByText('No longer available').count()), `${t.key} has an unknown step`); await fits(p); if (t.key === 'expense_approval') flow.big = p.url(); if (shots) await p.screenshot({ path: `${shots}/template-${t.key}.png`, fullPage: true })
  }
})
step('the builder works on a phone', ['owner', phone], async (p) => {
  await p.goto(flow.big ?? `${d.url}/automations/${flow.hand}`); await p.locator('[data-node]').nth(2).waitFor(); await fits(p); await p.locator('[data-node]').nth(2).click(); await p.getByRole('dialog').waitFor(); await fits(p)
})
step('every kind of step has its form', 'owner', async (p) => {
  const c = await api(p, 'GET', '/automations/catalog'), left = []
  for (const [name, board, trigger] of [['On a board', ids.board, { type: 'item_created' }], ['On deals', undefined, { type: 'record_changed', resource: 'deals' }]]) {
    const w = await api(p, 'POST', '/automations', { name, kind: 'workflow', board_id: board, folder: 'Trials', draft: { triggers: [trigger], conditions: {}, flow: [], settings: {} } }); await p.goto(`${d.url}/automations/${w.id}`); await p.locator('[data-node]').first().click(); await p.getByRole('complementary').last().waitFor()
    for (const s of [...c.flow, ...c.actions]) { await add(p, 'top-flow-0', s.type); await p.getByRole('complementary', { name: s.label, exact: true }).waitFor(); if (p.bad.length) { left.push(`${s.type}: ${p.bad.join()}`); p.bad.length = 0 } }
    await saved(p); is((await api(p, 'GET', `/automations/${w.id}`)).draft.flow.length === c.flow.length + c.actions.length, 'steps were lost')
  }
  is(!left.length, left.join('; '))
})
step('a simple automation becomes a workflow', 'owner', async (p) => {
  await p.goto(`${d.url}/automations`); await p.getByRole('button', { name: 'Options for Tell Ada when work is done' }).click(); await p.getByRole('menuitem', { name: 'Turn into a workflow' }).click(); await p.waitForURL(/automations\/[0-9a-f-]{36}/); await p.locator('[data-node]').filter({ hasText: 'Ada Moreno' }).waitFor()
})
step('an alert is set up from a suggestion', 'member', async (p) => {
  await p.goto(`${d.url}/automations?tab=alerts`); await p.getByRole('button', { name: 'New alert' }).click(); const f = p.getByRole('dialog', { name: 'New alert' }); await f.getByLabel('Name').fill('New tasks'); await f.getByLabel('Watch').click(); await p.getByRole('option', { name: /Studio tasks/ }).click(); await f.getByRole('button', { name: 'Create alert' }).click(); await f.waitFor({ state: 'hidden' }); await p.getByText('Something new in Studio tasks').waitFor()
})
step('a figure can be looked at before saving', 'owner', async (p) => {
  await p.goto(`${d.url}/automations?tab=alerts`); await p.locator('button[data-item="A project nears its budget"]').click(); const f = p.getByRole('dialog', { name: 'New alert' }); await f.getByLabel('Limit').fill('1'); await f.getByLabel(/Quiet until/).fill(''); await f.getByRole('button', { name: 'What would it say now?' }).click(); await f.getByText(/of \d+ would be reported now/).waitFor(); await f.getByRole('button', { name: 'Create alert' }).click(); await f.waitFor({ state: 'hidden' }); await p.getByText(/Budget used is above 1%/).waitFor()
})
step('the alert arrives and explains itself', 'member', async (p, page) => {
  await api(await page('owner'), 'POST', `/boards/${ids.board}/items`, { name: 'Order signage' }); await until(async () => (await api(p, 'GET', '/notifications?limit=20')).data.some((n) => /Order signage/.test(`${n.title} ${n.body}`)), 'the alert did not come')
  await p.goto(`${d.url}/inbox`); const row = p.locator('li[data-item]').filter({ hasText: 'Order signage' }); await row.getByRole('button', { name: 'Why did I get this?' }).click(); await p.getByRole('button', { name: 'Stop this alert for me' }).click(); await p.getByText('Done. You can change it back').waitFor()
})
step('people choose what reaches them and when', 'member', async (p) => {
  await p.goto(`${d.url}/settings/notifications`); await p.getByLabel('Comments by email', { exact: true }).click(); await p.getByRole('option', { name: 'In the digest' }).click(); await p.getByRole('switch', { name: 'Keep quiet outside working hours' }).click(); await p.getByLabel('Quiet from').waitFor(); await p.getByLabel('Pause all email').click(); await p.getByRole('option', { name: 'For a week' }).click(); await p.getByText(/Paused until/).waitFor()
  await until(async () => { const s = await api(p, 'GET', '/notification-settings'); return s.quiet.on && s.pause_until && s.kinds.find((k) => k.key === 'comment').email === 'digest' }, 'it was not kept', 5000); await fits(p)
})
step('nothing scrolls sideways on a phone', ['member', phone], async (p) => { for (const u of ['automations?tab=alerts', 'automations?tab=runs', 'automations?tab=templates', 'inbox', 'settings/notifications']) { await p.goto(`${d.url}/${u}`); await p.getByRole('heading').first().waitFor(); await p.waitForTimeout(400); await fits(p) } })
step('a broken unsubscribe link says so', 'owner', async (p) => { await p.goto(`${d.url}/unsubscribe/nonsense`); await p.getByText('This link doesn’t work').or(p.getByText("This link doesn't work")).waitFor() })
run()
