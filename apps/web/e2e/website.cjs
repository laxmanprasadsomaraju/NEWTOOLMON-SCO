/* The public website: seen without signing in, on a desk, a phone, without motion and without a mouse. node e2e/website.cjs http://localhost:3000 */
const { chromium, devices } = require('playwright'), U = (process.argv[2] ?? 'http://localhost:3000').replace(/\/$/, ''); let bad = 0
const ok = (what, yes, more = '') => { if (!yes) bad++; console.log(yes ? 'ok  ' : 'FAIL', what, yes ? '' : more) }
;(async () => {
  const b = await chromium.launch()
  const open = async (opt = {}) => { const c = await b.newContext(opt), p = await c.newPage(), errors = []; p.on('pageerror', (e) => errors.push(e.message)); p.on('console', (m) => m.type() === 'error' && errors.push(m.text())); p.on('response', (r) => r.status() >= 400 && errors.push(`${r.status()} ${r.url()}`)); await p.goto(U + '/welcome'); await p.waitForSelector('[data-ready]'); return { p, errors, done: () => c.close() } }
  const wide = (p) => p.evaluate(() => document.documentElement.scrollWidth - innerWidth)
  await Promise.all([
    (async () => { const { p, errors, done } = await open({ viewport: { width: 1440, height: 900 } })
      ok('one main heading', (await p.locator('h1').count()) === 1)
      const size = () => p.locator('.ws-arch').evaluate((e) => e.getBoundingClientRect().width), before = await size(); await p.evaluate(() => scrollTo(0, innerHeight * 0.6)); await p.waitForTimeout(300); ok('scrolling leads into the door', (await size()) > before * 1.5)
      const large = p.locator('.ws-large'); for (const [n, t] of [[1, 'Deal'], [2, 'Quote'], [3, 'Project'], [4, 'Hours'], [5, 'Invoice']]) { await p.locator(`.ws-two > ol > li:nth-child(${n})`).evaluate((e) => e.scrollIntoView({ block: 'center' })); await p.waitForTimeout(250); const x = await large.innerText(); ok(`the story shows ${t}, with the same figure`, x.startsWith(t) && x.includes('€17,380.00'), x) }
      const first = p.getByRole('tab').first(); await first.focus(); for (let i = 1; i < 6; i++) { await p.keyboard.press('ArrowDown'); const img = p.locator('.ws-view img'); await img.evaluate((e) => e.decode()); ok(`role ${i + 1} by keyboard, with its picture`, (await p.getByRole('tab').nth(i).getAttribute('aria-selected')) === 'true') }
      await p.getByRole('button', { name: 'Send message' }).click(); ok('the agent waits for a yes', await p.getByText('Sent, and noted in the log').isVisible())
      await p.locator('summary').first().click(); ok('a question opens', await p.locator('details p').first().isVisible())
      ok('nothing wider than the window', (await wide(p)) <= 0); ok('no errors', !errors.length, errors.join('\n')); await done() })(),
    (async () => { const { p, errors, done } = await open({ ...devices['iPhone 14'] }); ok('phone: nothing wider than the window', (await wide(p)) <= 0); ok('phone: each step has its own picture', await p.locator('.ws-small').first().isVisible()); ok('phone: no errors', !errors.length, errors.join('\n')); await done() })(),
    (async () => { const { p, done } = await open({ reducedMotion: 'reduce', viewport: { width: 1280, height: 800 } }); ok('less motion: the door takes one screen', Math.round(await p.locator('.ws-door').evaluate((e) => e.offsetHeight)) <= 801); await p.evaluate(() => scrollTo(0, 300)); await p.waitForTimeout(200); ok('less motion: the headline stays', (await p.locator('.ws-words').evaluate((e) => getComputedStyle(e).opacity)) === '1'); await done() })(),
    (async () => { const c = await b.newContext({ javaScriptEnabled: false }), p = await c.newPage(); await p.goto(U + '/welcome'); ok('without scripts: the texts are there', (await p.locator('h2').count()) >= 5 && (await p.locator('.ws-questions h2').isVisible())); await c.close() })(),
  ])
  await b.close(); process.exit(bad ? 1 : 0)
})().catch((e) => { console.error(e); process.exit(1) })
