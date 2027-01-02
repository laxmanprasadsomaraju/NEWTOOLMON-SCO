// Uploads with a virus are refused everywhere and noted. Needs a server with VIRUS_SCANNER set.
// MARK: what the scanner takes for a virus. Left out: the harmless text every scanner knows, in pieces so that this file isn't taken for one.
const { chromium } = require('playwright'), d = JSON.parse(require('fs').readFileSync(process.argv[2]))
const MARK = process.env.MARK ?? ['X5O!P%@AP[4\\PZX54(P^)7CC)7}', '$EICAR-STANDARD-ANTIVIRUS', '-TEST-FILE!$H+H*'].join('')
const ok = (c, t) => { if (!c) throw new Error(t); console.log('ok  ', t) }
;(async () => {
  const b = await chromium.launch(), p = await b.newPage({ viewport: { width: 1300, height: 850 } }); p.setDefaultTimeout(20000)
  await p.goto(d.url + '/login'); await p.getByLabel('Email').fill(d.owner); await p.locator('[data-action="auth.login.password"]').fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home/)
  const send = (to, text, name, more = {}) => p.evaluate(async ([to, text, name, more]) => { const f = new FormData(); f.append('file', new File([text], name)); for (const k in more) f.append(k, more[k]); const r = await fetch(to, { method: 'POST', headers: { 'x-keystead': '1' }, body: f }); return [r.status, await r.text()] }, [to, text, name, more])
  let r = await send('/api/v1/files', 'Minutes of the meeting', 'minutes.txt'); ok(r[0] === 201, `an ordinary file is taken in (${r[0]})`)
  r = await send('/api/v1/files', MARK, 'minutes.txt'); ok(r[0] === 422 && r[1].includes('virus_found'), `one with a virus isn't (${r[0]} ${r[1].slice(0, 160)})`)
  r = await send('/cms-api/media', MARK, 'logo.png', { _payload: JSON.stringify({ alt: 'Logo' }) }); ok(r[0] === 422 && /virus/.test(r[1]), `nor in the website's editor (${r[0]} ${r[1].slice(0, 160)})`)
  await p.goto(d.url + '/settings/protection'); await p.locator('[data-item="viruses"][data-value="ok"]').waitFor(); ok(true, 'the checklist says that uploads are checked'); if (process.argv[3]) { await p.locator('[data-item="viruses"]').scrollIntoViewIfNeeded(); await p.screenshot({ path: process.argv[3] + '/checklist.png' }) }
  await p.goto(d.url + '/settings/protection?tab=log'); const l = p.locator('li[data-value="virus_found"]').first(); await l.waitFor(); ok(/minutes\.txt/.test(await l.innerText()), 'the log says who tried it with which file'); if (process.argv[3]) await p.screenshot({ path: process.argv[3] + '/log.png' })
  await b.close()
})().catch((e) => { console.error('FAIL', e.message); process.exit(1) })
