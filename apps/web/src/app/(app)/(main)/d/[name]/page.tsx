import type { Metadata } from 'next'
import { NamedPage } from '@/components/dashboards/address'
export const metadata: Metadata = { title: 'Dashboard' }
export default async function Page({ params }: { params: Promise<{ name: string }> }) { const { name } = await params; return <NamedPage key={name} name={decodeURIComponent(name)} /> }
