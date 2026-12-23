import type { Metadata } from 'next'
import { Suspense } from 'react'
import { AgreementsPage } from '@/components/agreements/list-page'
export const metadata: Metadata = { title: 'Agreements' }
export default function Page() { return <Suspense><AgreementsPage /></Suspense> }
