// Agreements from draft to checked file, clicked through in a real browser. Needs a running app and the output of tools/demo.mjs:
//   node tools/demo.mjs http://localhost:3000 > demo.json && node apps/web/e2e/agreements.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright'), fs = require('node:fs'), os = require('node:os'), path = require('node:path')
const axe = fs.readFileSync(require.resolve('axe-core/axe.min.js'), 'utf8')
const d = JSON.parse(fs.readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], only = process.env.ONLY && new RegExp(process.env.ONLY, 'i')
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const shot = async (p, name) => { if (shots) await p.screenshot({ path: `${shots}/${name}.png` }) }
/** Every look of one screen: wide and narrow, light and dark. */
const looks = async (p, name) => { if (!shots) return; const was = p.viewportSize(); for (const [w, h] of [[1360, 860], [390, 844]]) for (const colorScheme of ['light', 'dark']) { await p.setViewportSize({ width: w, height: h }); await p.emulateMedia({ colorScheme }); await p.waitForTimeout(350); await shot(p, `${name}-${w}-${colorScheme}`) } await p.setViewportSize(was); await p.emulateMedia({ colorScheme: 'light' }) }
const clean = async (p, where) => { await p.evaluate(axe); const r = await p.evaluate(() => window.axe.run(document.querySelector('main#main') ?? document, { rules: { 'label-content-name-mismatch': { enabled: false } }, runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'] })); if (r.violations.length) throw new Error(`${where}: ${r.violations.map((v) => `${v.id} (${v.nodes.slice(0, 2).map((n) => n.html.slice(0, 160)).join(' ; ')})`).join(' | ')}`); const wide = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth); if (wide > 1) throw new Error(`${where}: scrolls sideways by ${wide}px`) }
const api = (p, method, url, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const j = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(j)}`); return j }, [method, url, body])
const run = async () => {
  const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const phone = who.startsWith('signer'), c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: phone ? { width: 390, height: 844 } : { width: 1360, height: 860 }, hasTouch: phone, acceptDownloads: true, locale: 'en-GB' }); c.setDefaultTimeout(12000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/i.test(m.text()) && p.bad.push(m.text())); p.on('request', (r) => { if (/^https?:/.test(r.url()) && new URL(r.url()).host !== new URL(d.url).host) p.bad.push(`third party: ${r.url()}`) })
    if (!phone) { await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home/) }
    return (people[who] = p)
  }
  for (const s of steps) {
    if (only && !only.test(s.name)) continue
    const p = await page(s.who); p.bad.length = 0; let ok = true
    try { await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { ok = false; failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 8).join('\n      ').slice(0, 1500)) }
    if (!ok) await shot(p, `FAIL-${s.name.replace(/\W+/g, '-')}`)
  }
  await b.close(); process.exit(failed ? 1 : 0)
}
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
const at = {}, tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ks-agreements-'))
const linkFor = async (p, id, n) => { const f = await api(p, 'GET', `/agreements/${id}/full`), r = f.recipients.filter((x) => x.role === 'signer').sort((a, b) => a.sign_order - b.sign_order)[n]; return (await api(p, 'POST', `/agreements/${id}/recipients/${r.id}/link`, {})).url }
const saved = (p) => p.getByRole('status').filter({ hasText: /^Saved$/ }).waitFor()
/** Fills whatever is asked, signs by typing, and finishes. */
const sign = async (p, url, name, look) => {
  await p.goto(url); await p.getByRole('heading').first().waitFor(); if (look) { await clean(p, 'before opening'); await looks(p, `${look}-start`) }
  await p.getByRole('checkbox', { name: /I agree/ }).check(); await p.getByRole('button', { name: 'Next' }).click(); const sheet = p.locator('[data-step]')
  for (let i = 0; i < 20; i++) {
    await sheet.or(p.getByRole('button', { name: 'Sign', exact: true })).first().waitFor(); if (look && !i) { await clean(p, 'filling in'); await looks(p, `${look}-fill`) }
    const last = p.getByRole('button', { name: 'Sign', exact: true }); if (await last.isVisible()) { if (look) { await clean(p, 'review'); await looks(p, `${look}-review`) } await last.click(); break }
    const kind = await sheet.getAttribute('data-step'); if (kind === 'signature' || kind === 'initials') await sheet.getByRole('textbox').first().fill(name); else { const box = sheet.getByRole('textbox').first(); if (await box.count() && await box.isEditable() && !(await box.inputValue())) await box.fill('Something') }
    await sheet.getByRole('button', { name: 'Next' }).click()
  }
}

step('start an agreement', 'owner', async (p) => {
  await p.goto(`${d.url}/agreements`); await p.getByRole('button', { name: /new agreement/i }).first().click(); const f = p.getByRole('dialog'); await f.getByRole('radio', { name: 'An empty page' }).click(); await looks(p, 'new'); await f.getByLabel('Title').fill('Website care plan'); await f.getByRole('button', { name: 'Create draft' }).click(); await p.waitForURL(/agreements\/[0-9a-f-]{36}/); at.id = p.url().split('/').pop()
})
step('a supplied template becomes a draft with its fields', 'owner', async (p) => {
  await p.goto(`${d.url}/agreements`); await p.getByRole('button', { name: /new agreement/i }).first().click(); const f = p.getByRole('dialog'); await f.getByRole('radio', { name: /Mutual NDA/ }).click(); await looks(p, 'new-template'); await f.getByRole('button', { name: 'Create draft' }).click(); await p.waitForURL(/agreements\/[0-9a-f-]{36}/)
  const x = await api(p, 'GET', `/agreements/${p.url().split('/').pop()}/full`); if (!x.fields.length || !x.agreement.content) throw new Error('the draft is empty'); await p.locator('[data-node-field]').first().waitFor(); await looks(p, 'from-template'); await p.goto(`${d.url}/agreements/${at.id}`)
})
step('add two people who sign in order', 'owner', async (p) => {
  for (const [name, mail] of [['Dana Whitfield', 'dana@example.com'], ['Omar Reyes', 'omar@example.com']]) { await p.getByRole('button', { name: 'Add person', exact: true }).click(); const f = p.getByRole('dialog'); await f.getByLabel(/^Name/).fill(name); await f.getByLabel(/^Email/).fill(mail); await f.getByRole('button', { name: 'Add person' }).click(); await f.waitFor({ state: 'hidden' }) }
  await p.getByRole('checkbox', { name: 'Sign in order' }).check(); await p.getByRole('button', { name: 'Move Omar Reyes down' }).waitFor(); await saved(p)
  const r = (await api(p, 'GET', `/agreements/${at.id}/full`)).recipients; if (r.length !== 2) throw new Error(`${r.length} people were saved`)
})
step('write the text and put fields in it', 'owner', async (p) => {
  const text = p.getByRole('textbox', { name: 'Agreement text' }); await text.click(); await p.keyboard.type('We look after the website of {{custom.site}} from {{today}}. '); await p.getByRole('tab', { name: /Fields/ }).click()
  for (const who of ['Dana Whitfield', 'Omar Reyes']) { await p.getByRole('radio', { name: new RegExp(who) }).check({ force: true }); await text.click(); await p.keyboard.press('End'); await p.getByRole('complementary', { name: 'Settings of this agreement' }).getByRole('button', { name: 'Signature', exact: true }).click(); await p.getByRole('button', { name: 'All fields' }).click(); await p.getByRole('complementary', { name: 'Settings of this agreement' }).getByRole('button', { name: 'Date signed', exact: true }).click(); await p.getByRole('button', { name: 'All fields' }).click() }
  await saved(p); await p.waitForTimeout(1200); await saved(p); const f = (await api(p, 'GET', `/agreements/${at.id}/full`)).fields; if (f.length !== 4 || new Set(f.map((x) => x.recipient_id)).size !== 2) throw new Error(`fields: ${JSON.stringify(f.map((x) => [x.kind, x.recipient_id]))}`); await looks(p, 'editor')
})
step('blocks are clicked or dragged into the text, and pictures too', 'owner', async (p) => {
  const was = p.viewportSize(); await p.setViewportSize({ width: 1440, height: 900 }); const blocks = p.getByRole('toolbar', { name: 'Blocks' }), text = p.getByRole('textbox', { name: 'Agreement text' }); await blocks.waitFor(); await text.click(); await p.keyboard.press('Control+End'); await p.keyboard.press('Enter')
  await blocks.getByRole('button', { name: 'Heading', exact: true }).click(); await text.getByRole('heading', { name: 'Heading' }).waitFor(); await blocks.getByRole('button', { name: 'Line', exact: true }).dragTo(text.getByRole('heading', { name: 'Heading' })); await text.locator('hr').waitFor()
  const [pick] = await Promise.all([p.waitForEvent('filechooser'), blocks.getByRole('button', { name: 'Picture', exact: true }).click()]); await pick.setFiles({ name: 'team.png', mimeType: 'image/png', buffer: PNG }); await text.locator('img[alt=team]').click(); await p.getByRole('toolbar', { name: 'Picture', exact: true }).getByRole('button', { name: 'Centre' }).click(); await p.getByLabel('What the picture shows').fill('Our team')
  await p.waitForTimeout(1200); await saved(p); const x = JSON.stringify((await api(p, 'GET', `/agreements/${at.id}/full`)).agreement.content); for (const w of ['"image"', 'Our team', '"center"', 'horizontalRule']) if (!x.includes(w)) throw new Error(`${w} was not saved`); await clean(p, 'editor with blocks'); await looks(p, 'blocks'); await p.setViewportSize(was)
})
step('everything a client signs is one page away', 'owner', async (p) => {
  await p.goto(`${d.url}/quotes`); const tabs = p.getByRole('navigation', { name: 'Quotes and agreements' }), side = p.getByRole('complementary', { name: 'Main' }); await side.getByRole('link', { name: 'Quotes & agreements' }).waitFor(); if (await side.getByRole('link', { name: 'Rooms', exact: true }).count()) throw new Error('rooms are listed twice')
  for (const [n, h] of [['Templates', 'Templates'], ['Clauses', 'Clauses'], ['Rooms', 'Rooms'], ['Dates', 'Contract calendar'], ['Agreements', 'Agreements'], ['Quotes', 'Quotes']]) { await tabs.getByRole('link', { name: n, exact: true }).click(); await p.getByRole('heading', { level: 1, name: h, exact: true }).waitFor(); await tabs.locator('[aria-current=page]', { hasText: n }).waitFor() }
  await clean(p, 'the shared page'); await looks(p, 'hub'); await p.goto(`${d.url}/agreements/${at.id}`)
})
step('sending says what is missing and leads there', 'owner', async (p) => {
  await p.getByRole('button', { name: 'Send', exact: true }).click(); const f = p.getByRole('dialog'); await f.getByText('Before you can send it').waitFor(); await looks(p, 'send-problems'); if (await f.getByRole('button', { name: 'Send', exact: true }).isEnabled()) throw new Error('an unfinished agreement can be sent')
  await f.getByRole('button', { name: 'Show me' }).first().click(); const blank = p.getByRole('textbox', { name: 'Site', exact: true }); await blank.waitFor(); await blank.fill('northlight.example'); await saved(p)
})
step('local rules are shown with their source', 'owner', async (p) => {
  await api(p, 'PATCH', `/r/agreements/${at.id}`, { governing_law: 'DE', document_type: 'employment' }); await p.reload(); await p.getByRole('button', { name: 'Send', exact: true }).click(); const f = p.getByRole('dialog'); await f.getByRole('heading', { name: 'Local rules' }).waitFor(); await f.getByRole('link').first().waitFor(); await looks(p, 'send-rules'); await p.keyboard.press('Escape'); await api(p, 'PATCH', `/r/agreements/${at.id}`, { document_type: 'general' })
})
step('send it', 'owner', async (p) => { await p.reload(); await p.getByRole('button', { name: 'Send', exact: true }).click(); const f = p.getByRole('dialog'); await f.getByRole('button', { name: 'Send', exact: true }).click(); await p.getByRole('button', { name: 'Remind' }).waitFor(); await looks(p, 'tracking') })
step('the second person has to wait', 'signer2', async (p, page) => { const o = await page('owner'), f = await api(o, 'GET', `/agreements/${at.id}/full`), r = f.recipients.find((x) => x.name === 'Omar Reyes'); if (r.status !== 'waiting') throw new Error(`Omar is ${r.status}`) })
step('the first person signs on a phone', 'signer1', async (p, page) => { await sign(p, await linkFor(await page('owner'), at.id, 0), 'Dana Whitfield', 'sign'); await p.getByRole('heading', { name: /Thank you/ }).waitFor(); await clean(p, 'done'); await looks(p, 'sign-done') })
step('whoever signs sees the pictures, and only those', 'signer2', async (p, page) => {
  const u = await linkFor(await page('owner'), at.id, 1); await p.goto(u); const i = p.getByRole('img', { name: 'Our team' }); await i.scrollIntoViewIfNeeded(); await p.waitForFunction((e) => e.naturalWidth > 0, await i.elementHandle()); const src = await i.getAttribute('src'), other = await p.evaluate((x) => fetch(x).then((r) => r.status), src.replace(/[^/]+$/, '00000000-0000-4000-8000-000000000000')); if (other !== 404) throw new Error(`another picture answers ${other}`)
})
step('the page speaks Arabic from right to left', 'signer2', async (p, page) => {
  at.second = await linkFor(await page('owner'), at.id, 1); await p.goto(at.second); await p.getByRole('heading').first().waitFor(); await p.getByRole('combobox').selectOption('ar'); await p.waitForFunction(() => document.documentElement.dir === 'rtl'); await p.getByRole('checkbox').waitFor(); await clean(p, 'Arabic'); await looks(p, 'sign-ar'); await p.getByRole('combobox').selectOption('en'); await p.waitForFunction(() => document.documentElement.dir === 'ltr')
})
step('the second person signs, and everyone has finished', 'signer2', async (p) => { await sign(p, at.second, 'Omar Reyes'); await p.getByRole('heading', { name: /finished|Thank you/ }).waitFor(); await p.getByRole('link', { name: 'Download the signed document' }).waitFor({ timeout: 60000 }); const [f] = await Promise.all([p.waitForEvent('download'), p.getByRole('link', { name: 'Download the signed document' }).click()]); at.file = path.join(tmp, 'signed.pdf'); await f.saveAs(at.file); if (fs.readFileSync(at.file).subarray(0, 5).toString() !== '%PDF-') throw new Error('not a PDF') })
step('the owner sees the evidence and checks it', 'owner', async (p) => { await p.goto(`${d.url}/agreements/${at.id}`); await p.getByRole('link', { name: 'Signed document' }).waitFor({ timeout: 60000 }); await p.getByRole('button', { name: 'Check now' }).click(); await p.getByText('Nothing was changed.').waitFor(); await looks(p, 'completed') })
step('anyone can check the file, and an altered one is refused', 'signer3', async (p) => {
  await p.goto(`${d.url}/verify`); await clean(p, 'verify'); await p.locator('input[type=file]').setInputFiles(at.file); await p.getByRole('heading', { name: 'Unchanged since it was sealed' }).waitFor(); await looks(p, 'verify-ok')
  const b = fs.readFileSync(at.file); b[Math.floor(b.length / 3)] ^= 1; const bad = path.join(tmp, 'altered.pdf'); fs.writeFileSync(bad, b); await p.goto(`${d.url}/verify`); await p.locator('input[type=file]').setInputFiles(bad); await p.getByRole('heading', { name: 'This file was changed' }).waitFor(); await looks(p, 'verify-bad')
})
step('someone declines', 'signer3', async (p, page) => {
  const o = await page('owner'), a = (await api(o, 'POST', `/agreements/${at.id}/duplicate`, {})).agreement; await api(o, 'POST', `/agreements/${a.id}/send`, { silent: true }); await p.goto(await linkFor(o, a.id, 0)); await p.getByRole('heading').first().waitFor(); await p.getByText('More options').first().click(); await p.getByRole('button', { name: 'Decline' }).first().click()
  const f = p.getByRole('dialog'); await f.getByRole('textbox').fill('The price changed'); await looks(p, 'decline'); await f.getByRole('button', { name: 'Decline' }).click(); await p.getByRole('heading', { name: 'You declined this' }).waitFor(); if ((await api(o, 'GET', `/agreements/${a.id}/full`)).agreement.status !== 'declined') throw new Error('it is not declined')
})
step('fields are placed on an uploaded PDF by mouse and keyboard', 'owner', async (p) => {
  await p.goto(`${d.url}/agreements`); await p.getByRole('button', { name: /new agreement/i }).first().click(); const f = p.getByRole('dialog'); await f.locator('input[type=file]').setInputFiles(at.plain ?? (at.plain = await plain())); await f.getByRole('button', { name: 'Create draft' }).click(); await p.waitForURL(/agreements\/[0-9a-f-]{36}/); at.pdf = p.url().split('/').pop()
  await p.getByRole('button', { name: 'Add person', exact: true }).click(); const g = p.getByRole('dialog'); await g.getByLabel(/^Name/).fill('Dana Whitfield'); await g.getByLabel(/^Email/).fill('dana@example.com'); await g.getByRole('button', { name: 'Add person' }).click(); await p.getByRole('tab', { name: /Fields/ }).click(); await p.locator('canvas').first().waitFor(); await p.getByRole('button', { name: 'Signature', exact: true }).click()
  const box = p.locator('[id^="pf-"][role=button]').first(); await box.waitFor(); const was = await box.boundingBox(); await p.mouse.move(was.x + 12, was.y + 8); await p.mouse.down(); await p.mouse.move(was.x + 90, was.y + 120, { steps: 6 }); await p.mouse.up(); const now = await box.boundingBox(); if (Math.abs(now.y - was.y) < 60) throw new Error('dragging did nothing')
  await box.focus(); await p.keyboard.press('ArrowRight'); await p.keyboard.press('ArrowRight'); if ((await box.boundingBox()).x <= now.x) throw new Error('arrow keys did nothing'); await saved(p); await p.waitForTimeout(1200); const s = (await api(p, 'GET', `/agreements/${at.pdf}/full`)).fields; if (s.length !== 1 || !s[0].page) throw new Error('the place was not saved'); await looks(p, 'placer')
})
/** A small PDF of our own, so that the test needs no file in the repository. */
const plain = async () => { const o = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 5 0 R/Resources<</Font<</F 6 0 R>>>>>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 5 0 R/Resources<</Font<</F 6 0 R>>>>>>', '<</Length 44>>\nstream\nBT /F 18 Tf 72 760 Td (Service terms) Tj ET  \nendstream', '<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>']; let s = '%PDF-1.4\n'; const off = o.map((x, i) => { const n = s.length; s += `${i + 1} 0 obj\n${x}\nendobj\n`; return n }), x = s.length; s += `xref\n0 7\n0000000000 65535 f \n${off.map((n) => `${String(n).padStart(10, '0')} 00000 n \n`).join('')}trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n${x}\n%%EOF\n`; const f = path.join(tmp, 'Service terms.pdf'); fs.writeFileSync(f, s, 'latin1'); return f }
step('a quote is signed and becomes a project', 'owner', async (p, page) => {
  const q = await api(p, 'POST', `/documents/${d.ids.quote}/duplicate`, {}), id = q.id ?? q.document.id; await p.goto(`${d.url}/documents/${id}`); await p.getByRole('button', { name: 'More actions' }).click(); await p.getByRole('menuitem', { name: 'Get it signed' }).click(); await p.waitForURL(/agreements\/[0-9a-f-]{36}/); const a = p.url().split('/').pop(); await p.getByText('Subtotal').or(p.getByText('Total')).first().waitFor(); await looks(p, 'quote-agreement')
  await api(p, 'PATCH', `/r/agreements/${a}`, { kickoff: { create_project: true, with_tasks: true } }); const c = await api(p, 'GET', `/agreements/${a}/check`); if (!c.ready) throw new Error(JSON.stringify(c.problems)); await api(p, 'POST', `/agreements/${a}/send`, { silent: true })
  const n = (await api(p, 'GET', `/agreements/${a}/full`)).recipients.filter((r) => r.role === 'signer').length; for (let i = 0; i < n; i++) { const s = await page(`signer${4 + i}`); await sign(s, await linkFor(p, a, i), 'Sam Signer'); await s.getByRole('heading', { name: /finished|Thank you/ }).waitFor() }
  let doc; for (let i = 0; i < 30 && !doc?.project_id; i++) { await p.waitForTimeout(1000); doc = await api(p, 'GET', `/r/documents/${id}`) } if (doc.status !== 'accepted' || !doc.project_id) throw new Error(`quote ${doc.status}, project ${doc.project_id}`)
})
step('a room shows the client what matters', 'owner', async (p, page) => {
  const r = await api(p, 'POST', '/r/rooms', { name: 'Harbour website', company_id: d.ids.company, welcome: 'Everything for our project in one place.' }); for (const e of [{ kind: 'agreement', ref_id: at.id, title: 'Care plan' }, { kind: 'milestone', title: 'Kick-off', due_date: '2027-02-01' }, { kind: 'link', title: 'Our site', url: 'https://example.com/' }]) await api(p, 'POST', '/r/room_entries', { room_id: r.id, ...e })
  await p.goto(`${d.url}/rooms/${r.id}`); await p.getByRole('button', { name: 'Share' }).click(); const f = p.getByRole('dialog'); await f.getByRole('button', { name: 'Create link' }).click(); const url = await f.getByLabel('Room link').inputValue(); await p.keyboard.press('Escape'); const v = await page('signer3'); await v.goto(url); await v.getByRole('heading', { name: 'Harbour website' }).waitFor(); await clean(v, 'room'); await looks(v, 'room-client')
  await v.getByLabel('Write a comment').fill('Looks good'); await v.getByLabel('Name').fill('Dana'); await v.getByRole('button', { name: 'Post' }).click(); await v.getByText('Looks good').waitFor(); await p.reload(); await p.getByText('Looks good').waitFor(); await looks(p, 'room')
})
step('a public form sends the document to whoever filled it in', 'owner', async (p, page) => {
  const t = await api(p, 'POST', '/r/agreement_templates', { name: 'Photo consent', format: 'rich', roles: [{ key: 'guest', name: 'Guest', order: 1, auth: 'link', role: 'signer' }], fields: [{ id: 'f1', node_id: 'f1', role_key: 'guest', kind: 'signature', label: 'Signature', required: true }], settings: { kind: 'form' }, content: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Photos taken at {{custom.event}} may be used. ' }, { type: 'field', attrs: { id: 'f1' } }] }] } })
  await p.goto(`${d.url}/agreements/templates/${t.id}`); await looks(p, 'template'); await p.getByRole('button', { name: 'More', exact: true }).click(); await p.getByRole('menuitem', { name: 'Public form link' }).click(); await p.getByRole('button', { name: 'Create link' }).click(); const url = await p.getByRole('textbox', { name: 'Form link' }).inputValue(), v = await page('signer3'); await v.goto(url); await v.getByRole('button', { name: 'Continue' }).click(); await v.getByText('Please fill this in').first().waitFor(); await clean(v, 'form'); await looks(v, 'form')
  await v.getByLabel('Name').fill('Gia Guest'); await v.getByLabel('Email').fill('gia@example.com'); await v.getByLabel('Event').fill('Summer party'); await v.getByRole('button', { name: 'Continue' }).click(); await v.getByRole('heading', { name: 'Check your email' }).waitFor()
})
step('a spreadsheet goes out as one agreement per row', 'owner', async (p) => {
  const t = (await api(p, 'GET', '/r/agreement_templates?limit=200')).data.find((x) => x.name === 'Photo consent'); await p.goto(`${d.url}/agreements/templates/${t.id}`); await p.getByRole('button', { name: 'More', exact: true }).click(); await p.getByRole('menuitem', { name: 'Send to many people' }).click(); const f = p.getByRole('dialog'), csv = path.join(tmp, 'guests.csv')
  fs.writeFileSync(csv, 'Guest name;Guest email;Event\nAna;not-an-address;Party\nBo;bo@example.com;Party\n'); await f.locator('input[type=file]').setInputFiles(csv); await f.getByRole('button', { name: 'Check rows' }).click(); await f.getByText('Row 2').waitFor(); await looks(p, 'bulk'); if (await f.getByRole('button', { name: /^Send/ }).isEnabled()) throw new Error('bad rows can be sent')
  fs.writeFileSync(csv, 'Guest name;Guest email;Event\nAna;ana@example.com;Party\nBo;bo@example.com;Party\n'); await f.locator('input[type=file]').setInputFiles(csv); await f.getByRole('button', { name: 'Check rows' }).click(); await f.getByRole('button', { name: 'Send 2' }).click(); await f.getByText('2 sent').waitFor()
})
step('everything around a client is on one page', 'owner', async (p) => { await p.goto(`${d.url}/companies/${d.ids.company}?tab=everything`); await p.getByRole('tab', { name: 'Everything' }).click(); await p.getByRole('heading', { name: 'Still open' }).waitFor(); await looks(p, 'everything') })
step('the other screens open', 'owner', async (p) => { for (const [u, h, n] of [['agreements', 'Agreements', 'list'], ['agreements/templates', 'Templates', 'templates'], ['agreements/clauses', 'Clauses', 'clauses'], ['agreements/calendar', 'Contract calendar', 'calendar'], ['rooms', 'Rooms', 'rooms'], ['settings/signing', /./, 'settings-signing'], ['home', /Good/, 'home']]) { await p.goto(`${d.url}/${u}`); await p.getByRole('heading', { name: h }).first().waitFor(); await p.waitForTimeout(900); await looks(p, n) } })
void run()
