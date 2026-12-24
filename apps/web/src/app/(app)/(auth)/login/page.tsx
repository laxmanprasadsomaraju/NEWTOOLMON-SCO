import type { Metadata } from 'next'
import { Login } from '@/components/auth/login'
export const metadata: Metadata = { title: 'Sign in' }
export default async function Page({ searchParams }: { searchParams: Promise<Record<'next' | 'org' | 'sso_error', string | string[] | undefined>> }) { const q = await searchParams, one = (v?: string | string[]) => (typeof v === 'string' ? v : undefined); return <Login next={one(q.next)} org={one(q.org)} problem={one(q.sso_error)} /> }
