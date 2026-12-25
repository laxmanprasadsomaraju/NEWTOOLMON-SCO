import type { Metadata } from 'next'
import { Suspense } from 'react'
import { Gallery } from '@/components/dashboards/gallery'
export const metadata: Metadata = { title: 'Ready-made dashboards' }
export default function Page() { return <Suspense><Gallery /></Suspense> }
