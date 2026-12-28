import type { Metadata } from 'next'
import { Suspense } from 'react'
import { PlanPage } from '@/components/onboarding/plan'
export const metadata: Metadata = { title: 'Onboarding plan' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><PlanPage key={id} id={id} /></Suspense> }
