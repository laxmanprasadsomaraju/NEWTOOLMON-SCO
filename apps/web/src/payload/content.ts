import 'server-only'
import config from '@payload-config'
import { getPayload } from 'payload'
import { cache } from 'react'
import { DEFAULT_BRAND, type Brand } from '@/lib/brand'
import { DEFAULT_WEBSITE, type Website } from '@/lib/website'

let downUntil = 0
/** Look of the public pages. Sign-in must work even when the content database doesn't, so any failure means defaults. */
export const getBrand = cache(async (): Promise<Brand> => {
  if (Date.now() < downUntil) return DEFAULT_BRAND
  const read = async (): Promise<Brand> => {
    const payload = await getPayload({ config }), b = await payload.findGlobal({ slug: 'branding', depth: 1, overrideAccess: true })
    return { name: b.productName || DEFAULT_BRAND.name, tagline: b.tagline || null, accent: b.accent || null, logo: b.logo && typeof b.logo === 'object' ? b.logo.url ?? null : null }
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  const late = new Promise<never>((_, no) => { timer = setTimeout(() => no(new Error('content database is slow')), 3000) })
  try { return await Promise.race([read(), late]) } catch (e) { console.warn('Branding unavailable, using defaults:', e instanceof Error ? e.message : e); downUntil = Date.now() + 30_000; return DEFAULT_BRAND } finally { clearTimeout(timer) }
})

/** The website's texts. Whatever is empty, and everything when the content database is away, is what we wrote ourselves. */
export const getWebsite = cache(async (): Promise<Website> => {
  try {
    const w = await (await getPayload({ config })).findGlobal({ slug: 'website', depth: 1, overrideAccess: true }), out: Record<string, unknown> = { ...DEFAULT_WEBSITE }
    for (const k of Object.keys(DEFAULT_WEBSITE)) { const v = (w as unknown as Record<string, unknown>)[k]; if (typeof v === 'boolean' || (typeof v === 'string' && v) || (Array.isArray(v) && v.length)) out[k] = v }
    const site = out as Website; return { ...site, roles: site.roles.map((r) => ({ ...r, picture: r.picture && typeof r.picture === 'object' ? ((r.picture as { url?: string | null }).url ?? null) : null })) }
  } catch (e) { console.warn('Website texts unavailable, using our own:', e instanceof Error ? e.message : e); return DEFAULT_WEBSITE }
})
