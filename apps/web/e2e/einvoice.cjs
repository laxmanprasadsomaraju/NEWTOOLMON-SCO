/* Electronic invoices as people meet them: what is missing on the invoice, sending with one, and a supplier's file as a bill.
   node e2e/einvoice.cjs <demo.json> [screenshot dir] */
const { chromium } = require('playwright'), fs = require('fs')
const d = JSON.parse(fs.readFileSync(process.argv[2])), shots = process.argv[3]
let failed = 0; const steps = [], step = (name, fn) => steps.push([name, fn]), made = {}
const is = (ok, why) => { if (!ok) throw new Error(why) }
const api = (p, method, path, body) => p.evaluate(async ([method, path, body]) => { const r = await fetch(`/api/v1${path}`, { method, headers: { 'content-type': 'application/json', 'x-keystead': '1' }, body: body && JSON.stringify(body) }); const t = await r.text(); if (!r.ok) throw new Error(`${method} ${path} ${r.status} ${t}`); return t ? JSON.parse(t) : null }, [method, path, body])
const shot = async (p, n) => { if (shots) await p.screenshot({ path: `${shots}/${n}.png` }) }

step('the invoice says what is missing', async (p) => {
  made.c = (await api(p, 'POST', '/r/companies', { name: 'Quay Builders', kind: 'client', email: 'bills@example.com', vat_number: 'FR12345678901', currency: 'EUR', address: { street: 'Rue 1', postal_code: '75001', city: 'Paris', country: 'France' } })).id
  made.d = (await api(p, 'POST', '/r/documents', { kind: 'invoice', company_id: made.c, title: 'December' })).id; await api(p, 'PUT', `/documents/${made.d}/lines`, [{ name: 'Consulting', quantity: 8, unit: 'h', unit_price: 120, tax_rate: 0 }])
  await api(p, 'PATCH', '/org', { settings: { branding: { vat_number: '', address: { street: 'Quay 4', postal_code: '1000', city: 'Brussels' } } } })
  await p.goto(`${d.url}/documents/${made.d}`); await p.getByRole('heading', { name: 'Electronic invoice' }).waitFor(); await p.locator('[data-action="finance.e-invoice.see-missing"]').click(); await p.getByText('Your company has no country in its address').waitFor(); await p.locator('[data-action="finance.e-invoice.put-right"]').first().waitFor(); await p.getByRole('heading', { name: 'Electronic invoice' }).scrollIntoViewIfNeeded(); await shot(p, '1-missing')
})
step('put right in the company details', async (p) => {
  await p.locator('[data-action="finance.e-invoice.put-right"]').first().click(); await p.getByLabel('Country').fill('Belgium'); await p.getByLabel('Tax number').fill('BE0123456749'); await p.getByLabel('Registration number').fill('0123456749'); await p.getByLabel('Phone for questions about invoices').fill('+32 2 555 00 00'); await p.getByLabel('Electronic address').fill('nonsense'); await p.locator('[data-action="settings.company.save"]').click(); await p.getByText('Write it as the number of the list').waitFor(); await p.getByLabel('Electronic address').fill('0208:0123456749'); await shot(p, '2-details'); await p.locator('[data-action="settings.company.save"]').click(); await p.getByText('Your papers are up to date').waitFor()
})
step('the client gets one with every invoice', async (p) => {
  await p.goto(`${d.url}/companies/${made.c}`); await p.getByText('Gets electronic invoices').waitFor(); await shot(p, '3-client'); await api(p, 'PATCH', `/r/companies/${made.c}`, { e_invoice: true, buyer_reference: 'PO 77' })
  await p.goto(`${d.url}/documents/${made.d}`); await p.getByText('Often “The client owes the tax”').waitFor(); await p.locator('[data-action="finance.e-invoice.why-no-tax"]').click(); await p.getByRole('option', { name: /The client owes the tax/ }).click(); await p.getByText('Complete. The file is made when you send it.').waitFor()
})
step('sending takes it along', async (p) => {
  await p.getByRole('button', { name: 'Send invoice' }).first().click(); const g = p.getByRole('dialog'); await g.getByLabel('Attach Electronic invoice').waitFor(); is(await g.getByLabel('Attach Electronic invoice').isChecked(), 'not ticked by itself'); await g.getByText(/Complete/).waitFor(); await shot(p, '4-send'); await g.locator('[data-action="finance.doc-dialogs.submit"]').click(); await p.getByText(/Email sent to/).waitFor()
  const [file] = await Promise.all([p.waitForEvent('download'), p.locator('[data-action="finance.e-invoice.download"]').click()]); made.xml = fs.readFileSync(await file.path(), 'utf8'); is(/\.xml$/.test(file.suggestedFilename()) && made.xml.includes('VATEX-EU-AE'), 'not the electronic invoice'); if (shots) fs.writeFileSync(`${shots}/sent.xml`, made.xml)
})
step('the client pays without typing', async (p) => {
  const has = await api(p, 'GET', '/r/bank_accounts'), at = has.data.find((a) => a.currency === 'EUR' && a.iban); if (!at) await api(p, 'POST', '/r/bank_accounts', { name: 'Main', iban: 'BE68539007547034', bic: 'BBRUBEBB', currency: 'EUR', is_default: true, active: true })
  const l = await api(p, 'POST', '/share-links', { object_type: 'document', object_id: made.d }), c = await p.context().browser().newContext({ viewport: { width: 1200, height: 900 }, deviceScaleFactor: 2 }), q = await c.newPage(); await q.goto(l.url.replace(/^https?:\/\/[^/]+/, d.url))
  await q.getByRole('heading', { name: '€960.00 to pay' }).waitFor(); const img = q.getByAltText(/Code with the payment filled in, for/); is(await img.evaluate((x) => x.complete && x.naturalWidth > 100), 'no code'); await shot(q, '7-pay'); await q.setViewportSize({ width: 390, height: 844 }); is(await q.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'too wide on a phone'); await shot(q, '8-phone'); await c.close()
})
step('a supplier’s file becomes a bill, once', async (p) => {
  await p.goto(`${d.url}/purchasing?tab=bill`); const file = { name: 'their-invoice.xml', mimeType: 'application/xml', buffer: Buffer.from(made.xml.replace(/BE0123456749/g, 'BE0999999922').replace('Brussels', 'Ghent')) }; await p.locator('[data-action="finance.e-invoice.take-in"]').waitFor(); await p.locator('[data-action="finance.e-invoice.file"]').setInputFiles(file)
  const g = p.getByRole('dialog'); await g.getByText(/is ready to check/).waitFor(); await shot(p, '5-notes'); await g.locator('[data-action="finance.e-invoice.open-bill"]').click(); await p.waitForURL(/\/documents\//); await p.getByText('960').first().waitFor(); await shot(p, '6-bill')
  await p.goto(`${d.url}/purchasing?tab=bill`); await p.locator('[data-action="finance.e-invoice.take-in"]').waitFor(); await p.locator('[data-action="finance.e-invoice.file"]').setInputFiles(file); await p.getByText(/is here already/).waitFor()
})
step('commission follows from the invoice', async (p) => {
  const deal = await api(p, 'POST', '/r/deals', { name: 'Quay relaunch', company_id: made.c }), me = await api(p, 'GET', '/auth/me'), d2 = (await api(p, 'POST', '/r/documents', { kind: 'invoice', company_id: made.c, title: 'January', deal_id: deal.id })).id; await api(p, 'PATCH', `/r/deals/${deal.id}`, { owner_id: me.user.id }); await api(p, 'PUT', `/documents/${d2}/lines`, [{ name: 'Consulting', quantity: 10, unit: 'h', unit_price: 100, tax_rate: 0 }]); await api(p, 'POST', `/documents/${d2}/send`, { silent: true })
  await p.goto(`${d.url}/commission?tab=rules`); await p.locator('[data-action="finance.commission-page.new-rule"]').click(); const g = p.getByRole('dialog'); await g.getByLabel('Name').fill('Sales'); await g.getByLabel('Percent').fill('7,5'); await g.locator('[data-action="finance.commission-page.rule-earned"]').click(); await p.getByRole('option', { name: 'When the invoice goes out' }).click(); await shot(p, '9-rule'); await g.locator('[data-action="finance.commission-page.save-rule"]').click(); await p.getByText('Everybody as owner of the deal').waitFor()
  await p.getByRole('tab', { name: 'Open' }).click(); const who = p.locator('[data-action="finance.commission-page.person"]').first(); await who.click(); await p.getByText(/7\.5\s?% of/).first().waitFor(); await shot(p, '10-open'); await p.locator(`[data-action="finance.commission-page.settle"][data-item="${me.user.id}"]`).click(); await p.getByRole('alertdialog').or(p.getByRole('dialog')).getByRole('button', { name: 'Settle' }).click(); await p.getByText('Statement made').waitFor()
  await p.getByRole('tab', { name: 'Statements' }).click(); await p.locator('[data-action="finance.commission-page.statement"]').first().click(); await p.locator('[data-action="finance.commission-page.mark-paid"]').click(); await p.getByRole('dialog').getByText(/^Paid /).waitFor(); await shot(p, '11-statement'); const [f] = await Promise.all([p.waitForEvent('download'), p.locator('[data-action="finance.commission-page.pdf"]').click()]); is(fs.readFileSync(await f.path()).subarray(0, 4).toString() === '%PDF', 'no PDF')
})
const main = async () => {
  const b = await chromium.launch(), c = await b.newContext({ viewport: { width: 1360, height: 900 }, deviceScaleFactor: 2, acceptDownloads: true }); c.setDefaultTimeout(15000); const p = await c.newPage(); let bad = []; p.on('pageerror', (e) => bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && bad.push(`${r.status()} ${r.url()}`))
  await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d.owner); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL((u) => !u.pathname.startsWith('/login'))
  for (const [n, fn] of steps) { bad = []; try { await fn(p); if (bad.length) throw new Error(bad.join(' | ')); console.log('ok  ', n) } catch (e) { failed++; console.log('FAIL', n, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ')); await shot(p, `fail-${failed}`).catch(() => {}) } }
  await b.close(); process.exit(failed ? 1 : 0)
}
main()
