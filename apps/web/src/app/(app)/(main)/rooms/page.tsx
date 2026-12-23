import type { Metadata } from 'next'
import { Suspense } from 'react'
import { RoomsPage } from '@/components/agreements/rooms-page'
export const metadata: Metadata = { title: 'Rooms' }
export default function Page() { return <Suspense><RoomsPage /></Suspense> }
