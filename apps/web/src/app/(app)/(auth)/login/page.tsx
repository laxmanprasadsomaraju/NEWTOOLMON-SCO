import type { Metadata } from 'next'
import { Login } from '@/components/auth/login'
export const metadata: Metadata = { title: 'Sign in' }
export default async function Page({ searchParams }: { searchParams: Promise<{ next?: string | string[] }> }) { const { next } = await searchParams; return <Login next={typeof next === 'string' ? next : undefined} /> }
