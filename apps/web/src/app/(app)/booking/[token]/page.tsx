import type { Metadata } from 'next'
import { Suspense } from 'react'
import { BookedPage } from '@/components/sign/booking-page'
// The address is the key, so it is never passed on or indexed.
export const metadata: Metadata = { title: 'Your booking', robots: { index: false }, referrer: 'no-referrer' }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { const { token } = await params; return <Suspense><BookedPage key={token} token={token} /></Suspense> }
