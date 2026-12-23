import type { Metadata } from 'next'
import { getPayload } from 'payload'
import config from '@payload-config'
import { PublicPrivacy } from '@/components/privacy/public'
import type { Media } from '@/payload-types'

export const metadata: Metadata = { title: 'Your data', robots: { index: false }, referrer: 'no-referrer' }
export const dynamic = 'force-dynamic'
/** Where anyone asks what an organisation holds about them. No account, no app shell. */
export default async function Page({ params, searchParams }: { params: Promise<{ org: string }>; searchParams: Promise<{ request?: string }> }) {
  const [{ org }, { request }] = await Promise.all([params, searchParams])
  // The page still has to work when the branding store doesn't.
  const brand = await getPayload({ config }).then((p) => p.findGlobal({ slug: 'branding', depth: 1 })).catch(() => null), logo = brand?.logo && typeof brand.logo === 'object' ? (brand.logo as Media).url ?? null : null
  return <PublicPrivacy org={org} request={typeof request === 'string' ? request : null} accent={brand?.accent ?? null} logo={logo} />
}
