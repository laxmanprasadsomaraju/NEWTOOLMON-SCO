/**
 * Our session cookie signs people into the content API, and Payload's CSRF list only covers its own cookie.
 * So writes must prove they come from a page on this origin. Browsers always send one of these headers on writes.
 */
export function sameOrigin(h: Headers): boolean {
  const site = h.get('sec-fetch-site')
  if (site) return site === 'same-origin'
  const origin = h.get('origin'), host = h.get('x-forwarded-host') ?? h.get('host')
  if (!origin || !host) return false
  try { return new URL(origin).host === host.split(',')[0]!.trim() } catch { return false }
}
