import type { Metadata } from 'next'
import { DocPage } from '@/components/docs/page'
export const metadata: Metadata = { title: 'Doc' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <DocPage key={id} id={id} /> }
