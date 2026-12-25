import { NextResponse, type NextRequest } from 'next/server'
import { csp, sites } from '@/lib/csp'
/** Pages for embedding: only the websites named on that one link may show them. Without an answer from the engine nobody may. */
export async function proxy(r: NextRequest) {
  const token = r.nextUrl.pathname.split('/')[2] ?? '', res = NextResponse.next(); let l: unknown
  if (/^[a-z0-9-]{32,160}$/.test(token)) try { const a = await fetch(`${process.env.API_URL ?? 'http://127.0.0.1:8080'}/api/v1/public/share/${token}/frame`, { cache: 'no-store', signal: AbortSignal.timeout(5000) }); if (a.ok) l = ((await a.json()) as { sites?: unknown }).sites } catch { /* stays closed */ }
  res.headers.set('Content-Security-Policy', csp(sites(l))); res.headers.set('Cache-Control', 'no-store'); return res
}
export const config = { matcher: '/e/:token' }
