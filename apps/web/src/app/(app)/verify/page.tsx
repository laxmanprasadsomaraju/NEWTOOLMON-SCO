import type { Metadata } from 'next'
import { VerifyPage } from '@/components/sign/verify-page'
export const metadata: Metadata = { title: 'Check a signed document' }
export default function Page() { return <VerifyPage /> }
