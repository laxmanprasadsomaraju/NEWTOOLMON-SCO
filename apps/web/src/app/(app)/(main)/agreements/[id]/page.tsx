import type { Metadata } from 'next'
import { Suspense } from 'react'
import { AgreementPage } from '@/components/agreements/agreement-page'
export const metadata: Metadata = { title: 'Agreement' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><AgreementPage key={id} id={id} /></Suspense> }
