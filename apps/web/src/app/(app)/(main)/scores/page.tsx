import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ScoresPage } from '@/components/crm/scores'
export const metadata: Metadata = { title: 'Scores' }
export default function Page() { return <Suspense><ScoresPage /></Suspense> }
