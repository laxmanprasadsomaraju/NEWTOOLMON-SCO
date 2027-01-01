import { withPayload } from '@payloadcms/next/withPayload'
import type { NextConfig } from 'next'
import { csp } from './src/lib/csp'
import { cpSync, existsSync } from 'node:fs'

const api = process.env.API_URL ?? 'http://127.0.0.1:8080'

// The canvas loads its fonts at run time; serve them ourselves so nothing is fetched from a third party.
const fonts = 'node_modules/@excalidraw/excalidraw/dist/prod/fonts'
if (existsSync(fonts) && !existsSync('public/excalidraw/fonts')) cpSync(fonts, 'public/excalidraw/fonts', { recursive: true })

// Same for the PDF renderer: worker, character maps, fonts and image decoders.
for (const [from, to] of [['legacy/build/pdf.worker.min.mjs', 'pdf.worker.min.mjs'], ['cmaps', 'cmaps'], ['standard_fonts', 'standard_fonts'], ['wasm', 'wasm'], ['LICENSE', 'LICENSE']] as const) if (existsSync(`node_modules/pdfjs-dist/${from}`)) cpSync(`node_modules/pdfjs-dist/${from}`, `public/pdfjs/${to}`, { recursive: true })

const config: NextConfig = {
  output: 'standalone',
  poweredByHeader: false,
  // The engine is reached same-origin, so session cookies stay first-party and no CORS is needed.
  rewrites: async () => [{ source: '/api/v1/:path*', destination: `${api}/api/v1/:path*` }],
  headers: async () => [
    // The rules of pages are in src/proxy.ts; these are for everything else. /e/ and /f/ may be shown inside other sites.
    { source: '/(api|cms-api|_next)/:path*', headers: [{ key: 'Content-Security-Policy', value: csp("'self'") }] },
    { source: '/(.*\\.[a-z0-9]+)', headers: [{ key: 'Content-Security-Policy', value: csp("'self'") }] },
    { source: '/((?!f/|e/).*)', headers: [{ key: 'X-Frame-Options', value: 'SAMEORIGIN' }] },
    { source: '/:path*', headers: [{ key: 'Referrer-Policy', value: 'strict-origin-when-cross-origin' }, { key: 'X-Content-Type-Options', value: 'nosniff' }, { key: 'Permissions-Policy', value: 'camera=(), microphone=(self), display-capture=(self), geolocation=()' }] },
    // Behind a proxy that handles TLS: browsers don't try the open connection again for half a year.
    { source: '/:path*', has: [{ type: 'header', key: 'x-forwarded-proto', value: 'https' }], headers: [{ key: 'Strict-Transport-Security', value: 'max-age=31536000' }] },
  ],
}
export default withPayload(config)
