import type { Metadata } from 'next'
import { Suspense } from 'react'
import { BookPage } from '@/components/sign/booking-page'
// The address is the key, so it is never passed on or indexed.
export const metadata: Metadata = { title: 'Book a time', robots: { index: false }, referrer: 'no-referrer' }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { const { token } = await params; return <Suspense><BookPage key={token} token={token} /></Suspense> }
