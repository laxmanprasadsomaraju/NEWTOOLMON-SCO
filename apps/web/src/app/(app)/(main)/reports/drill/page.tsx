import type { Metadata } from 'next'
import { Suspense } from 'react'
import { DrillPage } from '@/components/reports/drill'
export const metadata: Metadata = { title: 'Records behind a figure' }
export default function Page() { return <Suspense><DrillPage /></Suspense> }
