import type { Metadata } from 'next'
import { Suspense } from 'react'
import { TaxOverviewPage } from '@/components/finance/tax-overview'
export const metadata: Metadata = { title: 'Tax overview' }
export default function Page() { return <Suspense><TaxOverviewPage /></Suspense> }
