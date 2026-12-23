import type { Metadata } from 'next'
import { Suspense } from 'react'
import { TimePage } from '@/components/time/time-page'
export const metadata: Metadata = { title: 'Time' }
export default function Page() { return <Suspense><TimePage /></Suspense> }
