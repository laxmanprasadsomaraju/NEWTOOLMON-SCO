import type { Metadata } from 'next'
import { Suspense } from 'react'
import { SignPage } from '@/components/sign/sign-page'
// The address is the key to the document, so it is never passed on or indexed.
export const metadata: Metadata = { title: 'Document', robots: { index: false }, referrer: 'no-referrer' }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { const { token } = await params; return <Suspense><SignPage key={token} token={token} /></Suspense> }
