import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ImportPage } from '@/components/import'
export const metadata: Metadata = { title: 'Import data' }
export default function Page() { return <Suspense><ImportPage /></Suspense> }
