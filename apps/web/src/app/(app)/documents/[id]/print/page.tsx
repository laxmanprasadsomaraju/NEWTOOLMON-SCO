import type { Metadata } from 'next'
import { Suspense } from 'react'
import { PrintPage } from '@/components/finance/print-page'
export const metadata: Metadata = { title: 'Print' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><PrintPage key={id} id={id} /></Suspense> }
