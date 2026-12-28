// Passkeys, single sign-on, rules, open access and the security log in a real browser. Run it like core.cjs:
//   node apps/web/e2e/security.cjs demo.json [screenshot-dir]
// Single sign-on needs a provider the engine may reach and a domain proven without DNS. Start the engine with SSO_PRIVATE_HOSTS=127.0.0.1:8094
// and give DATABASE_URL here; without it those steps are left out, and said so.
const { chromium } = require('playwright'), { execFileSync } = require('node:child_process'), idp = require('./idp.cjs')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3], db = process.env.DATABASE_URL, port = Number(process.env.IDP_PORT) || 8094
const steps = []; let failed = 0, someone, provider
const step = (name, who, fn) => steps.push({ name, who, fn })
const is = (ok, why) => { if (!ok) throw new Error(why) }
const api = (p, method, path, body) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); const v = await r.json().catch(() => null); if (!r.ok) throw new Error(`${m} ${u} → ${r.status} ${JSON.stringify(v)}`); return v }, [method, path, body])
const fits = async (p) => is(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'the page scrolls sideways')
const act = (p, id) => p.locator(`[data-action="${id}"]`)
const pick = async (p, id, label) => { await act(p, id).first().click(); await p.getByRole('option', { name: label }).first().click() }
/** Chooses a rule and waits until the server has it: a page left at once takes the request with it. */
const rule = async (p, id, label) => { const kept = p.waitForResponse((r) => r.url().endsWith('/org/security') && r.request().method() === 'PATCH' && r.ok()); await pick(p, id, label); await kept }
const open = async (p, tab) => { await p.goto(`${d.url}/settings/protection?tab=${tab}`); await p.getByRole('tab', { selected: true }).waitFor() }
const signIn = async (p, email) => { await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel('Email').fill(email); await p.getByLabel('Password', { exact: true }).fill(d.password); await act(p, 'auth.parts.submit').click() }
const sql = (q) => execFileSync('psql', [db, '-Atqc', `set app.system = 'on'; ${q}`], { encoding: 'utf8' }).trim()
const run = async () => {
  const b = await chromium.launch(), people = {}
  const fresh = async (o = {}) => { const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 }, acceptDownloads: true, ...o }); c.setDefaultTimeout(10000); const p = await c.newPage(); p.bad = []; p.on('pageerror', (e) => p.bad.push(e.message)); p.on('response', (r) => r.status() >= 500 && r.url().startsWith(d.url) && p.bad.push(`${r.status()} ${r.url()}`)); p.on('console', (m) => /Content Security Policy/.test(m.text()) && p.bad.push(m.text().slice(0, 200))); return p }
  const page = async (who) => { if (!people[who]) { const p = await fresh(); if (d[who]) { await signIn(p, d[who]); await p.waitForURL(/home|portal/) } people[who] = p } return people[who] }
  // An earlier run's organisation may still hold the domain; its sign-in page would offer single sign-on to everybody here.
  if (db) sql("update core.org_domains set verified_at = null where domain = 'example.com'")
  if (db) provider = await idp.start(port, () => someone)
  for (const s of steps) {
    let p
    try { p = await page(s.who); p.bad.length = 0; await s.fn(p, fresh, page); if (p.bad.length) throw new Error(p.bad.join(' | ')); console.log('ok  ', s.name) } catch (e) { failed++; console.log('FAIL', s.name, '\n     ', e.message.split('\n').slice(0, 6).join('\n      ')) }
    if (shots && p) await p.screenshot({ path: `${shots}/${s.name.replace(/\W+/g, '-')}.png` })
  }
  if (!db) console.log('left out: single sign-on (no DATABASE_URL)')
  provider?.stop(); await b.close(); process.exit(failed ? 1 : 0)
}

