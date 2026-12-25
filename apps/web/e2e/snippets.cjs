// The code "Try the API" shows is run as it stands, in every language this machine has. Run it like core.cjs:
//   node apps/web/e2e/snippets.cjs demo.json
const { execFileSync } = require('node:child_process'), { mkdtempSync, readFileSync, rmSync, writeFileSync } = require('node:fs'), { join } = require('node:path')
const d = JSON.parse(readFileSync(process.argv[2], 'utf8')), base = `${d.url}/api/v1`
const RUN = { curl: ['bash', 'call.sh'], JavaScript: ['node', 'call.mjs'], Python: ['python3', 'call.py'], Go: ['go', 'call.go', 'run'], Java: ['java', 'Call.java'], PHP: ['php', 'call.php'], Ruby: ['ruby', 'call.rb'], 'C#': ['dotnet', 'Call.cs', 'run'] }
const has = (c) => { try { execFileSync('which', [c], { stdio: 'ignore' }); return true } catch { return false } }
;(async () => {
  const { snippet, LANGUAGES } = await import('../src/lib/snippets.ts')
  const inn = await fetch(`${base}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-keystead': '1' }, body: JSON.stringify({ email: d.owner, password: d.password }) }), cookie = inn.headers.getSetCookie().map((c) => c.split(';')[0]).join('; ')
  const as = (method, path, body) => fetch(base + path, { method, headers: { 'content-type': 'application/json', 'x-keystead': '1', connection: 'close', cookie }, body: body && JSON.stringify(body) }).then(async (r) => { const t = await r.text(); if (!r.ok) throw new Error(`${method} ${path} → ${r.status} ${t}`); return t ? JSON.parse(t) : null })
  const made = await as('POST', '/auth/tokens', { name: 'Code examples', scope: 'write' }), token = made.token, dir = mkdtempSync(join(require('node:os').tmpdir(), 'ks-snippets-')); let bad = 0
  // Quotes, backslashes, accents, a line break and the marks each language reads as code.
  const now = Date.now(), odd = (l) => `O'Brien "&" Söhne \\ $HOME #{x} \`y\` ${l} ${now}\nsecond line`
  try {
    for (const l of LANGUAGES) {
      const [bin, file, ...before] = RUN[l]; if (!has(bin)) { console.log(`skip ${l}: no ${bin} here`); continue }
      if (l === 'Python') try { execFileSync(bin, ['-c', 'import requests'], { stdio: 'ignore' }) } catch { console.log('skip Python: no requests library here'); continue }
      const run = (c) => { writeFileSync(join(dir, file), snippet(l, { ...c, url: base + c.path }).replaceAll('ks_pat_YOUR_TOKEN', token)); return execFileSync(bin, [...before, file], { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }) }
      try {
        run({ method: 'POST', path: '/r/companies', body: JSON.stringify({ name: odd(l), notes: 'x' }, null, 2) })
        const q = new URLSearchParams({ filter: JSON.stringify([{ field: 'name', op: 'eq', value: odd(l) }]) }), found = (await as('GET', `/r/companies?${q}`)).data
        if (found.length !== 1) throw new Error(`the company was not saved as written: ${JSON.stringify(found)}`)
        if (!run({ method: 'GET', path: `/r/companies/${found[0].id}` }).includes(found[0].id)) throw new Error('GET did not print the record')
        run({ method: 'DELETE', path: `/r/companies/${found[0].id}` }); if ((await as('GET', `/r/companies?${q}`)).data.length) throw new Error('DELETE left it in place')
        console.log(`ok   ${l}`)
      } catch (e) { bad++; console.log(`FAIL ${l}: ${e.message} ${e.stderr ?? ''}`) }
    }
  } finally { rmSync(dir, { recursive: true, force: true }); await as('DELETE', `/auth/tokens/${made.id}`) }
  process.exit(bad ? 1 : 0)
})()
