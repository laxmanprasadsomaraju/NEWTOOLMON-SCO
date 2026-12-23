import type { Metadata } from 'next'
import { Suspense } from 'react'
import { RoomPage } from '@/components/sign/room-page'
// The address is the key, so it is never passed on or indexed.
export const metadata: Metadata = { title: 'Room', robots: { index: false }, referrer: 'no-referrer' }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { const { token } = await params; return <Suspense><RoomPage key={token} token={token} /></Suspense> }
