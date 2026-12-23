import type { Metadata } from 'next'
import { SavedReport } from '@/components/reports/builder'
export const metadata: Metadata = { title: 'Report' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <SavedReport id={id} /> }
