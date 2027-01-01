import { APIError, type Access, type AuthStrategy, type CollectionConfig } from 'payload'
import { virusIn } from '../lib/scan'

const API = process.env.API_URL ?? 'http://127.0.0.1:8080'

/** Signs people into the content admin with their Keystead session; there is no second password. */
const engineSession: AuthStrategy = {
  name: 'keystead',
  authenticate: async ({ headers, payload }) => {
    const cookie = headers.get('cookie')
    if (!cookie?.includes('ks_session=')) return { user: null }
    // Where the visitor is counts for organisations that only let their own networks in.
    const from: Record<string, string> = { cookie, 'x-keystead-idle': '1' }; for (const h of ['x-forwarded-for', 'x-proxy-secret', 'user-agent']) { const v = headers.get(h); if (v) from[h] = v }
    const res = await fetch(`${API}/api/v1/auth/me`, { headers: from, cache: 'no-store' }).catch(() => null)
    if (!res?.ok) return { user: null }
    const me = await res.json()
    // Where two-factor sign-in is required, nothing opens before it is set up.
    if (me.must_setup_2fa) return { user: null }
    // A person can hold different roles in different organisations, so identity here is per membership.
    const data = { coreId: me.user.id, orgId: me.org.id, email: me.user.email, name: me.user.name, role: me.role }
    const found = await payload.find({ collection: 'users', where: { and: [{ coreId: { equals: data.coreId } }, { orgId: { equals: data.orgId } }] }, limit: 1, overrideAccess: true })
    const old = found.docs[0]
    const same = old && old.email === data.email && old.name === data.name && old.role === data.role
    // Two first requests can race to create the mirror; the unique index lets one win and the other read it back.
    const make = () => payload.create({ collection: 'users', data, overrideAccess: true }).catch(async (e) => {
      const again = await payload.find({ collection: 'users', where: { and: [{ coreId: { equals: data.coreId } }, { orgId: { equals: data.orgId } }] }, limit: 1, overrideAccess: true })
      if (again.docs[0]) return again.docs[0]
      throw e
    })
    const user = !old ? await make() : same ? old : await payload.update({ collection: 'users', id: old.id, data, overrideAccess: true })
    return { user: { ...user, collection: 'users' } as never }
  },
}

type U = { role?: string; orgId?: string } | null
const isAdmin = (u: U) => !!u && (u.role === 'owner' || u.role === 'admin')
/** Content belongs to the organisation that made it. */
export const ownOrg: Access = ({ req }) => { const u = req.user as U; return u?.orgId ? { orgId: { equals: u.orgId } } : false }
export const adminOwnOrg: Access = ({ req }) => { const u = req.user as U; return isAdmin(u) && u?.orgId ? { orgId: { equals: u.orgId } } : false }
export const adminCreate: Access = ({ req }) => isAdmin(req.user as U)

const orgField = {
  name: 'orgId', type: 'text' as const, index: true, admin: { hidden: true },
  hooks: { beforeChange: [({ req, originalDoc }: { req: { user: unknown }; originalDoc?: { orgId?: string } }) => originalDoc?.orgId ?? (req.user as U)?.orgId] },
}
const contentAccess = { read: ownOrg, create: adminCreate, update: adminOwnOrg, delete: adminOwnOrg }

export const Users: CollectionConfig = {
  slug: 'users',
  labels: { singular: 'Person', plural: 'People' },
  auth: { disableLocalStrategy: true, strategies: [engineSession] },
  admin: { useAsTitle: 'name', description: 'Mirrored from Keystead when someone signs in. Manage people in Settings.' },
  access: { admin: ({ req }) => isAdmin(req.user as U), read: (a) => (isAdmin(a.req.user as U) ? ownOrg(a) : a.req.user ? { id: { equals: a.req.user.id } } : false), create: () => false, update: () => false, delete: () => false },
  indexes: [{ fields: ['coreId', 'orgId'], unique: true }],
  fields: [
    { name: 'coreId', type: 'text', required: true, index: true, admin: { readOnly: true } },
    { name: 'orgId', type: 'text', required: true, index: true, admin: { hidden: true } },
    { name: 'email', type: 'text', required: true }, { name: 'name', type: 'text' }, { name: 'role', type: 'text' },
  ],
}
/** Files stay inside their organisation, except the logo, which the sign-in page shows to everyone. */
const mediaRead: Access = async (args) => {
  const own = await ownOrg(args)
  const { logo } = await args.req.payload.findGlobal({ slug: 'branding', depth: 0, overrideAccess: true })
  if (!logo) return own
  const isLogo = { id: { equals: typeof logo === 'object' ? logo.id : logo } }
  return own && own !== true ? { or: [own, isLogo] } : isLogo
}
export const Media: CollectionConfig = {
  slug: 'media',
  access: { ...contentAccess, read: mediaRead, create: ({ req }) => !!req.user },
  hooks: { beforeOperation: [async ({ args, operation, req }) => {
    if ((operation === 'create' || operation === 'update') && req.file?.data) {
      const found = await virusIn(req.file.data).catch((e: unknown) => { req.payload.logger.error({ err: e, msg: 'the virus scanner gives no answer' }); throw new APIError("Files can't be checked for viruses right now. Try again in a few minutes.", 503, null, true) })
      if (found) throw new APIError(`This file seems to carry a virus (${found}), so it wasn't taken.`, 422, null, true)
    }
    return args
  }] },
  // SVG is excluded: it can carry script and is served from our own origin.
  upload: { staticDir: process.env.MEDIA_DIR ?? 'data/media', mimeTypes: ['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/avif'], imageSizes: [{ name: 'thumb', width: 320 }, { name: 'cover', width: 1600 }] },
  fields: [{ name: 'alt', type: 'text', required: true }, orgField],
}
export const Articles: CollectionConfig = {
  slug: 'articles',
  labels: { singular: 'Help article', plural: 'Help centre' },
  admin: { useAsTitle: 'title', defaultColumns: ['title', 'category', 'updatedAt'] },
  access: contentAccess, versions: { drafts: true },
  fields: [{ name: 'title', type: 'text', required: true }, { name: 'category', type: 'text' }, { name: 'summary', type: 'textarea' }, { name: 'body', type: 'richText' }, orgField],
}
export const TemplateGallery: CollectionConfig = {
  slug: 'template-gallery',
  labels: { singular: 'Template listing', plural: 'Template gallery' },
  admin: { useAsTitle: 'title', description: 'How templates are presented in the gallery. The template itself lives in the engine.' },
  access: contentAccess,
  fields: [{ name: 'title', type: 'text', required: true }, { name: 'templateKey', type: 'text', required: true, admin: { description: 'Key or id of the engine template' } }, { name: 'category', type: 'text' }, { name: 'blurb', type: 'textarea' }, { name: 'cover', type: 'upload', relationTo: 'media' }, { name: 'featured', type: 'checkbox' }, orgField],
}
export const Announcements: CollectionConfig = {
  slug: 'announcements',
  admin: { useAsTitle: 'title' }, access: contentAccess,
  fields: [{ name: 'title', type: 'text', required: true }, { name: 'body', type: 'textarea' }, { name: 'tone', type: 'select', options: ['info', 'success', 'warning'], defaultValue: 'info' }, { name: 'startsAt', type: 'date' }, { name: 'endsAt', type: 'date' }, orgField],
}
