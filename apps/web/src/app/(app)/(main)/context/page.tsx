import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ContextPage } from '@/components/context'
export const metadata: Metadata = { title: 'Context' }
export default function Page() { return <Suspense><ContextPage /></Suspense> }
