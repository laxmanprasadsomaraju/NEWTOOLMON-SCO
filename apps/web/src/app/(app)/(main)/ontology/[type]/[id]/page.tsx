import type { Metadata } from 'next'
import { RecordGraph } from '@/components/ontology/record-graph'
export const metadata: Metadata = { title: 'Record links' }
export default async function Page({ params }: { params: Promise<{ type: string; id: string }> }) { const { type, id } = await params; return <RecordGraph key={`${type}/${id}`} type={type} id={id} /> }
