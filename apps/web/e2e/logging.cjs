// From a project to approved hours, as the three people who take part. Run it like core.cjs:
//   (with new demo data each time: at the end the week is approved, and closed)
//   node apps/web/e2e/logging.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const call = (p, m, u, x) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return { status: r.status, body: await r.json().catch(() => null) } }, [m, u, x])
const api = async (p, m, u, x) => { const r = await call(p, m, u, x); if (r.status >= 400) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(r.body)}`); return r.body }
const is = (ok, why) => { if (!ok) throw new Error(why) }
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`)
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
let at = 0; const shot = async (p, name) => { if (shots) { await p.waitForTimeout(350); await p.screenshot({ path: `${shots}/${String(++at).padStart(2, '0')}-${name}.png` }) } }
const ZONE = 'Europe/Berlin', dayIn = (z, at = Date.now()) => new Intl.DateTimeFormat('en-CA', { timeZone: z }).format(at)
const day = (n) => new Date(Date.parse(dayIn(ZONE)) + n * 864e5).toISOString().slice(0, 10), since = (new Date(day(0)).getUTCDay() + 6) % 7, monday = day(-since), run = Date.now().toString(36), name = `Harbour app ${run}`, PLAN = 'Draft the rollout plan', TALK = 'Interview shop owners'
const made = {}; const cell = (p, row, on) => p.locator('tbody tr').filter({ hasText: row }).first().locator(`input[data-col="${on}"]`)
const run_ = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2, timezoneId: ZONE }); c.setDefaultTimeout(12000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200)))
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/)
    return (people[who] = p)
  }
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ').slice(0, 900)); if (p) await shot(p, `fail-${s.name.replace(/\W+/g, '-')}`) }
  }
  await b.close(); process.exit(failed ? 1 : 0)
}

