import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ReportPage } from '@/components/reports/report-page'
export const metadata: Metadata = { title: 'Report' }
export default async function Page({ params }: { params: Promise<{ name: string }> }) { const { name } = await params; return <Suspense><ReportPage key={name} name={name} /></Suspense> }
