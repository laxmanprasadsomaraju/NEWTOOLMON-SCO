import type { GlobalConfig } from 'payload'
/** Installation-wide look of sign-in and public pages. */
export const Branding: GlobalConfig = {
  slug: 'branding',
  access: {
    read: () => true,
    // With open sign-up, owners are strangers to each other, so nobody may restyle the shared sign-in page.
    update: ({ req }) => process.env.OPEN_SIGNUP !== 'true' && (req.user as { role?: string } | null)?.role === 'owner',
  },
  fields: [{ name: 'productName', type: 'text', defaultValue: 'Keystead' }, { name: 'tagline', type: 'text' }, { name: 'accent', type: 'text', admin: { description: 'Hex colour, e.g. #1c62c4. Leave empty for black and white.' }, validate: (v: unknown) => !v || /^#[0-9a-f]{6}$/i.test(String(v)) || 'Use a hex colour such as #1c62c4' }, { name: 'logo', type: 'upload', relationTo: 'media' }],
}
