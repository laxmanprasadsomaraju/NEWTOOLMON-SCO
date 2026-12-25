import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ReadyPage } from '@/components/finance/ready'
export const metadata: Metadata = { title: 'Ready to invoice' }
export default function Page() { return <Suspense><ReadyPage /></Suspense> }
