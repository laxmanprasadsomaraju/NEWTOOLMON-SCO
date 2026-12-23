import type { Metadata } from 'next'
import { getPayload } from 'payload'
import config from '@payload-config'
import { PublicFormPage } from '@/components/boards/public-form'
import type { Media } from '@/payload-types'

export const metadata: Metadata = { title: 'Form', robots: { index: false } }
export const dynamic = 'force-dynamic'
/** Open to anyone with the link, inside other sites' frames too, so it renders without the app shell. */
export default async function Page({ params, searchParams }: { params: Promise<{ token: string }>; searchParams: Promise<{ embed?: string }> }) {
  const [{ token }, { embed }] = await Promise.all([params, searchParams])
  // A form still has to work when the branding store doesn't.
  const brand = await getPayload({ config }).then((p) => p.findGlobal({ slug: 'branding', depth: 1 })).catch(() => null), logo = brand?.logo && typeof brand.logo === 'object' ? (brand.logo as Media).url ?? null : null
  return <PublicFormPage token={token} embed={!!embed} brand={{ name: brand?.productName ?? 'Keystead', accent: brand?.accent ?? null, logo }} />
}
