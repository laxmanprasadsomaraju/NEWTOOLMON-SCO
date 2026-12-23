import type { Metadata } from 'next'
import { Suspense } from 'react'
import { TimeOffPage } from '@/components/time/time-off-page'
export const metadata: Metadata = { title: 'Time off' }
export default function Page() { return <Suspense><TimeOffPage /></Suspense> }
