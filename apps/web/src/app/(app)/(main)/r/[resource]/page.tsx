import type { Metadata } from 'next'
import { Browse } from '@/components/browse'
export const metadata: Metadata = { title: 'Records' }
export default async function Page({ params }: { params: Promise<{ resource: string }> }) { const { resource } = await params; return <Browse key={resource} resource={resource} /> }
