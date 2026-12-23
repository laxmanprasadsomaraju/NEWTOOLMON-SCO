import type { Metadata } from 'next'
import { HelpArticle } from '@/components/help'
export const metadata: Metadata = { title: 'Help' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <HelpArticle key={id} id={id} /> }
