// A tiny OpenID Connect provider for trying single sign-on by hand and in security.cjs. Never for real use: it believes whatever it is told.
//   node apps/web/e2e/idp.cjs [port]    then sign in as anyone; the engine needs SSO_PRIVATE_HOSTS=127.0.0.1:<port>
const http = require('node:http'), { generateKeyPairSync, createHash, randomUUID, sign } = require('node:crypto')
const b64 = (x) => Buffer.from(typeof x === 'string' ? x : JSON.stringify(x)).toString('base64url')
/** `person()` says who signs in: {sub,email,name,groups}. Without it the page asks. */
exports.start = (port, person) => new Promise((done, fail) => {
  const issuer = `http://127.0.0.1:${port}`, { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 }), kid = randomUUID(), codes = new Map(), client = { id: 'keystead', secret: 'e2e-secret' }
  const back = (res, q, who) => { const code = randomUUID(); codes.set(code, { q, who }); res.writeHead(302, { location: `${q.redirect_uri}?${new URLSearchParams({ code, state: q.state, iss: issuer })}` }).end() }
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, issuer), json = (v, status = 200) => res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(v)); let body = ''; for await (const c of req) body += c
    if (url.pathname === '/.well-known/openid-configuration') return json({ issuer, authorization_endpoint: `${issuer}/authorize`, token_endpoint: `${issuer}/token`, jwks_uri: `${issuer}/keys`, response_types_supported: ['code'], subject_types_supported: ['public'], id_token_signing_alg_values_supported: ['RS256'], code_challenge_methods_supported: ['S256'], authorization_response_iss_parameter_supported: true })
    if (url.pathname === '/keys') return json({ keys: [{ ...publicKey.export({ format: 'jwk' }), kid, alg: 'RS256', use: 'sig' }] })
    if (url.pathname === '/authorize') {
      const q = Object.fromEntries(url.searchParams); if (q.client_id !== client.id || q.code_challenge_method !== 'S256' || !q.nonce || !q.state) return json({ error: 'invalid_request' }, 400)
      if (person) return back(res, q, person())
      if (q.as) return back(res, q, { sub: q.as, email: q.as, name: q.as.split('@')[0], groups: (q.groups ?? '').split(',').filter(Boolean) })
      return res.writeHead(200, { 'content-type': 'text/html' }).end(`<form>${Object.entries(q).map(([k, v]) => `<input type=hidden name="${k}" value="${v.replace(/[&"<]/g, '')}">`).join('')}<label>Email <input name=as></label> <label>Groups <input name=groups></label> <button>Sign in</button></form>`)
    }
    if (url.pathname === '/token') {
      const p = Object.fromEntries(new URLSearchParams(body)), c = codes.get(p.code); codes.delete(p.code); const basic = Buffer.from((req.headers.authorization ?? '').replace('Basic ', ''), 'base64').toString()
      if (!c || (basic !== `${client.id}:${client.secret}` && p.client_secret !== client.secret) || createHash('sha256').update(p.code_verifier ?? '').digest('base64url') !== c.q.code_challenge || p.redirect_uri !== c.q.redirect_uri) return json({ error: 'invalid_grant' }, 400)
      const now = Math.floor(Date.now() / 1000), head = `${b64({ alg: 'RS256', kid, typ: 'JWT' })}.${b64({ iss: issuer, aud: client.id, iat: now, exp: now + 300, nonce: c.q.nonce, email_verified: true, ...c.who })}`
      return json({ access_token: randomUUID(), token_type: 'Bearer', expires_in: 300, id_token: `${head}.${sign('RSA-SHA256', Buffer.from(head), privateKey).toString('base64url')}` })
    }
    json({ error: 'not_found' }, 404)
  })
  server.on('error', fail); server.listen(port, '127.0.0.1', () => done({ issuer, ...client, stop: () => server.close() }))
})
if (require.main === module) exports.start(Number(process.argv[2]) || 8094).then((p) => console.log(p.issuer, p.id, p.secret))
