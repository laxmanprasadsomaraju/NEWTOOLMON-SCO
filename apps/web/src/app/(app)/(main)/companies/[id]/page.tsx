import type { Metadata } from 'next'
import { Suspense } from 'react'
import { CompanyPage } from '@/components/crm/company-page'
export const metadata: Metadata = { title: 'Company' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><CompanyPage key={id} id={id} /></Suspense> }
