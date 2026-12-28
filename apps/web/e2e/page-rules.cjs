// Opens every page there is and looks at what the browser refused: nothing of ours, and everything somebody planted.
//   node apps/web/e2e/page-rules.cjs demo.json
const { chromium } = require('playwright'), fs = require('node:fs'), path = require('node:path')
const d = JSON.parse(fs.readFileSync(process.argv[2], 'utf8')), root = path.join(__dirname, '../src/app'), pages = []
const walk = (dir, at) => { for (const e of fs.readdirSync(dir, { withFileTypes: true })) if (e.isDirectory()) walk(path.join(dir, e.name), /^\(/.test(e.name) ? at : `${at}/${e.name}`); else if (e.name === 'page.tsx') pages.push(at || '/') }
walk(root, ''); const id = { boards: d.ids.board, projects: d.ids.project, companies: d.ids.company, documents: d.ids.invoice }
const urls = [...new Set(pages.map((p) => p.replace(/\[\[?\.\.\.[^\]]+\]\]?/, '').replace(/\[[^\]]+\]/g, id[p.split('/')[1]] ?? '00000000-0000-0000-0000-000000000000').replace(/\/$/, '') || '/'))]
const OUT = ['login', 'signup', 'forgot', 'reset', 'invite', 'f', 'e', 's', 'sign', 'room', 'book', 'booking', 'booked', 'agreement-form', 'verify', 'privacy']
const HOLD = () => { window.__no = []; document.addEventListener('securitypolicyviolation', (e) => window.__no.push(`${e.effectiveDirective} ${e.blockedURI} ${e.sourceFile ?? ''}:${e.lineNumber}`)) }
const PLANT = () => { window.__ran = 0; const s = document.createElement('div'); s.innerHTML = '<img src="/none.png" onerror="window.__ran=1"><a id="planted" href="javascript:window.__ran=2">x</a>'; document.body.append(s); const c = document.createElement('script'); c.textContent = 'window.__ran=3'; document.body.append(c); s.querySelector('#planted').click() }
void (async () => {
  const b = await chromium.launch(), bad = []; let n = 0
  const run = async (list, signed) => {
    const c = await b.newContext({ viewport: { width: 1280, height: 800 } }); await c.addInitScript(HOLD); const first = await c.newPage()
    if (signed) { await first.goto(`${d.url}/login`); await first.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await first.getByLabel(/email/i).fill(d.owner); await first.getByLabel(/password/i).first().fill(d.password); await first.keyboard.press('Enter'); await first.waitForURL(/home/) }
    const todo = [...list]; const one = async () => { const p = await c.newPage(); for (let u; (u = todo.shift());) {
      try { const r = await p.goto(d.url + u, { waitUntil: 'domcontentloaded' }); await p.waitForTimeout(900); const own = await p.evaluate(() => window.__no); if (own.length) bad.push(`${u}: refused ${[...new Set(own)].slice(0, 3).join(' | ')}`)
        if (r && r.status() >= 500) bad.push(`${u}: ${r.status()}`)
        await p.evaluate(PLANT); await p.waitForTimeout(250); const ran = await p.evaluate(() => window.__ran); if (ran) bad.push(`${u}: a planted script ran (${ran})`); n++ } catch (e) { bad.push(`${u}: ${e.message.split('\n')[0]}`) } } await p.close() }
    await Promise.all([one(), one(), one(), one()]); await c.close()
  }
  const out = (u) => OUT.includes(u.split('/')[1]); await run(urls.filter((u) => !out(u)), true); await run(urls.filter(out), false)
  // The same without the rules: here the planted script has to run, or this check would see nothing.
  const free = await (await b.newContext({ bypassCSP: true })).newPage(); await free.goto(`${d.url}/login`); await free.evaluate(PLANT); await free.waitForTimeout(400); if (!(await free.evaluate(() => window.__ran))) bad.push('the check itself notices nothing')
  await b.close(); if (n < 80) bad.push(`only ${n} pages opened`); console.log(bad.length ? `FAIL\n${bad.join('\n')}` : `ok   ${n} pages: every script of ours runs, no planted one does`); process.exit(bad.length ? 1 : 0)
})()
