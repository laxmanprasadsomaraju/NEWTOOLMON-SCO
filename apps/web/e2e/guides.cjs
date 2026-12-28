// The help of every page, in a real browser: each "Show me" finds its control, the tour runs, and tips can be put away.
//   node apps/web/e2e/guides.cjs demo.json
const { chromium } = require('playwright'), { readFileSync } = require('node:fs'), { join } = require('node:path')
const d = JSON.parse(readFileSync(process.argv[2], 'utf8')), guides = JSON.parse(readFileSync(join(__dirname, '../src/content/guides.json'), 'utf8')), bad = []
;(async () => {
  const b = await chromium.launch(), sign = async (who) => { const c = await b.newContext({ timezoneId: 'Europe/Berlin', viewport: { width: 1360, height: 860 }, reducedMotion: 'reduce' }), p = await c.newPage(); c.setDefaultTimeout(8000); await p.goto(`${d.url}/login`); await p.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p.getByLabel(/email/i).fill(d[who]); await p.getByLabel(/password/i).first().fill(d.password); await p.keyboard.press('Enter'); await p.waitForURL(/home|portal/); return c }
  const own = await sign('owner'), first = async (c, path) => c.pages()[0].evaluate(async (u) => (await (await fetch(`/api/v1${u}`)).json()).data?.[0]?.id, path)
  const id = { '/boards/[id]': d.ids.board, '/projects/[id]': d.ids.project, '/companies/[id]': d.ids.company, '/documents/[id]': d.ids.invoice, '/docs/[id]': await first(own, '/r/docs?limit=1'), '/dashboards/[id]': await first(own, '/r/dashboards?limit=1'), '/reports/[name]': 'profitability', '/settings/[section]': 'profile', '/reports/ready/[id]': 'pipeline-by-stage', '/onboarding/journeys/[id]': await first(own, '/onboarding/journeys'),
    '/onboarding/plans/[id]': await own.pages()[0].evaluate(async () => (await (await fetch('/api/v1/onboarding/plans', { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify({ ready: 'sales' }) })).json()).id) }
  // A page that only means something with a figure to open.
  const at = { '/reports/drill': `/reports/drill?d=${encodeURIComponent(JSON.stringify({ ask: { report: 'time', group_by: 'project' }, title: 'Hours', path: [] }))}` }
  // A list that is always open has only its search and options on the page. Some controls only come with what is chosen before them: after the hint on the left, do as it says.
  const then = { 'reports.question.table': (p) => p.locator('[data-action="reports.question.table.option"][data-value=deals]').first().click(), 'reports.fields.add': (p) => p.locator('[data-action="reports.fields.add"]:visible').first().click() }
  // The portal is for clients, the first weeks for whoever is new; the rest is checked as the owner.
  const client = await sign('client'), fresh = await sign('member'), todo = Object.entries(guides).filter(([p]) => !p.includes('[') || id[p] || p.startsWith('/portal')); let n = 0
  const visit = async ([page, g]) => {
    const c = page.startsWith('/portal') ? client : page.startsWith('/onboarding/journeys') ? fresh : own, p = await c.newPage()
    try {
      await p.goto(d.url + (page.startsWith('/portal/projects') ? `/portal/projects/${d.ids.project}` : (at[page] ?? page.replace(/\[\w+\]/, id[page] ?? '')))); await p.locator('[data-action="shell.page-help"]').waitFor()
      for (const s of g.steps) if (s.at) { n++; await p.locator(`[data-action="${s.at}"]:visible, [data-action="${s.at}.search"]:visible`).first().waitFor({ timeout: 7000 }).catch(() => bad.push(`${page}: “${s.text}” points at ${s.at}, which is not on the page`)); await then[s.at]?.(p) }
      await p.locator('[data-action="shell.page-help"]').click(); const panel = p.getByRole('dialog'); await panel.getByText(g.what).waitFor()
      const tour = panel.locator('[data-action="shell.page-help.tour"]'); if (await tour.count()) { await tour.click(); const card = p.getByRole('dialog', { name: 'Guide' }); for (let i = 0; i < 9 && await card.count(); i++) await card.locator('[data-action="shell.tour.next"]').click(); if (await card.count()) bad.push(`${page}: the tour does not end`) }
    } catch (e) { bad.push(`${page}: ${e.message.split('\n')[0]}`) }
    await p.close()
  }
  await Promise.all([0, 1, 2, 3].map(async () => { for (let t; (t = todo.shift());) await visit(t) }))
  // A tip shows once, and "No more tips" is remembered with the account.
  const p = own.pages()[0]; await p.goto(`${d.url}/planner`); const tip = p.getByRole('note').filter({ hasText: guides['/planner'].what }); await tip.waitFor(); await p.locator('[data-action="shell.tip.no-more-tips"]').click(); await tip.waitFor({ state: 'hidden' }); await p.waitForTimeout(400); await p.goto(`${d.url}/time`); await p.locator('[data-action="shell.page-help"]').waitFor(); await p.waitForTimeout(500); if (await p.getByRole('note').filter({ hasText: guides['/time'].what }).count()) bad.push('tips come back after “No more tips”')
  await b.close(); console.log(bad.length ? `FAIL\n${bad.join('\n')}` : `ok   ${Object.keys(guides).length} page guides, ${n} controls found, tours and tips work`); process.exit(bad.length ? 1 : 0)
})()
