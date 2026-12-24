import type { Metadata } from 'next'
import { Suspense } from 'react'
import { DuplicatesPage } from '@/components/duplicates'
export const metadata: Metadata = { title: 'Duplicates' }
export default function Page() { return <Suspense><DuplicatesPage /></Suspense> }
