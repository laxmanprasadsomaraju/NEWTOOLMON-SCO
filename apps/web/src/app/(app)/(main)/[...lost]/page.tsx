import { notFound, redirect } from 'next/navigation'
import { lostAddress } from '@/lib/record-url'
/** Every address that is no page: a record under its list opens where it lives, anything else says so inside the app. */
export default async function Lost({ params }: { params: Promise<{ lost: string[] }> }) { const to = lostAddress((await params).lost); if (to) redirect(to); notFound() }
