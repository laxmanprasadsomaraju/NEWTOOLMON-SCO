import { NextResponse, type NextRequest } from 'next/server'
import { csp, sites } from '@/lib/csp'
/** Every page gets a code of its own, which Next puts on its scripts: one that somebody managed to write into a page has none and doesn't run.
    Pages for embedding: only the websites named on that one link may show them. Without an answer from the engine nobody may. Forms go anywhere. */
export async function proxy(r: NextRequest) {
  const [, first, token = ''] = r.nextUrl.pathname.split('/'), nonce = btoa(crypto.randomUUID()); let frame = first === 'f' ? '*' : "'self'"
  if (first === 'e') { let l: unknown
    if (/^[a-z0-9-]{32,160}$/.test(token)) try { const a = await fetch(`${process.env.API_URL ?? 'http://127.0.0.1:8080'}/api/v1/public/share/${token}/frame`, { cache: 'no-store', signal: AbortSignal.timeout(5000) }); if (a.ok) l = ((await a.json()) as { sites?: unknown }).sites } catch { /* stays closed */ }
    frame = sites(l) }
  const rules = csp(frame, nonce), headers = new Headers(r.headers); headers.set('x-nonce', nonce); headers.set('Content-Security-Policy', rules)
  const res = NextResponse.next({ request: { headers } }); res.headers.set('Content-Security-Policy', rules); if (first === 'e') res.headers.set('Cache-Control', 'no-store'); return res
}
// Pages only: what the engine and the build serve is not a page, and has rules of its own.
export const config = { matcher: '/((?!api/|cms-api/|_next/|.*\\.[a-z0-9]+$).*)' }
