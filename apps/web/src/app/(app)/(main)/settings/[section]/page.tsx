import type { Metadata } from 'next'
import { SettingsPage } from '@/components/settings'
import { titleFor } from '@/components/settings/nav'
type P = { params: Promise<{ section: string }> }
export async function generateMetadata({ params }: P): Promise<Metadata> { return { title: titleFor((await params).section) ?? 'Settings' } }
export default async function Page({ params }: P) { return <SettingsPage section={(await params).section} /> }
