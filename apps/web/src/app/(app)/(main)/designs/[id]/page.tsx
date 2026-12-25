import type { Metadata } from 'next'
import { Suspense } from 'react'
import { DesignEditor } from '@/components/finance/design-editor'
export const metadata: Metadata = { title: 'Design' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><DesignEditor key={id} id={id} /></Suspense> }
