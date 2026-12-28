import type { Metadata } from 'next'
import { Suspense } from 'react'
import { StepPage } from '@/components/onboarding/journey'
export const metadata: Metadata = { title: 'Onboarding step' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><StepPage key={id} id={id} /></Suspense> }
