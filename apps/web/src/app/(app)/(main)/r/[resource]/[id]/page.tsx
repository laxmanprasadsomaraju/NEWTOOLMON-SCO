import type { Metadata } from 'next'
import { RecordPage } from '@/components/browse/record'
export const metadata: Metadata = { title: 'Record' }
export default async function Page({ params }: { params: Promise<{ resource: string; id: string }> }) { const { resource, id } = await params; return <RecordPage key={`${resource}/${id}`} resource={resource} id={id} /> }
