import type { IncomingHttpHeaders } from 'node:http'

/** The address a request came from. Only the last `hops` entries were written by proxies we run; anything before them is what the client claims. */
export function visitorOf(forwarded: string | undefined, socket: string | undefined, hops: number): string {
  const chain = [...(forwarded ?? '').split(',').map((s) => s.trim()).filter(Boolean), socket ?? '']
  return chain[Math.max(0, chain.length - 1 - hops)]!
}
/** Tells the engine who is calling, in a way a client can't forge. */
export function stamp(h: IncomingHttpHeaders, socket: string | undefined, secret: string | undefined, hops: number) {
  delete h['x-proxy-secret']
  h['x-forwarded-for'] = visitorOf(h['x-forwarded-for'] as string | undefined, socket, hops)
  if (secret) h['x-proxy-secret'] = secret
}
