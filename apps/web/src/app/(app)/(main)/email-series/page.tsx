import type { Metadata } from 'next'
import { Suspense } from 'react'
import { EmailSeriesPage } from '@/components/mail/series'
export const metadata: Metadata = { title: 'Email series' }
export default function Page() { return <Suspense><EmailSeriesPage /></Suspense> }
