import type { Metadata } from 'next'
import { BuilderPage } from '@/components/automations/flow/builder'
export const metadata: Metadata = { title: 'Workflow' }
export default async function Page({ params }: { params: Promise<{ id: string }> }) { return <BuilderPage id={(await params).id} /> }
