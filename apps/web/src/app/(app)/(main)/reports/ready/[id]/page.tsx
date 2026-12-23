import type { Metadata } from 'next'
import { ReadyReport } from '@/components/reports/builder'
export const metadata: Metadata = { title: 'Report' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <ReadyReport id={id} /> }
