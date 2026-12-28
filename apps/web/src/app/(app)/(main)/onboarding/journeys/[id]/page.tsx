import type { Metadata } from 'next'
import { Suspense } from 'react'
import { JourneyPage } from '@/components/onboarding/journey'
export const metadata: Metadata = { title: 'First weeks' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><JourneyPage key={id} id={id} /></Suspense> }
