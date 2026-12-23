import type { Metadata } from 'next'
import { Signup } from '@/components/auth/signup'
export const metadata: Metadata = { title: 'Create your organisation' }
export default function Page() { return <Signup /> }
