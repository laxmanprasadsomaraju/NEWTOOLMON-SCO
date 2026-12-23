import type { Metadata } from 'next'
import { Suspense } from 'react'
import { DealsPage } from '@/components/crm/deals-page'
export const metadata: Metadata = { title: 'Deals' }
export default function Page() { return <Suspense><DealsPage /></Suspense> }
