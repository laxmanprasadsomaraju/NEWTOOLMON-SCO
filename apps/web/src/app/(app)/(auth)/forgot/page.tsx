import type { Metadata } from 'next'
import { Forgot } from '@/components/auth/recover'
export const metadata: Metadata = { title: 'Reset your password' }
export default function Page() { return <Forgot /> }
