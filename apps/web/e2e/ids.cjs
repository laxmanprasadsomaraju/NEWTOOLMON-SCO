// Every control on every page has a permanent id, and no two on a page have the same address. Run it like core.cjs:
//   node apps/web/e2e/ids.cjs demo.json
const { chromium } = require('playwright')
const d = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8')), { ids } = d
const TEAM = ['home', 'my-work', 'inbox', 'boards', `boards/${ids.board}`, 'docs', 'dashboards', 'goals', 'canvas', 'automations', 'companies', `companies/${ids.company}`, 'contacts', 'deals', 'quotes', 'invoices', `documents/${ids.quote}`, `documents/${ids.invoice}`, 'agreements', 'agreements/templates', 'agreements/clauses', 'agreements/calendar', 'rooms', 'purchasing', 'products', 'retainers', 'expenses', 'projects', `projects/${ids.project}`, `projects/${ids.project}?tab=client`, 'planner', 'time', 'time-off', 'reports', 'reports/new', 'reports/profitability', 'ontology', 'import', 'settings/profile', 'settings/security', 'settings/organisation', 'settings/members', 'settings/bundles', 'settings/teams', 'settings/people', 'settings/fields', 'settings/signing', 'settings/privacy', 'settings/email', 'settings/audit', 'settings/api', 'trash', 'help', 'r', 'r/deals', `r/deals/${ids.deal}`]
const PORTAL = ['portal', `portal/projects/${ids.project}`, `portal/documents/${ids.invoice}`]
/** Runs in the page. An address is the control, its value, and every item and region around it. */
const audit = () => {
  const seen = new Map(), none = [], text = (e) => (e.getAttribute('aria-label') || e.innerText || e.placeholder || e.title || '').trim().slice(0, 40)
  for (const e of document.querySelectorAll('button,a[href],input:not([type=hidden]),select,textarea,[role=button],[role=tab],[role=menuitem],[role=option],[role=switch],[role=checkbox],[role=radio],[role=combobox],[contenteditable=true]')) {
    if (!e.checkVisibility({ visibilityProperty: true }) || e.closest('[aria-hidden=true]:not([data-action])') || e.closest('nextjs-portal,[data-sonner-toaster]')) continue
    const own = e.closest('[data-action]'); if (!e.dataset.action && !(own && own.contains(e) && e.matches('[contenteditable=true]'))) { none.push(`${e.tagName.toLowerCase()} “${text(e)}” in ${e.parentElement?.closest('[data-action],[data-item],[data-region]')?.dataset.action ?? e.parentElement?.className.toString().slice(0, 50)}`); continue }
    let at = `${e.dataset.action}=${e.dataset.value ?? ''}`; for (let p = e; p; p = p.parentElement) for (const k of ['item', 'region', 'field']) if (p.dataset?.[k]) at += `<${p.dataset[k]}`
    seen.set(at, [...(seen.get(at) ?? []), text(e)])
  }
  return { n: seen.size, none, twice: [...seen].filter(([, t]) => t.length > 1).map(([a, t]) => `${a.slice(0, 90)} ×${t.length}: ${t.slice(0, 3).join(' / ')}`) }
}
;(async () => {
  const b = await chromium.launch(); let bad = 0, total = 0
  for (const [who, pages] of [['owner', TEAM], ['client', PORTAL]]) {
    const c = await b.newContext({ viewport: { width: 1360, height: 900 } }); const p0 = await c.newPage(); await p0.goto(`${d.url}/login`); await p0.locator('[data-action="auth.login.email"]').fill(d[who]); await p0.locator('[data-action="auth.login.password"]').fill(d.password); await p0.keyboard.press('Enter'); await p0.waitForURL(/home|portal/)
    const q = [...pages]; await Promise.all([1, 2, 3].map(async () => { const p = await c.newPage(); while (q.length) { const u = q.shift(); await p.goto(`${d.url}/${u}`); await p.waitForLoadState('networkidle').catch(() => {}); const r = await p.evaluate(audit); total += r.n; const lines = [...new Set(r.none)].map((x) => `no id: ${x}`).concat(r.twice.map((x) => `twice: ${x}`)); if (lines.length) { bad++; console.log(`/${u}\n  ${lines.slice(0, 12).join('\n  ')}`) } } }))
  }
  await b.close(); console.log(bad ? `${bad} pages to fix` : `ok   ${TEAM.length + PORTAL.length} pages, ${total} controls, each with one address`); process.exit(bad ? 1 : 0)
})()