step('the checklist says what is open and leads there', 'owner', async (p) => {
  await p.goto(`${d.url}/settings/protection`); await p.locator('[data-item="two_factor"]').waitFor(); is((await p.locator('[data-action="settings.protection.point"]').count()) === 12, 'points are missing'); await fits(p)
  await p.locator('[data-item="sessions"] button').click(); await p.getByText('What people may hand out').waitFor()
})
step('tabs work with the keyboard', 'owner', async (p) => { await open(p, 'overview'); await p.getByRole('tab', { name: 'Checklist' }).focus(); await p.keyboard.press('ArrowRight'); await p.getByText('1. Your email domains').waitFor() })
step('an administrator reads, an owner changes', 'manager', async (p) => { await p.goto(`${d.url}/settings/protection`); await p.getByText("You can't change this").waitFor() })
step('rules are kept and hold at once', 'owner', async (p, _, page) => {
  await open(p, 'rules'); await rule(p, 'settings.protection.rules.idle-time', 'After 4 hours'); await rule(p, 'settings.protection.rules.token-life', '90 days'); await rule(p, 'settings.protection.rules.tokens', 'Owners and admins')
  await p.reload(); await act(p, 'settings.protection.rules.idle-time').getByText('After 4 hours').waitFor()
  await p.goto(`${d.url}/settings/api`); await act(p, 'settings.api-access.new-token').click(); await act(p, 'settings.api-access.expires').click(); await p.getByRole('option', { name: 'In 90 days' }).waitFor(); is(!(await p.getByRole('option', { name: 'Never' }).count()), 'a token may still live for ever'); await p.keyboard.press('Escape'); await p.keyboard.press('Escape')
  const m = await page('member'); await m.goto(`${d.url}/settings/api`); await m.getByText('Ask an administrator').waitFor(); is(!(await act(m, 'settings.api-access.new-token').count()), 'a member is offered a token')
})
step('nobody locks themselves out with a network', 'owner', async (p) => {
  await open(p, 'rules'); const box = act(p, 'settings.protection.rules.networks'); if (!(await box.count())) { await p.getByText('PROXY_SECRET').waitFor(); return }
  await box.fill('192.0.2.0/24'); await act(p, 'settings.protection.rules.save-networks').click(); await p.getByText('you would lock yourself out').waitFor(); await act(p, 'settings.protection.rules.add-my-address').click(); is((await box.inputValue()).split('\n').length === 2, 'the address was not added')
})
step('a passkey is made, signs in and is kept', 'owner', async (p) => {
  const cdp = await p.context().newCDPSession(p); await cdp.send('WebAuthn.enable'); await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } })
  await p.goto(`${d.url}/settings/security`); await act(p, 'settings.security.add-passkey').click(); const f = p.getByRole('dialog'); await f.getByLabel('Name').fill('Test key'); await f.getByLabel('Your password').fill('wrong-password-1'); await act(p, 'settings.security.passkey.go').click(); await f.getByRole('alert').or(f.getByText(/incorrect|wrong/i)).first().waitFor()
  await f.getByLabel('Your password').fill(d.password); await act(p, 'settings.security.passkey.go').click(); await p.getByRole('dialog', { name: 'Save your recovery codes' }).waitFor(); await act(p, 'settings.security.i-wrote-them-down').click(); await act(p, 'settings.security.done').click(); await p.getByText('Test key').waitFor()
  await api(p, 'POST', '/auth/logout'); await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await act(p, 'auth.login.passkey').click(); await p.waitForURL(/home/); is((await api(p, 'GET', '/auth/me')).signed_in_with === 'passkey', 'not signed in with the passkey')
})
step('a password alone no longer opens that account', 'visitor', async (p) => { await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel('Email').fill(d.owner); await p.getByLabel('Password', { exact: true }).fill('not-the-password'); await act(p, 'auth.parts.submit').click(); await p.getByText('Email or password is incorrect').waitFor(); await signIn(p, d.owner); await p.getByRole('heading', { name: 'Two-step verification' }).waitFor() })
step('a lost device is signed out', 'owner', async (p, _, page) => {
  await page('consultant'); await open(p, 'access'); await p.getByRole('button', { name: 'Sign out Priya Nair' }).click(); await p.getByRole('dialog').or(p.getByRole('alertdialog')).getByRole('button', { name: 'Sign out' }).click(); await p.getByRole('button', { name: 'Sign out Priya Nair' }).waitFor({ state: 'detached' })
  const c = await page('consultant'); await c.goto(`${d.url}/home`); await c.waitForURL(/login/)
})
if (db) {
  step('a domain shows the record to add', 'owner', async (p) => {
    await open(p, 'sign-in'); await act(p, 'settings.protection.sign-in.domain').fill('Example.COM'); await act(p, 'settings.protection.sign-in.add-domain').click(); await p.getByText('Waiting for the record').waitFor(); is((await p.getByLabel('Value of the record').inputValue()).startsWith('keystead-verify='), 'no record'); await fits(p)
    sql(`update core.org_domains set verified_at = now() where domain = 'example.com' and org_id = '${(await api(p, 'GET', '/auth/me')).org.id}'`); await p.reload(); await p.getByText('Verified', { exact: true }).waitFor()
  })
  step('a provider is connected, tested and switched on', 'owner', async (p) => {
    await open(p, 'sign-in'); await act(p, 'settings.protection.sign-in.connect').click(); const f = p.getByRole('dialog'); await f.getByLabel('Name', { exact: true }).fill('Northlight'); await f.getByLabel('Address of the provider').fill('http://10.0.0.1'); await f.getByLabel('Client ID').fill(provider.id); await f.getByLabel('Client secret').fill(provider.secret); await act(p, 'settings.protection.sign-in.connection.save').click(); await f.locator('[aria-invalid="true"]').first().waitFor()
    await f.getByLabel('Address of the provider').fill(provider.issuer); await act(p, 'settings.protection.sign-in.connection.save').click(); await f.waitFor({ state: 'detached' }); is(await act(p, 'settings.protection.sign-in.enabled').isDisabled(), 'can be switched on untested')
    someone = { sub: 'new-1', email: 'sam-new@example.com', name: 'Sam New', groups: ['Designers'] }; await act(p, 'settings.protection.sign-in.test').click(); await p.getByText(/The test .* worked/).waitFor(); await p.getByText('Groups: Designers').waitFor(); await act(p, 'settings.protection.sign-in.enabled').click(); await p.locator('[data-action="settings.protection.sign-in.enabled"][data-state="checked"]').waitFor()
    await act(p, 'settings.protection.sign-in.group').fill('Designers'); await act(p, 'settings.protection.sign-in.add-group').click(); await pick(p, 'settings.protection.sign-in.group-team', /./)
  })
  step('somebody new signs in through it and gets the team', 'newcomer', async (p, _, page) => {
    someone = { sub: 'new-1', email: `sam-${Date.now()}@example.com`, name: 'Sam New', groups: ['Designers'] }; await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel('Email').fill(someone.email); await p.getByLabel('Email').blur(); await p.getByRole('button', { name: 'Continue with Northlight' }).click(); await p.waitForURL(/home/)
    const me = await api(p, 'GET', '/auth/me'); is(me.signed_in_with === 'sso' && me.role === 'member' && me.user.email === someone.email, JSON.stringify(me.role)); const o = await page('owner'), all = await api(o, 'GET', '/org/members'); is(all.find((m) => m.user_id === me.user.id).team_ids.length === 1, 'no team')
  })
  step('an account nobody proved is not taken over', 'visitor2', async (p, fresh) => {
    // Anyone may register an address that isn't theirs. The account it belongs to elsewhere must not open.
    const email = `taken-${Date.now()}@example.com`, q = await fresh(); await q.goto(`${d.url}/login`); const open = await q.evaluate(async (b) => (await fetch('/api/v1/auth/register', { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify(b) })).ok, { name: 'Early Bird', email, password: d.password, org_name: 'Elsewhere' }); await q.close(); if (!open) return
    someone = { sub: 'later', email, name: 'Later', groups: [] }; await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel('Email').fill(email); await p.getByLabel('Email').blur(); await p.getByRole('button', { name: 'Continue with Northlight' }).click(); await p.getByText('nobody has shown yet that it is yours').waitFor()
  })
  step('it becomes the only way in, except for owners', 'owner', async (p, fresh) => {
    await open(p, 'sign-in'); await pick(p, 'settings.protection.sign-in.required', 'For people in your domains'); await p.getByRole('button', { name: 'Require it' }).click(); await act(p, 'settings.protection.sign-in.required').getByText('For people in your domains').waitFor()
    const m = await fresh(); await m.goto(`${d.url}/login`); await m.getByLabel('Email').fill(d.member); await m.getByLabel('Email').blur(); await m.getByRole('button', { name: 'Use a password instead' }).click(); await m.getByLabel('Password', { exact: true }).fill(d.password); await act(m, 'auth.parts.submit').click(); await m.getByText('One more step').waitFor(); await m.close()
    is((await api(p, 'GET', '/auth/me')).role === 'owner', 'the owner was locked out')
  })
  step('provisioning gives an address and a token once', 'owner', async (p) => {
    await open(p, 'sign-in'); await act(p, 'settings.protection.sign-in.start-provisioning').click(); const f = p.getByRole('dialog', { name: 'Copy the token' }), token = await f.getByLabel('Token', { exact: true }).inputValue(); is(token.startsWith('ks_scim_'), 'no token'); await act(p, 'settings.protection.sign-in.scim-token.done').click()
    const r = await p.request.get(`${d.url}/api/v1/scim/v2/Users?count=1`, { headers: { authorization: `Bearer ${token}` } }); is(r.ok(), `SCIM says ${r.status()}`); is((await r.json()).Resources.length <= 1, 'wrong list')
  })
  step('rules are taken back', 'owner', async (p) => { await open(p, 'sign-in'); await pick(p, 'settings.protection.sign-in.required', 'No, passwords work too'); await act(p, 'settings.protection.sign-in.required').getByText('No, passwords').waitFor(); await api(p, 'PATCH', '/org/security', { idle_minutes: null, tokens: 'anyone', token_max_days: null }) })
}
step('the log tells it and checks out', 'owner', async (p) => {
  await open(p, 'log'); await p.getByText('signed in with passkey').first().waitFor(); await act(p, 'settings.protection.log.check').click(); await p.getByText('are in place and unchanged').waitFor(); await fits(p)
  await act(p, 'settings.protection.log.only-refused').click(); await p.getByText("couldn't sign in").first().waitFor(); const [f] = await Promise.all([p.waitForEvent('download'), p.locator('[data-action="settings.protection.log.download"][data-value="csv"]').click()]); is(/\.csv$/.test(f.suggestedFilename()), f.suggestedFilename())
})
step('it fits a phone, light and dark', 'owner', async (p, fresh) => {
  const state = await p.context().storageState()
  for (const colorScheme of ['light', 'dark']) { const q = await fresh({ viewport: { width: 390, height: 844 }, colorScheme, storageState: state }); for (const t of ['overview', 'sign-in', 'rules', 'access', 'log']) { await open(q, t); await q.waitForLoadState('networkidle'); await fits(q); if (shots) await q.screenshot({ path: `${shots}/phone-${colorScheme}-${t}.png`, fullPage: false }) } await q.goto(`${d.url}/settings/security`); await q.getByText('Passkeys').first().waitFor(); await fits(q); await q.close() }
})
run()
