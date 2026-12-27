// Duplicates: the warning on create, the list, merging and undoing, the rules and the import check. Run it like core.cjs:
//   node apps/web/e2e/duplicates.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright'), { randomUUID } = require('node:crypto')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], { ids } = d
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const is = (ok, why) => { if (!ok) throw new Error(why) }
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const run = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 }, acceptDownloads: true }); c.setDefaultTimeout(8000); const p = await c.newPage(); p.bad = []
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

const T = Date.now().toString(36), co = `Larch Bakery ${T}`, site = `larch-${T}.example`; let first, second, at = 0
const phone = async (p, fn) => { await p.setViewportSize({ width: 390, height: 844 }); try { await fn() } finally { if (shots) await p.screenshot({ path: `${shots}/phone-last-${++at}.png` }); await p.setViewportSize({ width: 1360, height: 860 }) } }
const names = async (p, box) => is(!(await box.locator('button, input, select, a[href], [role=combobox]').evaluateAll((l) => l.filter((e) => e.offsetParent && !(e.getAttribute('aria-label') || e.getAttribute('title') || e.textContent.trim() || e.closest('label')?.textContent.trim() || e.labels?.length)).map((e) => e.outerHTML.slice(0, 120)))).length, 'a control has no name')

step('a second client like the first is noticed while typing', 'owner', async (p) => {
  await api(p, 'PUT', '/duplicates/rules/companies', { reset: true }) // a stopped run may have left it refusing
  first = await api(p, 'POST', '/r/companies', { name: co, website: site, kind: 'client', notes: 'Pays on time' });
  await p.goto(`${d.url}/companies`); await p.getByRole('button', { name: 'New company' }).first().click(); const f = p.getByRole('dialog'); await f.getByLabel(/^Name/).first().fill(`${co} Ltd`); await f.getByLabel('Website').fill(`https://www.${site}/`)
  const seen = f.getByRole('status'); await seen.getByRole('link', { name: co }).waitFor(); is(/same/i.test(await seen.innerText()), 'it does not say why')
  await f.getByLabel('Phone').fill('0113 496 0000'); await f.getByRole('button', { name: 'Create anyway' }).click(); await f.waitFor({ state: 'hidden' }); second = (await api(p, 'GET', `/r/companies?q=${encodeURIComponent(`${co} Ltd`)}`)).data.find((c) => c.name === `${co} Ltd`); is(second, 'it was not created'); await api(p, 'POST', '/r/contacts', { first_name: 'Ida', last_name: 'Berg', company_id: second.id, email: `ida@${site}` })
})
step('the warning leads to the one that exists', 'owner', async (p) => { await p.goto(`${d.url}/companies`); await p.getByRole('button', { name: 'New company' }).first().click(); await p.getByRole('dialog').getByLabel(/^Name/).first().fill(co); await p.getByRole('dialog').getByRole('status').getByRole('link').first().click(); await p.waitForURL(/companies\/./) })
step('the scan lists the pair and the company list says so', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates`); await p.getByRole('button', { name: 'Check now' }).click(); await p.getByText('Everything has been compared').waitFor(); await p.getByRole('link', { name: `${co} Ltd` }).waitFor(); await p.getByText('Certain', { exact: true }).first().waitFor(); await names(p, p.locator('main').first())
  await p.goto(`${d.url}/companies`); await p.getByRole('link', { name: /possible duplicate/ }).click(); await p.waitForURL(/duplicates\?type=companies/); await p.getByRole('link', { name: `${co} Ltd` }).waitFor()
})
const row = (p) => p.locator('main li').filter({ hasText: `${co} Ltd` }).filter({ has: p.locator('dl') })
step('a pair can be marked as different and taken back', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates?type=companies`); await row(p).getByRole('button', { name: 'Not duplicates' }).click(); await row(p).waitFor({ state: 'hidden' }); await p.getByRole('tab', { name: /Not duplicates/ }).click(); await row(p).getByRole('button', { name: 'Report again' }).click(); await row(p).waitFor({ state: 'hidden' }); await p.getByRole('tab', { name: /To review/ }).click(); await row(p).waitFor()
})
step('merging is chosen field by field, with the keyboard', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates?type=companies`); await row(p).getByRole('button', { name: 'Compare and merge' }).press('Enter'); const f = p.getByRole('dialog'); const name = f.getByRole('group', { name: 'Name' }); await name.waitFor(); await names(p, f)
  is((await f.innerText()).includes('contact'), 'it does not say what moves'); await name.getByRole('radio').first().focus(); await p.keyboard.press('ArrowRight'); is(await name.getByRole('radio').nth(1).isChecked(), 'arrows do not choose')
})
step('the merge dialog fits a phone', 'owner', async (p) => phone(p, async () => { const f = p.getByRole('dialog'); await f.getByRole('button', { name: 'Merge', exact: true }).waitFor(); await fits(p); is(await f.evaluate((e) => [...e.querySelectorAll('*')].every((x) => x.getBoundingClientRect().right <= innerWidth + 1)), 'something sticks out') }))
step('the merged one leads to the one that stayed', 'owner', async (p) => {
  await p.getByRole('dialog').getByRole('button', { name: 'Merge', exact: true }).click(); await p.getByText(`Merged into ${co} Ltd`).waitFor(); await p.goto(`${d.url}/companies/${second.id}`); await p.waitForURL(new RegExp(first.id)); const c = await api(p, 'GET', `/r/companies/${second.id}`)
  is(c.id === first.id && c.name === `${co} Ltd` && c.phone === '0113 496 0000' && c.notes === 'Pays on time', JSON.stringify(c).slice(0, 300))
})
step('a merge is undone from the list', 'owner', async (p) => { await p.goto(`${d.url}/duplicates?tab=merges`); await p.locator('main li').filter({ hasText: co }).getByRole('button', { name: 'Undo' }).click(); await p.getByText(/Undone/).first().waitFor(); is((await api(p, 'GET', `/r/companies/${second.id}`)).id === second.id, 'it did not come back') })
step('certain pairs are merged together', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates?type=companies`); await p.getByRole('button', { name: 'Check now' }).click(); await p.getByText('Everything has been compared').waitFor(); await p.getByRole('button', { name: /^Merge (it|them all)$/ }).click(); await p.getByRole('alertdialog').or(p.getByRole('dialog')).getByRole('button', { name: 'Merge', exact: true }).click(); await p.getByText(/\d+ merged/).waitFor(); is((await api(p, 'GET', `/r/companies/${second.id}`)).id === first.id, 'not merged')
})
step('two records can be picked by hand', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates`); await p.getByRole('button', { name: 'Merge two records' }).click(); const f = p.getByRole('dialog'); is(await f.getByRole('button', { name: 'Compare' }).isDisabled(), 'nothing is chosen yet'); await f.getByLabel('Keep').click(); await p.getByRole('option').first().click(); await f.getByLabel('Goes into it').click(); await p.getByRole('option').nth(1).click(); await f.getByRole('button', { name: 'Compare' }).click(); await p.getByRole('dialog').getByText('Stays').waitFor(); await p.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click()
})
step('refusing doubles is a rule', 'owner', async (p) => {
  await p.goto(`${d.url}/duplicates?tab=rules`); const s = p.getByRole('region', { name: 'Companies' }); await s.getByLabel('When someone adds one that exists').click(); await p.getByRole('option', { name: /Refuse it/ }).click(); await s.getByLabel('When someone adds one that exists').getByText('Refuse it').waitFor(); await names(p, s)
  await p.goto(`${d.url}/companies`); await p.getByRole('button', { name: 'New company' }).first().click(); const f = p.getByRole('dialog'); await f.getByLabel(/^Name/).first().fill('Something else'); await f.getByLabel('Website').fill(site); await f.getByText('already exists. Open it instead.').waitFor(); await f.getByRole('button', { name: 'Create company' }).click(); await f.getByRole('alert').first().waitFor(); await api(p, 'PUT', '/duplicates/rules/companies', { reset: true })
})
const csv = `Name,Website,Phone\n${co},https://${site},0113 496 0009\n${co} GmbH,,\nMoss Hotel ${T},moss-${T}.example,\nMoss Hotel ${T} Inc,www.moss-${T}.example,0113 496 3333\nFjord Gym ${T},,\n`
const load = async (p, text) => { await p.goto(`${d.url}/import`); await p.locator('input[type=file]').first().setInputFiles({ name: 'clients.csv', mimeType: 'text/csv', buffer: Buffer.from(text) }); await p.getByLabel('When a record already exists').waitFor() }
const figure = async (p, l) => +(await p.locator('dl > div').filter({ has: p.locator('dt', { hasText: new RegExp(`^${l}$`) }) }).locator('dd').first().innerText())
step('an import says what it will do before it does it', 'owner', async (p) => {
  const before = (await api(p, 'GET', '/r/companies?limit=1')).total; await load(p, csv); await p.getByRole('button', { name: 'Check before importing' }).click(); await p.getByText('Rows we aren’t sure about').waitFor()
  is([await figure(p, 'New'), await figure(p, 'Already here'), await figure(p, 'Unsure'), await figure(p, 'Twice in the file')].join() === '2,1,1,1', `counts ${await p.locator('dl').first().innerText()}`); is((await api(p, 'GET', '/r/companies?limit=1')).total === before, 'something was written'); await names(p, p.locator('main').first())
  await p.getByLabel(/^Row 2,/).click(); await p.getByRole('option', { name: /^It is Larch|^It is/ }).first().click(); is(await figure(p, 'Already here') === 2 && await figure(p, 'Unsure') === 0, 'the figures did not follow')
})
step('the import check fits a phone', 'owner', async (p) => phone(p, async () => { await p.getByText('All decided').waitFor(); await fits(p) }))
step('importing adds only what is new, once', 'owner', async (p) => {
  const before = (await api(p, 'GET', '/r/companies?limit=1')).total; await p.getByRole('button', { name: 'Import', exact: true }).click(); await p.getByText('Everything is in').waitFor({ timeout: 20000 }); is((await api(p, 'GET', '/r/companies?limit=1')).total === before + 2, 'the wrong number was added')
  await load(p, csv); await p.getByLabel('When a record already exists').click(); await p.getByRole('option', { name: 'Skip the row' }).click(); await p.getByRole('button', { name: 'Check before importing' }).click(); await p.getByText('Nothing is written yet. This').waitFor(); is(await figure(p, 'New') === 0, 'it would add them again')
  await p.getByRole('button', { name: 'Import', exact: true }).click(); await p.getByText(/Everything is in|some rows left out/).waitFor({ timeout: 20000 }); is((await api(p, 'GET', '/r/companies?limit=1')).total === before + 2, 'added twice')
})
step('someone sees only the pairs of clients in their reach', 'consultant', async (p) => { await p.goto(`${d.url}/duplicates`); await p.getByRole('heading', { name: 'Duplicates' }).waitFor(); await p.waitForLoadState('networkidle'); is(!(await p.locator('main').first().innerText()).includes('Larch'), 'a client out of reach is shown') })
step('the pages fit a phone, in the dark', 'owner', async (p) => phone(p, async () => {
  await p.emulateMedia({ colorScheme: 'dark' }); for (const n of ['One', 'Two']) await api(p, 'POST', '/r/contacts', { first_name: 'Nora', last_name: `Quist${T}`, email: `nora@${site}`, position: n }); await api(p, 'POST', '/duplicates/scan', {})
  for (const u of ['?tab=rules', '?tab=merges', '?tab=dismissed', '']) { await p.goto(`${d.url}/duplicates${u}`); await p.waitForLoadState('networkidle'); await fits(p); if (shots) await p.screenshot({ path: `${shots}/phone${u.replace(/\W+/g, '-')}.png` }) }
}))
void run()
