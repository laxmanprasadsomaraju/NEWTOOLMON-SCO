import type { Metadata } from 'next'
import { Reset } from '@/components/auth/recover'
// The token is in the address: never send it to another site.
export const metadata: Metadata = { title: 'Choose a new password', referrer: 'no-referrer', robots: { index: false } }
export default async function Page({ params }: { params: Promise<{ token: string }> }) { return <Reset token={(await params).token} /> }
