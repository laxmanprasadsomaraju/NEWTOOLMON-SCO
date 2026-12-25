import type { Metadata } from 'next'
import { Suspense } from 'react'
import { GraphPage } from '@/components/graph'
export const metadata: Metadata = { title: 'Connections' }
export default function Page() { return <Suspense><GraphPage /></Suspense> }
