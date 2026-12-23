import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ClausesPage } from '@/components/agreements/clauses-page'
export const metadata: Metadata = { title: 'Clauses' }
export default function Page() { return <Suspense><ClausesPage /></Suspense> }
