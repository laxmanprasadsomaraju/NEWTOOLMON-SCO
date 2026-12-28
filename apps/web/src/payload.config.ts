import { postgresAdapter } from '@payloadcms/db-postgres'
import { lexicalEditor } from '@payloadcms/richtext-lexical'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { buildConfig } from 'payload'
import sharp from 'sharp'
import { Announcements, Articles, Media, TemplateGallery, Users } from './payload/collections'
import { Branding } from './payload/branding'
import { Website } from './payload/website'
import { migrations } from './payload/migrations'

const dir = path.dirname(fileURLToPath(import.meta.url))
if (!process.env.PAYLOAD_SECRET && process.env.NEXT_PHASE !== 'phase-production-build') throw new Error('PAYLOAD_SECRET is required')

/** Payload owns content only, in its own Postgres schema. Operational data belongs to the Rust engine. */
export default buildConfig({
  secret: process.env.PAYLOAD_SECRET ?? 'build-time-only',
  routes: { admin: '/admin', api: '/cms-api' },
  graphQL: { disable: true },
  admin: { user: Users.slug, // The usual pictures come from an outside service, which would get a fingerprint of the address.
    avatar: 'default', importMap: { baseDir: dir }, meta: { titleSuffix: ' · Keystead content' } },
  collections: [Users, Media, Articles, TemplateGallery, Announcements],
  globals: [Branding, Website],
  editor: lexicalEditor(),
  db: postgresAdapter({ schemaName: 'payload', migrationDir: path.resolve(dir, 'payload/migrations'), prodMigrations: migrations, push: false, pool: { connectionString: process.env.DATABASE_URL } }),
  typescript: { outputFile: path.resolve(dir, 'payload-types.ts') },
  sharp,
})
