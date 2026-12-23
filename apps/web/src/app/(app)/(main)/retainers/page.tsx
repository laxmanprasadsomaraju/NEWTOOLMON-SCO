import type { Metadata } from 'next'
import { Suspense } from 'react'
import { RetainersPage } from '@/components/finance/retainers-page'
export const metadata: Metadata = { title: 'Retainers' }
export default function Page() { return <Suspense><RetainersPage /></Suspense> }
