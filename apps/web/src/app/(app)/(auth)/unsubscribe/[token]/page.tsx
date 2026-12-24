import type { Metadata } from 'next'
import { Unsubscribe } from '@/components/auth/unsubscribe'
export const metadata: Metadata = { title: 'Fewer emails', robots: { index: false }, referrer: 'no-referrer' }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { return <Unsubscribe token={(await params).token} /> }
