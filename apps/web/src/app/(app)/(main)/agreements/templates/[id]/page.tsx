import type { Metadata } from 'next'
import { Suspense } from 'react'
import { TemplatePage } from '@/components/agreements/template-page'
export const metadata: Metadata = { title: 'Template' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><TemplatePage key={id} id={id} /></Suspense> }
