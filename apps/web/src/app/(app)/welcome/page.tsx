import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { connection } from 'next/server'
import { WebsitePage } from '@/components/website/page'
import { getBrand, getWebsite } from '@/payload/content'
export async function generateMetadata(): Promise<Metadata> { const [w, b] = await Promise.all([getWebsite(), getBrand()]); return { metadataBase: new URL(process.env.PUBLIC_URL || 'http://localhost:3000'), title: { absolute: `${b.name}: ${w.headline}` }, description: w.lead, openGraph: { title: w.headline, description: w.lead, images: ['/website/dashboard.webp'] } } }
export default async function Page() { await connection(); const [w, b] = await Promise.all([getWebsite(), getBrand()]); if (!w.shown) notFound(); return <WebsitePage w={w} name={b.name} logo={b.logo} /> }
