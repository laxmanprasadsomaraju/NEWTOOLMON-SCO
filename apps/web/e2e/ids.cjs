// Every control on every page has a permanent id, and no two on a page have the same address. Run it like core.cjs:
//   node apps/web/e2e/ids.cjs demo.json
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), { ids } = d
const TEAM = ['home', 'my-work', 'my-week', 'ready-to-invoice', 'to-chase', 'invoices?tab=chase', 'time-off?tab=leave', 'inbox', 'boards', `boards/${ids.board}`, 'docs', 'dashboards', 'dashboards/gallery', 'dashboards/gallery/money', 'calendar', 'invoices?tab=designs', 'invoices?tab=unbilled', 'setup', 'goals', 'canvas', 'automations', 'duplicates', 'duplicates?tab=rules', 'duplicates?tab=merges', 'automations?tab=alerts', 'automations?tab=runs', 'automations?tab=webhooks', 'automations?tab=templates', 'companies', `companies/${ids.company}`, 'contacts', 'deals', 'quotes', 'invoices', `documents/${ids.quote}`, `documents/${ids.invoice}`, 'agreements', 'agreements/templates', 'agreements/clauses', 'agreements/calendar', 'rooms', 'purchasing', 'products', 'retainers', 'expenses', 'projects', `projects/${ids.project}`, `projects/${ids.project}?tab=client`, 'planner', 'time', 'time-off', 'reports', 'reports/new', 'reports/profitability', 'ontology', 'graph', `graph?at=company:${ids.company}`, 'context', 'context?ref=deals', 'context?tab=metrics', 'context?tab=words', 'context?tab=gaps', 'context?tab=history', 'import', 'settings/profile', 'settings/security', 'settings/organisation', 'settings/members', 'settings/bundles', 'settings/teams', 'settings/people', 'settings/fields', 'settings/signing', 'settings/privacy', 'settings/email', 'settings/audit', 'settings/api', 'settings/try-api', 'trash', 'help', 'r', 'r/deals', `r/deals/${ids.deal}`]
const PORTAL = ['portal', `portal/projects/${ids.project}`, `portal/documents/${ids.invoice}`]
/** Runs in the page. Two links to the same place are one choice, so they may share an address. An address is the control, its value or link, and every item and region around it. */
const audit = () => {
  const seen = new Map(), none = [], text = (e) => (e.getAttribute('aria-label') || e.innerText || e.placeholder || e.title || '').trim().replace(/\s+/g, ' ').slice(0, 40)
  for (const e of document.querySelectorAll('button,a[href],input:not([type=hidden]),select,textarea,[role=button],[role=tab],[role=menuitem],[role=option],[role=switch],[role=checkbox],[role=radio],[role=combobox],[contenteditable=true]')) {
    if (!e.checkVisibility({ visibilityProperty: true }) || e.closest('[aria-hidden=true]:not([data-action])') || e.closest('nextjs-portal,.excalidraw,[data-sonner-toaster]')) continue
    const own = e.closest('[data-action]'); if (!e.dataset.action && !(own && own.contains(e) && e.matches('[contenteditable=true]'))) { none.push(`${e.tagName.toLowerCase()} “${text(e)}” in ${e.parentElement?.closest('[data-action],[data-item],[data-region]')?.dataset.action ?? e.parentElement?.className.toString().slice(0, 50)}`); continue }
    let at = `${e.dataset.action}=${e.dataset.value ?? e.getAttribute('href') ?? ''}`; for (let p = e; p; p = p.parentElement) for (const k of ['item', 'region', 'field']) if (p.dataset?.[k]) at += `<${p.dataset[k]}`
    seen.set(at, [...(seen.get(at) ?? []), text(e)])
  }
  return { n: seen.size, none, twice: [...seen].filter(([a, t]) => t.length > 1 && !a.includes('=/')).map(([a, t]) => `${a.slice(0, 90)} ×${t.length}: ${t.slice(0, 3).join(' / ')}`) }
}
;(async () => {
  const b = await chromium.launch(); let bad = 0, total = 0, seen = 0
  for (const [who, pages] of [['owner', TEAM], ['client', PORTAL]]) {
    const c = await b.newContext({ viewport: { width: 1360, height: 900 } }); const p0 = await c.newPage(); await p0.goto(`${d.url}/login`); await p0.locator('[data-action="auth.parts.submit"]:enabled').waitFor(); await p0.locator('[data-action="auth.login.email"]').fill(d[who]); await p0.locator('[data-action="auth.login.password"]').fill(d.password); await p0.keyboard.press('Enter'); await p0.waitForURL(/home|portal/)
    // Two of a thing show an ambiguity that one hides.
    if (who === 'owner') for (const [r, row] of [['docs', { title: 'Second page' }], ['docs', { title: 'Third page' }], ['goals', { name: 'One' }], ['goals', { name: 'Two' }], ['dashboards', { name: 'One' }], ['dashboards', { name: 'Two' }], ['products', { name: 'One' }], ['products', { name: 'Two' }], ['expenses', { name: 'One', amount: 1 }], ['expenses', { name: 'Two', amount: 2 }]]) { const st = await p0.evaluate(([r, row]) => fetch(`/api/v1/r/${r}`, { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify(row) }).then((x) => x.status), [r, row]); if (st > 299) throw new Error(`could not add to ${r}: ${st}`) }
    // A workflow with every way out of a step, open in the builder.
    if (who === 'owner') pages.push(`automations/${await p0.evaluate(() => fetch('/api/v1/automations', { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify({ name: 'Expenses', kind: 'workflow', template: 'expense_approval' }) }).then((r) => r.json()).then((a) => a.id))}`)
    const look = async (p, at) => { await p.waitForLoadState('networkidle').catch(() => {}); const r = await p.evaluate(audit); total += r.n; seen++; const lines = [...new Set(r.none)].map((x) => `no id: ${x}`).concat(r.twice.map((x) => `twice: ${x}`)); if (lines.length) { bad++; console.log(`${at}\n  ${lines.slice(0, 14).join('\n  ')}`) } }
    const q = [...pages]; await Promise.all([1, 2, 3].map(async () => { const p = await c.newPage(); while (q.length) {
      const u = q.shift(); await p.goto(`${d.url}/${u}`); await look(p, `/${u}`); if (who === 'client') continue
      // What opens on top: each view of the board, an item, the palette, and the page's own “new” dialog.
      if (u === `boards/${ids.board}`) { for (const t of await p.locator('[data-action="boards.view-tabs.open-name"]').all()) { await t.click(); await p.waitForTimeout(400); await look(p, `/${u} view ${await t.innerText()}`) } await p.goto(`${d.url}/${u}?item=${(await p.evaluate((b) => fetch(`/api/v1/boards/${b}/items/query`, { method: 'POST', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: '{"limit":1}' }).then((r) => r.json()), ids.board)).data[0].id}`); await look(p, 'an open item') }
      if (u === 'home') { await p.keyboard.press('Control+k'); await look(p, 'the palette') }
      const make = p.locator('#main button[data-action*=".new-"], #main button[data-action*=".invite"], #main button[data-action*=".add-"]').first(); if (/^(companies|contacts|deals|projects|products|retainers|expenses|goals|canvas|automations|quotes|agreements\/clauses|settings\/(members|bundles|teams))$/.test(u) && (await make.isVisible())) { await make.click(); await p.waitForTimeout(300); if (new URL(p.url()).pathname === `/${u}`) await look(p, `/${u} › ${await make.getAttribute('data-action').catch(() => 'new')}`) }
    } }))
  }
  await b.close(); console.log(bad ? `${bad} screens to fix` : `ok   ${seen} screens, ${total} controls, each with one address`); process.exit(bad ? 1 : 0)
})()
