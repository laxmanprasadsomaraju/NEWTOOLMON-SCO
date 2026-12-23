import { withPayload } from '@payloadcms/next/withPayload'
import type { NextConfig } from 'next'
import { cpSync, existsSync } from 'node:fs'

const api = process.env.API_URL ?? 'http://127.0.0.1:8080'
const csp = (frame: string) => [
  "default-src 'self'", "img-src 'self' data: blob: https:", "font-src 'self' data:", "style-src 'self' 'unsafe-inline'",
  `script-src 'self' 'unsafe-inline'${process.env.NODE_ENV === 'development' ? " 'unsafe-eval'" : ''}`,
  "connect-src 'self' ws: wss:", "worker-src 'self' blob:", 'frame-src https: blob:', "media-src 'self' blob: https:", "object-src 'none'", "base-uri 'self'", "form-action 'self'", `frame-ancestors ${frame}`,
].join('; ')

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
    { source: '/((?!f/).*)', headers: [{ key: 'Content-Security-Policy', value: csp("'self'") }, { key: 'X-Frame-Options', value: 'SAMEORIGIN' }] },
    { source: '/f/:path*', headers: [{ key: 'Content-Security-Policy', value: csp('*') }] },
    { source: '/:path*', headers: [{ key: 'Referrer-Policy', value: 'strict-origin-when-cross-origin' }, { key: 'X-Content-Type-Options', value: 'nosniff' }, { key: 'Permissions-Policy', value: 'camera=(), microphone=(), geolocation=()' }] },
  ],
}
export default withPayload(config)
