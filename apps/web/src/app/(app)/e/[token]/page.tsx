import type { Metadata } from 'next'
import { Suspense } from 'react'
import { SharePage } from '@/components/finance/share-page'
export const metadata: Metadata = { title: 'Shared', robots: { index: false } }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { const { token } = await params; return <Suspense><SharePage key={token} token={token} embedded /></Suspense> }
