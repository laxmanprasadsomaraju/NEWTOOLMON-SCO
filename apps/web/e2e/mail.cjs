// Connecting a mailbox, reading and answering mail with a client, contacts. Google and Microsoft are a stand-in on this machine, which the
// server asks because of MAIL_PROVIDERS_URL=http://$MAIL_HOST:8098. Run it like core.cjs:
//   node apps/web/e2e/mail.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright'), http = require('node:http')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], HOST = process.env.MAIL_HOST ?? '127.0.0.1'
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const api = async (p, m, u, x) => { const r = await p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return { status: r.status, body: await r.json().catch(() => null) } }, [m, u, x]); if (r.status >= 400) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(r.body)}`); return r.body }
const is = (ok, why) => { if (!ok) throw new Error(why) }
let at = 0; const shot = async (p, name) => { if (shots) { await p.waitForTimeout(400); await p.screenshot({ path: `${shots}/${String(++at).padStart(2, '0')}-${name}.png` }) } }
const on = (p, id) => p.locator(`[data-action="${id}"]`)
const b64 = (s) => Buffer.from(s).toString('base64url'), sent = [], h = (name, value) => ({ name, value })
const MAILS = { m1: ['Mara Lind <mara@lind-and-sons.example>', 'me@demo.example', 'Dates for the workshop', '<p>Hello,</p><p>the <b>12th</b> or the 14th suits us. Who joins from your side?</p><p>Mara</p>', 1766570000000, 'agenda.pdf'], m2: ['me@demo.example', 'mara@lind-and-sons.example', 'Notes from Monday', '<p>As promised, the notes.</p>', 1766480000000], m0: ['Mara Lind <mara@lind-and-sons.example>', 'me@demo.example', 'First question', '<p>May we talk?</p>', 1760000000000] }
const mail = (id) => { const m = MAILS[id]; return { id, threadId: `t${id}`, internalDate: String(m[4]), snippet: m[3].replace(/<[^>]+>/g, ' ').trim(), payload: { mimeType: 'multipart/mixed', headers: [h('From', m[0]), h('To', m[1]), h('Subject', m[2]), h('Message-ID', `<${id}-${d.url.length}@x.example>`)], parts: [{ mimeType: 'text/html', body: { data: b64(m[3]) } }, ...(m[5] ? [{ filename: m[5], body: {} }] : [])] } } }
const stand = http.createServer((q, r) => {
  let body = ''; q.on('data', (c) => (body += c)).on('end', () => {
    const u = new URL(q.url, 'http://x'), say = (v, s = 200) => { r.writeHead(s, { 'content-type': 'application/json' }); r.end(JSON.stringify(v)) }, path = u.pathname
    if (path.includes('/auth') && u.searchParams.get('redirect_uri')) { const to = new URL(u.searchParams.get('redirect_uri')); to.searchParams.set('state', u.searchParams.get('state')); to.searchParams.set('code', 'good'); r.writeHead(302, { location: String(to) }); return r.end() }
    if (path.endsWith('/token')) return say({ access_token: 'open', refresh_token: 'lasting', expires_in: 3599, scope: 'gmail.readonly gmail.send' })
    if (path.endsWith('/userinfo')) return say({ email: 'me@demo.example', name: 'Me' })
    if (path.endsWith('/connections')) return say({ connections: [{ names: [{ givenName: 'Mara', familyName: 'Lind' }], emailAddresses: [{ value: 'mara@lind-and-sons.example' }] }, { names: [{ givenName: 'Ito', familyName: 'Baker' }], emailAddresses: [{ value: 'ito@harbour.example' }], organizations: [{ name: 'Harbour Works', title: 'Head of planning' }] }] })
    if (path.endsWith('/messages/send')) { sent.push(JSON.parse(body)); const t = Buffer.from(sent.at(-1).raw, 'base64url').toString(); MAILS.s1 = ['me@demo.example', 'mara@lind-and-sons.example', /Subject: (.*)/.exec(t)[1].trim(), '<p>The 14th, with two of us.</p>', Date.now()]; return say({ id: 's1' }) }
    if (path.endsWith('/messages')) return say(u.searchParams.get('pageToken') ? { messages: [{ id: 'm0' }] } : { messages: [...(MAILS.s1 ? [{ id: 's1' }] : []), { id: 'm1' }, { id: 'm2' }], nextPageToken: 'older' })
    const id = path.split('/').at(-1); return MAILS[id] ? say(mail(id)) : say({}, 200)
  })
})
const main = async () => {
  await new Promise((ok, no) => stand.once('error', no).listen(8098, HOST, ok)); const b = await chromium.launch(); const people = {}
  const page = async (who) => {
    if (people[who]) return people[who]
    const c = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2 }); c.setDefaultTimeout(15000); const p = await c.newPage(); p.bad = []
    p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`))
    await p.goto(`${d.url}/login`); await on(p, 'auth.parts.submit').and(p.locator(':enabled')).waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL((u) => !u.pathname.startsWith('/login'))
    return (people[who] = p)
  }
  for (const s of steps) { let p; try { p = await page(s.who); p.bad.length = 0; await s.fn(p, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ')); if (p) await p.screenshot({ path: `${shots ?? '.'}/fail-mail-${failed}.png` }).catch(() => {}) } }
  await b.close(); stand.close(); process.exit(failed ? 1 : 0)
}
const made = {}
step('an owner sets Google up', 'owner', async (p) => {
  made.company = (await api(p, 'POST', '/r/companies', { name: 'Lind and Sons', kind: 'client' })).id; await api(p, 'POST', '/r/contacts', { first_name: 'Mara', last_name: 'Lind', email: 'mara@lind-and-sons.example', company_id: made.company })
  await p.goto(`${d.url}/settings/mailboxes`); await on(p, 'mail.settings.set-up').first().click(); is((await on(p, 'mail.settings.redirect').inputValue()).endsWith('/api/v1/mailboxes/callback'), 'no address to register'); await shot(p, 'set-up')
  await on(p, 'mail.settings.client-id').fill('our-app'); await on(p, 'mail.settings.client-secret').fill('hush'); await on(p, 'mail.settings.save').click(); await p.getByText('Set up · 0 mailboxes connected').waitFor()
})
step('a member connects from the client’s page and is back there', 'member', async (p) => {
  await p.goto(`${d.url}/companies/${made.company}?tab=emails`); await on(p, 'mail.emails.connect').first().click(); await p.getByText('Dates for the workshop').waitFor(); is(p.url().includes(`/companies/${made.company}`), p.url()); await shot(p, 'mails')
})
step('older mail comes below, and a mail opens in place', 'member', async (p) => {
  await on(p, 'mail.emails.older').click(); await p.getByText('First question').waitFor(); await on(p, 'mail.emails.older').waitFor({ state: 'detached' }); await on(p, 'mail.emails.open').first().click(); await p.getByText('the 12th or the 14th suits us. Who joins from your side?', { exact: false }).last().waitFor(); await p.getByText('agenda.pdf (in your mailbox)').waitFor(); await shot(p, 'open')
})
step('a mail goes into the history, where a colleague reads it', 'member', async (p, page) => {
  await on(p, 'mail.emails.keep').click(); await p.getByText('In the history').first().waitFor(); const o = await page('owner'); await o.goto(`${d.url}/companies/${made.company}?tab=activities`); await o.getByText('Dates for the workshop').first().waitFor()
  await o.goto(`${d.url}/companies/${made.company}?tab=emails`); await on(o, 'mail.emails.connect').first().waitFor(); is(!(await o.getByText('Notes from Monday').count()), 'somebody else’s mail')
})
step('an answer is sent and kept', 'member', async (p) => {
  await on(p, 'mail.emails.answer').click(); is((await on(p, 'mail.write.to').inputValue()) === 'mara@lind-and-sons.example', 'wrong person'); await on(p, 'mail.write.text').fill('The 14th, with two of us.'); await shot(p, 'answer'); await on(p, 'mail.write.send').click(); await on(p, 'mail.write.send').waitFor({ state: 'detached' })
  is(sent.length === 1 && sent[0].threadId === 'tm1', JSON.stringify(sent)); await p.getByText('Re: Dates for the workshop').first().waitFor(); is((await api(p, 'GET', `/r/activities?filter=${encodeURIComponent(JSON.stringify({ field: 'company_id', op: 'eq', value: made.company }))}`)).data.length === 2, 'not in the history')
})
step('contacts come over once', 'member', async (p) => {
  await p.goto(`${d.url}/contacts`); await on(p, 'mail.contacts.from-mailbox').click(); await p.getByText('Already here').waitFor(); await on(p, 'mail.contacts.all').click(); await shot(p, 'contacts'); await on(p, 'mail.contacts.add').click(); await p.getByText('1 contact added').waitFor(); await p.getByText('Ito Baker').first().waitFor()
})
step('a series goes to a contact from the member’s mailbox', 'member', async (p) => {
  await p.goto(`${d.url}/email-series`); await on(p, 'mail.series.new').first().click(); await on(p, 'mail.series.name').fill('After the workshop'); await on(p, 'mail.series.subject').first().fill('Next steps, {first_name}'); await on(p, 'mail.series.text').first().fill('Dear {first_name},\n\nshall we plan the next one?'); await on(p, 'mail.series.text').nth(1).fill('Did my mail reach you?'); await shot(p, 'series'); await on(p, 'mail.series.save').click(); await on(p, 'mail.series.open').waitFor()
  await p.goto(`${d.url}/contacts`); await p.getByRole('row', { name: /Mara/ }).getByRole('checkbox').click(); await on(p, 'crm.contacts-page.series').click(); await on(p, 'mail.series.start-series').click(); await p.getByRole('option', { name: 'After the workshop' }).click(); await on(p, 'mail.series.start-example').click(); await p.getByText('Next steps, Mara').waitFor(); await shot(p, 'start'); await on(p, 'mail.series.start-go').click(); await p.getByText('Started for 1 person').waitFor()
  for (let i = 0; i < 50 && sent.length < 2; i++) await p.waitForTimeout(2000); is(sent.length === 2, 'no mail left'); const text = Buffer.from(sent[1].raw, 'base64url').toString().replace(/=\r\n/g, ''); is(text.includes('Dear Mara') && text.includes('/unsubscribe/'), text); await p.waitForTimeout(1500)
  await p.goto(`${d.url}/email-series?tab=people`); await p.getByText('1 of 2 sent').waitFor(); await shot(p, 'people'); made.stop = /\/unsubscribe\/([\w.-]+)/.exec(text.split('No more emails')[1])[1]
})
step('the contact wants no more, without an account', 'member', async (p) => {
  const c = await p.context().browser().newContext(), q = await c.newPage(); await q.goto(`${d.url}/unsubscribe/${made.stop}`); await q.getByRole('button', { name: 'Stop sending it' }).click(); await q.getByText('no longer gets these emails').waitFor(); await c.close(); await p.reload(); await p.getByText('Unsubscribed').waitFor()
})
step('an owner gives points, and lists show who comes first', 'owner', async (p) => {
  const c = await api(p, 'POST', '/r/deals', { name: 'Quay relaunch', value: 90000, company_id: made.company }); await p.goto(`${d.url}/scores?for=contacts`); await on(p, 'crm.scores.add-ready').and(p.locator('[data-item="Answered our mails"]')).click(); await on(p, 'crm.scores.open').waitFor()
  await p.getByRole('tab', { name: 'Deals' }).click(); await on(p, 'crm.scores.new').click(); await on(p, 'crm.scores.name').fill('Worth it'); await on(p, 'crm.scores.points').fill('30'); await on(p, 'filter-builder.add-condition').click(); await on(p, 'filter-builder.field').click(); await p.getByRole('option', { name: 'Value', exact: true }).click(); await on(p, 'filter-builder.comparison').click(); await p.getByRole('option', { name: /at least|≥|or more/i }).first().click(); await p.getByRole('dialog').locator('[data-item="0"] input').last().fill('80000'); await p.getByText(/^Fits \d+ deals? now/).waitFor(); await shot(p, 'rule'); await on(p, 'crm.scores.save').click(); await on(p, 'crm.scores.open').waitFor(); await shot(p, 'scores')
  is((await api(p, 'GET', `/r/deals/${c.id}`)).score === 30, 'no score'); await p.goto(`${d.url}/deals?view=list&deal=${c.id}`); await on(p, 'crm.scores.why').click(); await p.getByText('Why 30').waitFor(); await p.getByRole('dialog').getByText('Worth it').waitFor(); await shot(p, 'why')
})
step('disconnecting forgets the mailbox, and phones show all of it', 'member', async (p) => {
  await p.setViewportSize({ width: 390, height: 800 }); await p.goto(`${d.url}/companies/${made.company}?tab=emails`); await p.getByText('Notes from Monday').waitFor(); is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'wider than the phone'); await shot(p, 'phone'); await p.goto(`${d.url}/settings/mailboxes`); await on(p, 'mail.settings.disconnect').click(); await p.getByRole('alertdialog').or(p.getByRole('dialog')).getByRole('button', { name: 'Disconnect' }).click(); await on(p, 'mail.settings.disconnect').waitFor({ state: 'detached' }); is(!(await api(p, 'GET', '/mailboxes')).data.length, 'still there')
})
main()
