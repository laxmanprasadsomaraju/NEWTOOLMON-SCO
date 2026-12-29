// Two people in one page of text: faces, cursors, typing at once, away from the network, undo. Run it like core.cjs:
//   node apps/web/e2e/together.cjs demo.json [screenshot-dir]
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), shots = process.argv[3]
const steps = []; let failed = 0
const step = (name, who, fn) => steps.push({ name, who, fn })
const call = (p, m, u, x) => p.evaluate(async ([m, u, x]) => { const r = await fetch(`/api/v1${u}`, { method: m, headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: x && JSON.stringify(x) }); return { status: r.status, body: await r.json().catch(() => null) } }, [m, u, x])
const api = async (p, m, u, x) => { const r = await call(p, m, u, x); if (r.status >= 400) throw new Error(`${m} ${u} ${r.status} ${JSON.stringify(r.body)}`); return r.body }
const is = (ok, why) => { if (!ok) throw new Error(why) }
let at = 0; const shot = async (p, name) => { if (shots) await p.screenshot({ path: `${shots}/${String(++at).padStart(2, '0')}-${name}.png` }) }
const made = {}, box = (p) => p.locator('.ProseMirror[contenteditable=true]'), para = (p, i) => box(p).locator(':scope > p').nth(i)
/** The text without what is only drawn over it. */
const text = (p) => p.evaluate(() => { const c = document.querySelector('.ProseMirror').cloneNode(true); c.querySelectorAll('.other-caret').forEach((x) => x.remove()); return [...c.children].map((x) => x.textContent) })
const calm = async (p) => is(!(await p.getByText('Someone else saved this page').count()), 'asks which version to keep')
/** Both show the same, it is what the server has, and every word is in it once. */
const agree = async (a, b, words) => {
  let x, y, z; for (let i = 0; i < 60; i++) { await a.waitForTimeout(250); x = await text(a); y = await text(b); z = (await api(a, 'GET', `/r/docs/${made.id}`)).content.content.map((n) => (n.content ?? []).map((t) => t.text ?? '').join('')); const s = JSON.stringify(x); if (s === JSON.stringify(y) && s === JSON.stringify(z) && words.every((w) => s.split(w).length === 2)) { await calm(a); await calm(b); return x } }
  throw new Error(`they differ, or words are missing: ${JSON.stringify({ x, y, z })}`)
}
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

