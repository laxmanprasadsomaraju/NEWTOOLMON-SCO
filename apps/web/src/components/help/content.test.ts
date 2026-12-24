import { expect, it } from 'vitest'
import { FOOT, NAV } from '@/components/shell/nav'
import { titleFor } from '@/components/settings/nav'
import { GUIDES } from './content'
it('links only to pages that exist', () => {
  const pages = new Set(['/boards', ...[...NAV.flatMap((n) => n.links), ...FOOT].map((l) => l.href)])
  for (const s of GUIDES.flatMap((g) => g.steps)) if (s.href) expect(s.href.startsWith('/settings/') ? titleFor(s.href.slice(10)) : pages.has(s.href.split('?')[0]!), s.href).toBeTruthy()
})
