import type { Metadata } from 'next'
import { Suspense } from 'react'
import { PeoplePricesPage } from '@/components/prices/page'
export const metadata: Metadata = { title: 'People and prices' }
export default function Page() { return <Suspense><PeoplePricesPage /></Suspense> }
