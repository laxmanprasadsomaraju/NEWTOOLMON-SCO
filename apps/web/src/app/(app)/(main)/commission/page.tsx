import type { Metadata } from 'next'
import { Suspense } from 'react'
import { CommissionPage } from '@/components/finance/commission-page'
export const metadata: Metadata = { title: 'Commission' }
export default function Page() { return <Suspense><CommissionPage /></Suspense> }
