import type { Metadata } from 'next'
import { Suspense } from 'react'
import { PlannerPage } from '@/components/planner/planner-page'
export const metadata: Metadata = { title: 'Planner' }
export default function Page() { return <Suspense><PlannerPage /></Suspense> }
