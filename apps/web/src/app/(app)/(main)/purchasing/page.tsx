import type { Metadata } from 'next'
import { Suspense } from 'react'
import { PurchasingPage } from '@/components/finance/purchasing-page'
export const metadata: Metadata = { title: 'Purchasing' }
export default function Page() { return <Suspense><PurchasingPage /></Suspense> }
