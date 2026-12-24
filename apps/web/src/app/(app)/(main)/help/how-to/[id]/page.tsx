import type { Metadata } from 'next'
import { UseCasePage } from '@/components/help/use-cases'
export const metadata: Metadata = { title: 'How to' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { return <UseCasePage id={(await params).id} /> }
