/** What a page may load, and whose pages may show it inside theirs. Scripts written into the page only run with the code made up for this one view of it. */
export const csp = (frame: string, nonce?: string) => [
  "default-src 'self'", "img-src 'self' data: blob: https:", "font-src 'self' data:", "style-src 'self' 'unsafe-inline'",
  `script-src 'self'${nonce ? ` 'nonce-${nonce}'` : ''}${process.env.NODE_ENV === 'development' ? " 'unsafe-eval'" : ''}`,
  "connect-src 'self'", "worker-src 'self' blob:", 'frame-src https: blob:', "media-src 'self' blob: https:", "object-src 'none'", "base-uri 'self'", "form-action 'self'", `frame-ancestors ${frame}`,
].join('; ')
/** One website as the header takes it. Whatever else arrives is dropped, so nothing can add a rule of its own. */
export const sites = (l: unknown) => { const ok = (Array.isArray(l) ? l : []).filter((s): s is string => typeof s === 'string' && /^https:\/\/[a-z0-9-]+(\.[a-z0-9-]+)+(:\d{1,5})?$/.test(s)); return ok.length ? ok.join(' ') : "'none'" }