const p_ = (t) => ({ type: 'paragraph', ...(t && { content: [{ type: 'text', text: t }] }) })
step('both see each other', 'owner', async (p, page) => {
  made.id = (await api(p, 'POST', '/r/docs', { title: 'Kick-off notes', content: { type: 'doc', content: ['We meet on Monday.', 'The budget is open.', 'Next steps'].map(p_) } })).id
  await p.goto(`${d.url}/docs/${made.id}`); await box(p).waitFor(); const m = await page('manager'); await m.goto(`${d.url}/docs/${made.id}`); await box(m).waitFor()
  for (const x of [p, m]) await x.getByRole('group', { name: /^Also here: / }).waitFor()
})
step('two people type at once, in different lines and in the same one', 'owner', async (p, page) => {
  const m = await page('manager'); await para(p, 0).click(); await p.keyboard.press('End'); await para(m, 1).click(); await m.keyboard.press('End')
  await Promise.all([p.keyboard.type(' Bring the signed plan and the figures of November.', { delay: 45 }), m.keyboard.type(' Anna asks the client before Friday, then we decide.', { delay: 45 })]); await m.locator('.other-caret').waitFor(); await shot(m, 'typing')
  const x = await agree(p, m, ['Bring the signed plan and the figures of November.', 'Anna asks the client before Friday, then we decide.']); is(x[0].startsWith('We meet on Monday. Bring') && x[1].startsWith('The budget is open. Anna'), 'words ended up in the wrong line')
  await para(p, 2).click(); await p.keyboard.press('Home'); await para(m, 2).click(); await m.keyboard.press('End'); await Promise.all([p.keyboard.type('Our agreed ', { delay: 70 }), m.keyboard.type(' for this week', { delay: 70 })]); const y = await agree(p, m, ['Our agreed Next steps for this week']); is(y.length === 3, 'lines appeared')
})
step('undo takes back only one’s own words', 'owner', async (p, page) => {
  const m = await page('manager'); await para(p, 0).click(); await p.keyboard.press('End'); await p.waitForTimeout(700); await p.keyboard.type(' Mistake'); await agree(p, m, ['Mistake']); await para(m, 1).click(); await m.keyboard.press('End'); await m.keyboard.type(' Kept'); await agree(p, m, ['Mistake', 'Kept'])
  await p.keyboard.press('Control+z'); for (let i = 0; i < 40 && (await text(p)).join().includes('Mistake'); i++) await p.waitForTimeout(100); await agree(p, m, [' Kept']); is(!(await text(m)).join().includes('Mistake'), 'undo did not reach the other')
})
step('writing on without a network is joined later', 'owner', async (p, page) => {
  const m = await page('manager'); await m.context().setOffline(true); await para(m, 2).click(); await m.keyboard.press('End'); await m.keyboard.press('Enter'); await m.keyboard.type('Written on the train'); await para(p, 2).click(); await p.keyboard.press('End'); await p.keyboard.type(', all of us'); await p.getByRole('status').filter({ hasText: /^Saved$/ }).waitFor(); await m.context().setOffline(false)
  await agree(p, m, ['Written on the train', ', all of us'])
})
step('what an agent or another program saves arrives while somebody types', 'owner', async (p, page) => {
  const m = await page('manager'); const doc = await api(p, 'GET', `/r/docs/${made.id}`); await para(p, 0).click(); await p.keyboard.press('Home'); const typing = p.keyboard.type('Dear all. ', { delay: 120 }); await api(m, 'PATCH', `/r/docs/${made.id}`, { content: { ...doc.content, content: [...doc.content.content, p_('Added by a program')] } }); await typing
  const x = await agree(p, m, ['Dear all. We meet', 'Added by a program']); is(x[0].startsWith('Dear all. We meet'), 'the cursor jumped while typing')
})
step('the title too, and somebody who leaves is gone', 'owner', async (p, page) => {
  const m = await page('manager'); await m.getByLabel('Title').fill('Kick-off, agreed'); await para(p, 0).click(); await p.keyboard.press('End'); await p.keyboard.type(' Done.'); await agree(p, m, ['Done.']); is((await p.getByLabel('Title').inputValue()) === 'Kick-off, agreed', 'the title did not arrive')
  await shot(p, 'end'); await m.goto(`${d.url}/home`); await p.getByRole('group', { name: /^Also here: / }).waitFor({ state: 'detached' }); is(!(await p.locator('.other-caret').count()), 'a cursor stayed behind')
})
const drawn = async (p) => (await api(p, 'GET', `/r/docs/${made.canvas}`)).content.elements?.filter((e) => !e.isDeleted) ?? []
const draw = async (p, what, x, y) => { await p.getByTestId(`toolbar-${what}`).click({ force: true }); await p.mouse.move(x, y); await p.mouse.down(); await p.mouse.move(x + 60, y + 40, { steps: 6 }); await p.mouse.move(x + 120, y + 80, { steps: 6 }); await p.mouse.up() }
const until = async (p, ok, why) => { let v; for (let i = 0; i < 60; i++) { v = await drawn(p); if (ok(v)) return v; await p.waitForTimeout(250) } throw new Error(`${why}: ${JSON.stringify(v.map((e) => [e.type, e.version]))}`) }
step('two people draw on one canvas at once', 'owner', async (p, page) => {
  const m = await page('manager'); made.canvas = (await api(p, 'POST', '/r/docs', { title: 'Workshop wall', kind: 'canvas' })).id
  for (const x of [p, m]) { await x.goto(`${d.url}/canvas/${made.canvas}`); await x.locator('canvas.interactive').waitFor() } for (const x of [p, m]) await x.getByRole('group', { name: /^Also here: / }).waitFor()
  await Promise.all([(async () => { await draw(p, 'rectangle', 540, 300); await draw(p, 'rectangle', 540, 450) })(), (async () => { await draw(m, 'ellipse', 780, 300); await draw(m, 'ellipse', 780, 450) })()])
  await until(p, (v) => v.length === 4 && v.filter((e) => e.type === 'ellipse').length === 2, 'a shape is missing'); await calm(p); await calm(m); await m.mouse.move(700, 620); await p.waitForTimeout(1200); await shot(p, 'canvas')
})
step('undo on a canvas leaves the other’s shapes', 'owner', async (p, page) => {
  const m = await page('manager'); await p.keyboard.press('Control+z'); const v = await until(p, (v) => v.length === 3, 'undo was not saved'); is(v.filter((e) => e.type === 'ellipse').length === 2, 'took away the other’s shape'); await draw(m, 'diamond', 660, 600); await until(p, (v) => v.length === 4 && v.filter((e) => e.type === 'rectangle').length === 1, 'the undone shape came back')
})
step('two people write one description', 'owner', async (p, page) => {
  const m = await page('manager'), w = (await api(p, 'GET', '/r/workspaces?limit=1')).data[0].id, b = await api(p, 'POST', '/boards', { name: 'Together', workspace_id: w }), i = await api(p, 'POST', `/boards/${b.id}/items`, { name: 'Write it up' }); await api(p, 'PUT', `/items/${i.id}/description`, { content: { type: 'doc', content: ['First line', 'Second line'].map(p_) } })
  const line = (x, n) => x.getByRole('textbox', { name: 'Description' }).locator(':scope > p').nth(n); for (const x of [p, m]) { await x.goto(`${d.url}/items/${i.id}`); await line(x, 1).waitFor() }
  await line(p, 0).click(); await p.keyboard.press('End'); await line(m, 1).click(); await m.keyboard.press('End'); await Promise.all([p.keyboard.type(' with the plan of the owner.', { delay: 60 }), m.keyboard.type(' with the figures of the manager.', { delay: 60 })])
  const want = JSON.stringify(['First line with the plan of the owner.', 'Second line with the figures of the manager.']); let got; for (let n = 0; n < 60; n++) { await p.waitForTimeout(250); const saved = (await api(p, 'GET', `/items/${i.id}`)).description.content.map((x) => x.content?.[0].text ?? ''), seen = await Promise.all([p, m].map((x) => x.getByRole('textbox', { name: 'Description' }).locator(':scope > p').allTextContents())); got = [saved, ...seen].map((x) => JSON.stringify(x)); if (got.every((x) => x === want)) return } throw new Error(got.join(' | '))
})
main()