step('a manager sets up the project and hands out its tasks', 'manager', async (p, page) => {
  const me = (await api(p, 'GET', '/auth/me')).user.id, mia = (made.mia = (await api(await page('member'), 'GET', '/auth/me')).user.id); const boards = await api(p, 'GET', `/boards/${d.ids.board}`), ws = boards.board.workspace_id
  const made_ = await api(p, 'POST', '/boards', { name, workspace_id: ws }), board = (made_.board ?? made_).id, full = await api(p, 'GET', `/boards/${board}`); let who = full.columns.find((c) => c.type === 'people'), due = full.columns.find((c) => c.type === 'date')
  if (!who) who = await api(p, 'POST', `/boards/${board}/columns`, { name: 'Who', type: 'people' }); if (!due) due = await api(p, 'POST', `/boards/${board}/columns`, { name: 'Due', type: 'date' })
  const project = (made.project = await api(p, 'POST', '/r/projects', { name, company_id: d.ids.company, board_id: board, manager_id: me, billing: 'time_materials', budget_hours: 60, start_date: monday, due_date: day(30), status: 'active' }))
  for (const [n, to] of [[PLAN, mia], [TALK, mia], ['Only for the manager', me]]) await api(p, 'POST', `/boards/${board}/items`, { name: n, group_id: full.groups[0].id, cells: { [who.key]: [{ id: to }], [due.key]: { date: day(n === PLAN ? -2 : 4) } } })
  await api(p, 'POST', '/r/project_members', { project_id: project.id, user_id: mia }); await p.goto(`${d.url}/projects/${project.id}`); await p.getByText('Hours left').first().waitFor(); await p.getByText('Late tasks').first().waitFor(); await shot(p, 'project')
})
step('a target for everybody, seen by the person it is for', 'manager', async (p, page) => {
  await p.goto(`${d.url}/settings/targets`); await act(p, 'settings.targets.change').first().click(); await act(p, 'settings.targets.pct').fill('70'); await shot(p, 'target'); await act(p, 'settings.targets.save').click(); await act(p, 'settings.targets.pct').waitFor({ state: 'detached' })
  const m = await page('member'); is((await call(m, 'POST', '/r/utilisation_targets', { user_id: made.mia, pct: 1 })).status === 403, 'a member can set a target')
})
step('the manager books the consultant for half their time', 'manager', async (p) => {
  const from = day(7 - since), to = day(11 - since); await p.goto(`${d.url}/planner`); await act(p, 'planner.planner-page.new-booking').click()
  const pick = async (id, text) => { await act(p, `planner.booking-dialog.${id}`).first().click(); await p.keyboard.type(text); await p.getByRole('option', { name: text }).first().click() }
  await pick('project', name); await pick('person', 'Kai'); await act(p, 'planner.booking-dialog.from').fill(from); await act(p, 'planner.booking-dialog.to').fill(to); await act(p, 'planner.booking-dialog.measure').first().click(); await p.getByRole('option', { name: '% of a day' }).click(); await act(p, 'planner.booking-dialog.hours-a-day').fill('50')
  await p.getByText('5 working days').waitFor(); await shot(p, 'booking'); await act(p, 'planner.booking-dialog.save-changes').click(); await p.getByRole('dialog').waitFor({ state: 'detached' })
  const l = (await api(p, 'GET', `/r/bookings?filter=${encodeURIComponent(JSON.stringify({ field: 'project_id', op: 'eq', value: made.project.id }))}`)).data; is(l.length === 1 && l[0].measure === 'share' && Number(l[0].share) === 50 && l[0].user_id === made.mia, JSON.stringify(l))
})
step('the consultant opens the timesheet, finds the tasks and logs in two clicks and a time', 'member', async (p) => {
  await p.goto(`${d.url}/time`); await p.getByText(PLAN).first().waitFor(); await p.getByText(TALK).first().waitFor(); is(!(await p.getByText('Only for the manager').count()), 'somebody else’s task is offered'); await shot(p, 'timesheet')
  await cell(p, PLAN, monday).click(); await act(p, 'time.log-box.time').fill('2:30'); await act(p, 'time.log-box.note').fill('Outline and dates'); await shot(p, 'log-box'); await act(p, 'time.log-box.save').click(); await p.waitForFunction(() => [...document.querySelectorAll('input[data-col]')].some((i) => i.value === '2:30'))
})
step('with the keyboard alone, and straight into the grid', 'member', async (p) => {
  const c = cell(p, TALK, monday); await c.focus(); await p.keyboard.type('1.5'); const saved = p.waitForResponse((r) => /\/time/.test(r.url()) && r.request().method() !== 'GET'); await p.keyboard.press('Enter'); is((await saved).ok(), 'not saved'); await p.waitForFunction(() => [...document.querySelectorAll('input[data-col]')].some((i) => i.value === '1:30')); await c.focus(); await p.keyboard.press('F2'); await act(p, 'time.log-box.time').or(act(p, 'time.log-box.entry')).first().waitFor(); await p.keyboard.press('Escape')
  const w = await api(p, 'GET', `/time/week?start=${monday}`), row = w.rows.find((r) => r.item?.name === TALK); is(row.days[monday].minutes === 90, `logged ${JSON.stringify(row.days)}`); is(row.project.id === made.project.id, 'not on the project')
})
step('on a phone, one day at a time', 'member', async (p) => {
  await p.setViewportSize({ width: 390, height: 844 }); try { await p.goto(`${d.url}/time`); await p.getByText(PLAN).first().waitFor(); await fits(p); await act(p, 'time.week-grid.day', monday).click(); await shot(p, 'phone'); await cell(p, PLAN, monday).click(); await act(p, 'time.log-box.add-another').or(act(p, 'time.log-box.time')).first().waitFor(); await fits(p); await shot(p, 'phone-box'); await p.keyboard.press('Escape') } finally { await p.setViewportSize({ width: 1360, height: 860 }) }
})
step('a meeting keeps its project when it is logged, and a room is never taken twice', 'member', async (p, page) => {
  const boss = await page('manager'), room = await api(boss, 'POST', '/r/bookable_resources', { name: `Harbour room ${run}`, kind: 'room', seats: 8 }); await p.goto(`${d.url}/calendar?view=day&date=${monday}`); await act(p, 'calendar.calendar-page.new').click(); await p.getByRole('tab', { name: 'Meeting' }).click()
  await act(p, 'calendar.meeting.subject').fill(`Kick-off ${run}`); await act(p, 'calendar.meeting.from').fill('08:00'); await act(p, 'calendar.meeting.to').fill('08:30'); await act(p, 'calendar.meeting.more').click(); await act(p, 'calendar.meeting.resource', room.id).click(); await shot(p, 'meeting'); await act(p, 'calendar.create-dialog.save').click(); await act(p, 'calendar.meeting.subject').waitFor({ state: 'detached' })
  const m = (await api(p, 'GET', `/r/activities?q=${encodeURIComponent(`Kick-off ${run}`)}`)).data[0]; is(m.resource_ids[0] === room.id, 'no room'); await api(p, 'PATCH', `/r/activities/${m.id}`, { project_id: made.project.id, billable: false })
  is((await call(boss, 'POST', '/r/activities', { kind: 'meeting', subject: 'Too late', starts_at: m.starts_at, ends_at: m.ends_at, resource_ids: [room.id] })).status === 409, 'the room was given out twice')
  const s = (await api(p, 'GET', `/time/suggestions?from=${monday}&to=${monday}`)).data.find((x) => x.title === `Kick-off ${run}`); if (s) is(s.project_id === made.project.id && s.billable === false, `the meeting lost what it was about: ${JSON.stringify(s)}`); else is(day(0) === monday, 'the meeting isn’t offered')
  await p.goto(`${d.url}/calendar?view=day&date=${monday}`); /* the last one: "Coming up" beside it can name it too */ await p.getByText(`Kick-off ${run}`).last().click(); await act(p, 'calendar.block-panel.edit').click(); await act(p, 'calendar.meeting.subject').waitFor(); await shot(p, 'meeting-edit'); await p.keyboard.press('Escape')
})
step('a new week has rows at once, before anything is logged', 'member', async (p) => {
  const next = day(21 - since); is(!(await api(p, 'GET', `/time/week?start=${next}`)).rows.some((r) => Object.keys(r.days).length), 'that week has hours'); await p.goto(`${d.url}/time?start=${next}`); const c = cell(p, TALK, next); await c.waitFor(); is(await c.isEnabled(), 'the row can’t be typed in'); await shot(p, 'new-week')
})
step('somebody without work sees where to start, and which day it is at the office', 'member', async (p, page) => {
  const boss = await page('manager'), away = ['Pacific/Kiritimati', 'Pacific/Pago_Pago'].find((z) => dayIn(z) !== dayIn(ZONE)); const c = await boss.context().browser().newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2, timezoneId: away, storageState: await boss.context().storageState() }); c.setDefaultTimeout(12000); const q = await c.newPage()
  try {
    // One hour just before midnight and one just after must ask for the week of the person's own day.
    const asked = q.waitForRequest((r) => /\/time\/week\?/.test(r.url())); await q.goto(`${d.url}/time`); const own = dayIn(away), start = new URL((await asked).url()).searchParams.get('start'); is(start && start <= own && Date.parse(own) - Date.parse(start) < 7 * 864e5, `asked for ${start} on ${own}`)
    await q.getByRole('note').filter({ hasText: ZONE }).waitFor(); await shot(q, 'other-day')
    await q.route(/\/time\/week\?/, async (r) => { const x = await r.fetch(), b = await x.json(); await r.fulfill({ response: x, json: { ...b, rows: [], open: { total: 0, more: 0, hidden: 0, projects: [], clients: [] } } }) }); await q.reload(); await q.getByRole('button', { name: 'Choose a task or project' }).click(); await act(q, 'time.week-grid.project').waitFor(); await shot(q, 'nothing-yet')
  } finally { await c.close() }
  await p.goto(`${d.url}/time`); await p.getByText(PLAN).first().waitFor(); is(!(await p.getByRole('note').filter({ hasText: ZONE }).count()), 'the note shows although the day is the same')
})
step('time off is asked for from the timesheet', 'member', async (p) => {
  await p.goto(`${d.url}/time`); await act(p, 'time.week-grid.time-off').click(); const f = p.getByRole('dialog'); await f.getByLabel(/Start date/).fill(day(21)); await f.getByLabel(/End date/).fill(day(21)); await act(p, 'records.save-changes').click(); await f.waitFor({ state: 'detached' }); is((await api(p, 'GET', '/r/time_off?limit=200')).data.some((x) => x.start_date === day(21) && x.status === 'requested'), 'nothing was asked for')
})
step('the week is handed in', 'member', async (p) => {
  await p.goto(`${d.url}/time`); await act(p, 'time.week-grid.submit-week').click(); await act(p, 'time.submit-dialog.submit').waitFor(); const reason = act(p, 'time.submit-dialog.reason'), note = act(p, 'time.submit-dialog.note'); for (const x of [reason, note]) for (let i = 0; i < (await x.count()); i++) await x.nth(i).fill('Short week'); await shot(p, 'submit'); await act(p, 'time.submit-dialog.submit').click(); await p.getByText('Waiting for approval').waitFor()
})
step('the manager approves and sees the same hours everywhere', 'manager', async (p) => {
  const sheet = (await api(p, 'GET', `/r/timesheets?filter=${encodeURIComponent(JSON.stringify({ field: 'user_id', op: 'eq', value: made.mia }))}`)).data.find((x) => x.status === 'submitted'); is(sheet, 'no timesheet came in'); await api(p, 'POST', `/timesheets/${sheet.id}/approve`, {})
  const f = await api(p, 'GET', `/projects/${made.project.id}/financials`); is(Number(f.actual_hours) === 4, `the project says ${f.actual_hours}`); is(Number(f.left_hours) === 36, `left ${f.left_hours}`); is(f.late_tasks === 1, `late tasks ${f.late_tasks}`)
  const r = await api(p, 'GET', `/reports/time?from=${monday}&to=${day(7)}&group_by=user&project_id=${made.project.id}`); is(Number(r.totals.hours) === 4, 'the report says otherwise'); const u = (await api(p, 'GET', `/reports/utilization?from=${monday}&to=${day(7)}&group_by=user&user_id=${made.mia}`)).rows[0]; is(Number(u.target_pct) === 70, `target ${u.target_pct}`)
  await p.goto(`${d.url}/projects/${made.project.id}`); await p.getByText('Hours left').first().waitFor(); await shot(p, 'project-after'); await p.goto(`${d.url}/planner`); await p.locator('main').getByText('Kai').first().waitFor(); await shot(p, 'planner'); await p.goto(`${d.url}/reports/availability`); await p.getByText('Utilisation ahead').first().waitFor(); await shot(p, 'free-ahead')
})
step('somebody from another project sees nothing of it', 'consultant', async (p) => {
  await p.goto(`${d.url}/time`); await p.locator('main').waitFor(); await p.waitForTimeout(1500); const all = JSON.stringify(await api(p, 'GET', `/time/week?start=${monday}`)); is(!all.includes(name) && !all.includes(PLAN), 'the timesheet names it'); is((await call(p, 'GET', `/r/projects/${made.project.id}`)).status === 404, 'the project opens'); is((await call(p, 'GET', `/time/week?start=${monday}&user_id=${made.mia}`)).status >= 400, 'a colleague’s week opens')
  for (const u of ['/reports/time?group_by=project', '/reports/planned-vs-actual?group_by=project', '/planner?from=' + monday + '&to=' + day(6), `/calendar?from=${monday}&to=${monday}&user_ids=${made.mia}`]) { const r = await call(p, 'GET', u); is(r.status >= 400 || !JSON.stringify(r.body).includes(name), `${u} names the project`) }
})
step('a guest from the client sees no hours, targets or meetings', 'client', async (p) => {
  for (const u of [`/time/week?start=${monday}`, '/time/targets', `/projects/${made.project.id}/financials`, `/calendar?from=${monday}&to=${monday}`, '/reports/time', `/calendar/resources?start=${monday}T08:00:00Z&end=${monday}T09:00:00Z`, '/planner?from=' + monday + '&to=' + day(6)]) { const r = await call(p, 'GET', u); is(r.status >= 400 || !new RegExp(`${run}|${PLAN}`).test(JSON.stringify(r.body)), `${u} → ${r.status} ${JSON.stringify(r.body).slice(0, 200)}`) }
})
run_()
