// A Monday with the bank: a statement, paying suppliers, a client's account, tax and a drive. Run it like core.cjs:
//   node apps/web/e2e/banking.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const call = (p, m, u, x) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return { status: r.status, body: await r.json().catch(() => null) } }, [m, u, x])
const api = async (p, m, u, x) => { const r = await call(p, m, u, x); if (r.status >= 400) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(r.body)}`); return r.body }
const is = (ok, why) => { if (!ok) throw new Error(why) }
const act = (p, id, item) => p.locator(`[data-action="${id}"]${item ? `[data-item="${item}"]` : ''}`)
const fits = async (p, where) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), `${where} scrolls sideways`)
let at = 0; const shot = async (p, name) => { if (shots) { await p.waitForTimeout(400); await p.screenshot({ path: `${shots}/${String(++at).padStart(2, '0')}-${name}.png` }) } }
const day = (n) => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10), dmy = (n) => day(n).split('-').reverse().join('.'), run = Date.now().toString(36).toUpperCase(), made = {}
const row = (p, text) => p.locator('li[data-item]').filter({ hasText: text }).first()
const main = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2, acceptDownloads: true }); c.setDefaultTimeout(15000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`))
    await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL((u) => !u.pathname.startsWith('/login'))
    return (people[who] = p)
  }
  for (const s of steps) { let p; try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ')); if (p && shots) await p.screenshot({ path: `${shots}/fail-${failed}.png` }).catch(() => {}) } }
  await b.close(); process.exit(failed ? 1 : 0)
}
const doc = async (p, kind, company, net, more = {}) => { const r = await api(p, 'POST', '/r/documents', { kind, company_id: company, currency: 'EUR', ...more }); await api(p, 'PUT', `/documents/${r.id}/lines`, [{ name: kind === 'bill' ? 'Printing' : 'Workshop', quantity: 1, unit_price: net, tax_rate: 20 }]); return kind === 'bill' ? r : api(p, 'POST', `/documents/${r.id}/send`, { silent: true }) }

