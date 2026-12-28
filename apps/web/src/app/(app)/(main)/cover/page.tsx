import type { Metadata } from 'next'
import { Suspense } from 'react'
import { CoverPage } from '@/components/cover'
export const metadata: Metadata = { title: 'Cover' }
export default function Page() { return <Suspense><CoverPage /></Suspense> }
