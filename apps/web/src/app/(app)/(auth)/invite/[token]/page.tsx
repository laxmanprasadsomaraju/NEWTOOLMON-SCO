import type { Metadata } from 'next'
import { Invite } from '@/components/auth/recover'
// The token is in the address: never send it to another site.
export const metadata: Metadata = { title: 'Accept your invitation', referrer: 'no-referrer', robots: { index: false } }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { return <Invite token={(await params).token} /> }