step('invoices to find again', 'owner', async (p) => {
  made.co = await api(p, 'POST', '/r/companies', { name: `Lantern Museum ${run}`, email: 'accounts@lantern.example' }); made.sup = await api(p, 'POST', '/r/companies', { name: `Quill Print ${run}`, kind: 'supplier' })
  made.a = await doc(p, 'invoice', made.co.id, 1000); made.b = await doc(p, 'invoice', made.co.id, 250); made.c = await doc(p, 'invoice', made.co.id, 400); is(made.a.number && Number(made.a.total) === 1200, JSON.stringify(made.a).slice(0, 200))
})
step('a bank account and its first statement', 'owner', async (p) => {
  const has = (await api(p, 'GET', '/bank/accounts')).data.length; await p.goto(`${d.url}/bank`)
  if (!has) { await act(p, 'finance.bank-page.add-account').click(); await p.getByLabel(/^Name/).fill('Main account'); await p.getByLabel(/^Iban/i).fill('DE89 3704 0044 0532 0130 00'); await api(p, 'GET', '/bank/accounts'); await shot(p, 'add-account'); await p.keyboard.press('Escape'); await api(p, 'POST', '/r/bank_accounts', { name: 'Main account', iban: 'DE89370400440532013000', currency: 'EUR', is_default: true, active: true, holder: 'Harbour Consulting' }); await p.reload() }
  const text = `Buchungstag;Name;Verwendungszweck;Betrag\n${dmy(-2)};Lantern Museum ${run};${made.a.number} workshop;1.200,00\n${dmy(-2)};Lantern Museum ${run};${made.b.number} and ${made.c.number};780,00\n${dmy(-1)};Cloudbox ${run};Subscription ${run};-19,00\n${dmy(-1)};Own savings ${run};Transfer ${run};-500,00\n`
  await act(p, 'finance.bank-page.upload').or(act(p, 'finance.bank-page.first-upload')).first().click(); await act(p, 'finance.bank-upload.file').setInputFiles({ name: 'statement.csv', mimeType: 'text/csv', buffer: Buffer.from(text) }); await p.getByText('4 new').waitFor(); await shot(p, 'preview'); await act(p, 'finance.bank-upload.import').click(); await row(p, 'workshop').waitFor(); await shot(p, 'lines')
  // The same file again: nothing new, and nothing to press.
  await act(p, 'finance.bank-page.upload').click(); await act(p, 'finance.bank-upload.file').setInputFiles({ name: 'statement.csv', mimeType: 'text/csv', buffer: Buffer.from(text) }); await p.getByText('4 already here').waitFor(); is(await act(p, 'finance.bank-upload.import').isDisabled(), 'can be taken in twice'); await act(p, 'finance.bank-upload.cancel').click()
})
step('all certain ones in one go, and one back', 'owner', async (p) => {
  await act(p, 'finance.bank-lines.confirm-all').click(); const box = p.getByRole('alertdialog').or(p.getByRole('dialog')).last(); await box.getByText(made.a.number).first().waitFor(); await shot(p, 'confirm-all'); await box.getByRole('button', { name: 'Book them' }).click(); await p.getByText(/\d booked/).first().waitFor()
  is((await api(p, 'GET', `/r/documents/${made.a.id}`)).status === 'paid', 'the invoice isn’t paid')
  const other = (await api(p, 'GET', '/bank/lines?status=open')).data.find((l) => l.text.includes(made.b.number)); if (other) { const r = row(p, made.b.number); await r.locator('[data-action="finance.bank-lines.confirm"]').click(); await p.getByText(/Booked/).first().waitFor() }
  for (const x of [made.b, made.c]) is((await api(p, 'GET', `/r/documents/${x.id}`)).status === 'paid', 'one line didn’t pay both')
  await act(p, 'finance.bank-lines.state', 'matched').click(); await row(p, 'workshop').waitFor(); await shot(p, 'booked'); await row(p, 'workshop').locator('[data-action="finance.bank-lines.undo"]').click(); await p.getByText('Undone').first().waitFor(); is((await api(p, 'GET', `/r/documents/${made.a.id}`)).status !== 'paid', 'undo left it paid')
})
step('choose by hand, make an expense, leave one out', 'owner', async (p) => {
  await act(p, 'finance.bank-lines.state', 'open').click(); const w = row(p, 'workshop'); await w.waitFor(); await w.locator('[data-action="finance.bank-lines.more"]').click(); await act(p, 'finance.bank-lines.choose-other').click(); await p.getByText('It adds up exactly.').waitFor(); await shot(p, 'match'); await act(p, 'finance.bank-match.confirm').click(); await p.getByRole('dialog').waitFor({ state: 'detached' })
  const c = row(p, `Cloudbox ${run}`); await c.locator('[data-action="finance.bank-lines.make-expense"]').click(); await act(p, 'finance.bank-match.expense-tax').fill('3,17'); await shot(p, 'expense'); await act(p, 'finance.bank-match.expense-save').click(); await p.getByRole('dialog').waitFor({ state: 'detached' })
  const s = row(p, `Own savings ${run}`); await s.locator('[data-action="finance.bank-lines.more"]').click(); await act(p, 'finance.bank-lines.ignore').click(); await act(p, 'finance.bank-lines.ignore-reason', 'Between our own accounts').click(); await shot(p, 'leave-out'); await act(p, 'finance.bank-lines.ignore-save').click(); await p.getByRole('dialog').waitFor({ state: 'detached' })
  is(!(await api(p, 'GET', `/bank/lines?q=${run}`)).total, 'something is still open')
})
step('a run of payments waits for somebody else', 'owner', async (p, page) => {
  const bill = await doc(p, 'bill', made.sup.id, 300, { reference: `Q-${run}` }), sent = await call(p, 'POST', `/documents/${bill.id}/approve`, {}); if (sent.status >= 400) await api(p, 'PATCH', `/r/documents/${bill.id}`, { status: 'received' }); made.bill = bill
  await p.goto(`${d.url}/bank?tab=pay`); const r = row(p, made.sup.name); await r.waitFor(); await r.locator('[data-action="finance.pay-runs.add-details"]').click(); await act(p, 'finance.bank-details.iban').fill('GB82 WEST 1234 5698 7654 33'); await act(p, 'finance.bank-details.save').click(); await p.getByRole('alert').or(p.locator('[aria-invalid="true"]')).first().waitFor(); await shot(p, 'wrong-iban')
  await act(p, 'finance.bank-details.iban').fill('GB82 WEST 1234 5698 7654 32'); await act(p, 'finance.bank-details.note').fill('Called them'); await act(p, 'finance.bank-details.save').click(); await p.getByRole('dialog').waitFor({ state: 'detached' })
  const box = r.locator('[data-action="finance.pay-runs.pick"]'); await box.waitFor(); if ((await box.getAttribute('data-state')) !== 'checked') await box.click(); await shot(p, 'to-pay'); await act(p, 'finance.pay-runs.submit').click(); await act(p, 'finance.pay-runs.send-back').waitFor(); is(!(await act(p, 'finance.pay-runs.approve').count()), 'whoever prepared it can approve it'); await shot(p, 'waiting'); made.run = new URL(p.url()).searchParams.get('run')
  const m = await page('manager'); await m.goto(`${d.url}/home`); const wait = m.locator(`[data-item="p${made.run}"]`); await wait.waitFor(); is(!(await wait.getByRole('button', { name: 'Approve' }).count()), 'payments can be approved unseen'); await shot(m, 'home'); await m.goto(`${d.url}/inbox?tab=approvals`); await wait.waitFor(); await wait.locator('[data-action="inbox.review"]').click(); await m.waitForURL(new RegExp(made.run)); await act(m, 'finance.pay-runs.approve').click(); await act(m, 'finance.pay-runs.csv').waitFor(); await shot(m, 'approved'); const got = m.waitForEvent('download'); await act(m, 'finance.pay-runs.csv').click(); is(/\.csv$/.test((await got).suggestedFilename()), 'no file')
  await act(m, 'finance.pay-runs.all-paid').click(); await act(m, 'finance.pay-runs.all-paid').waitFor({ state: 'detached' }); is((await api(m, 'GET', `/payment-runs/${made.run}`)).status === 'done', 'the run isn’t done')
})
step('the client’s account', 'owner', async (p) => {
  await p.goto(`${d.url}/companies/${made.co.id}?tab=statement`); await p.getByText('Balance brought forward').first().waitFor(); await shot(p, 'statement'); const got = p.waitForEvent('download'); await act(p, 'finance.client-statement.pdf').click(); is(/\.pdf$/.test((await got).suggestedFilename()), 'no PDF'); await act(p, 'finance.client-statement.open-send').click(); is(/lantern/.test(await act(p, 'finance.client-statement.email').inputValue()), 'no address'); await shot(p, 'statement-mail'); await act(p, 'finance.client-statement.send').click(); await p.getByText('On its way').first().waitFor()
})
step('tax by rate', 'owner', async (p) => {
  await p.goto(`${d.url}/tax-overview`); await p.getByText('hand to your accountant').first().waitFor(); await act(p, 'business.custom-range').click(); await p.getByRole('menuitem', { name: 'This year' }).or(p.getByText('This year', { exact: true })).first().click(); const r = act(p, 'finance.tax-overview.rate').first(); await r.waitFor(); await r.click(); await shot(p, 'tax')
})
step('a drive to the client', 'owner', async (p) => {
  await p.goto(`${d.url}/expenses`); await act(p, 'finance.expenses-page.rates').click(); await p.getByText('Keystead brings no figures').waitFor(); await shot(p, 'rates'); await p.keyboard.press('Escape'); const has = (await api(p, 'GET', '/r/expense_rates')).data.length; if (!has) await api(p, 'POST', '/r/expense_rates', { name: 'Car', kind: 'mileage', unit: 'km', rate: 0.42, currency: 'EUR', starts_on: day(-300) }); await p.reload()
  await act(p, 'records.new').first().click(); await act(p, 'finance.mileage.kind', 'mileage').click(); await p.getByLabel(/^What for/).fill(`Workshop ${run}`); await act(p, 'finance.mileage.quantity').fill('84,5'); await act(p, 'finance.mileage.route').fill('Office to museum and back'); await p.getByText('35.49').first().waitFor(); await shot(p, 'drive'); await act(p, 'finance.expenses-page.submit-for-approval').click(); await p.getByText('84.5 ×').waitFor(); await shot(p, 'drive-claimed')
})
step('on a phone and in the dark', 'owner', async (p) => {
  for (const dark of [false, true]) { await p.evaluate((t) => localStorage.setItem('theme', t), dark ? 'dark' : 'light'); for (const [w, h] of [[390, 844], [1360, 860]]) { if (!dark && w > 400) continue; await p.setViewportSize({ width: w, height: h }); for (const [n, u] of [['bank', '/bank?status=matched'], ['pay', '/bank?tab=pay'], ['statement', `/companies/${made.co.id}?tab=statement`], ['tax', '/tax-overview']]) { await p.goto(`${d.url}${u}`); await p.locator('h1').first().waitFor(); await p.waitForLoadState('networkidle').catch(() => {}); await fits(p, u); await shot(p, `${dark ? 'dark' : 'light'}-${w}-${n}`) } } }
  await p.evaluate(() => localStorage.setItem('theme', 'light'))
})
step('nobody without finance finds any of it', 'member', async (p) => { for (const u of ['/bank/lines', '/payment-runs', '/bank-details', '/tax-overview']) is((await call(p, 'GET', u)).status === 403, `${u} is open`); await p.goto(`${d.url}/bank`); await p.getByText('You don’t have access to this').waitFor() })
main()
