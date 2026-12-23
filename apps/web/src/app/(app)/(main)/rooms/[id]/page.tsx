import type { Metadata } from 'next'
import { Suspense } from 'react'
import { RoomPage } from '@/components/agreements/rooms-page'
export const metadata: Metadata = { title: 'Room' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><RoomPage key={id} id={id} /></Suspense> }
