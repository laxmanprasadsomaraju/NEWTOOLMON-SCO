import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ChasePage } from '@/components/finance/chase'
export const metadata: Metadata = { title: 'To send and to chase' }
export default function Page() { return <Suspense><ChasePage /></Suspense> }
