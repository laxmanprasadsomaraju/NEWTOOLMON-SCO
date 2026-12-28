import '@fontsource-variable/hanken-grotesk'
import '@fontsource-variable/geist-mono'
import './globals.css'
import type { Metadata, Viewport } from 'next'
import { headers } from 'next/headers'
import type { ReactNode } from 'react'
import { Providers } from '@/components/providers'

export const metadata: Metadata = { title: { default: 'Keystead', template: '%s · Keystead' }, description: 'Run the work and the business around it in one place.', manifest: '/manifest.webmanifest', icons: { icon: '/icon.svg', apple: '/apple-touch-icon.png' } }
export const viewport: Viewport = { width: 'device-width', initialScale: 1, themeColor: [{ media: '(prefers-color-scheme: light)', color: '#ffffff' }, { media: '(prefers-color-scheme: dark)', color: '#000000' }] }
export default async function Root({ children }: { children: ReactNode }) {
  return <html lang="en" suppressHydrationWarning><body><Providers nonce={(await headers()).get('x-nonce') ?? undefined}>{children}</Providers></body></html>
}
