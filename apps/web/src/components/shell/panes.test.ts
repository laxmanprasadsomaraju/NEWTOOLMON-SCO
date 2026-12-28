import { readdirSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it } from 'vitest'
import { arrive, backBeside, closeTabs, goBeside, inNewTab, MAX_TABS, openBeside, pin, swap, usePanes } from '@/lib/panes'
import { match, ROUTES } from './routes'

const pages = (dir: string, at = ''): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? pages(join(dir, e.name), `${at}/${e.name}`) : e.name === 'page.tsx' ? [at] : [])
const s = () => usePanes.getState(), hrefs = () => s().tabs.map((t) => t.href), front = () => s().tabs.find((t) => t.id === s().active)!
beforeEach(() => usePanes.setState({ key: null, tabs: [], active: null, recent: [], focus: 'main' }))

describe('pages in panes', () => {
  it('knows every page of the app', () => { expect(ROUTES.map((r) => r.path).sort()).toEqual(pages(join(process.cwd(), 'src/app/(app)/(main)')).filter((p) => !['/settings', '/[...lost]'].includes(p)).sort()) })
  it('prefers a fixed address to a variable one', () => { expect(match('/reports/new')?.def.path).toBe('/reports/new'); expect(match('/reports/wip?x=1')?.params).toEqual({ name: 'wip' }); expect(match('/agreements/templates')?.def.path).toBe('/agreements/templates'); expect(match('/login')).toBeNull(); expect(match('/boards/%E0%A4%A')).toBeNull() })
})
describe('tabs', () => {
  it('moves the tab in front, unless a new one is asked for', () => { arrive('/home'); arrive('/boards/1'); expect(hrefs()).toEqual(['/boards/1']); inNewTab(); arrive('/docs'); expect(hrefs()).toEqual(['/boards/1', '/docs']); expect(front().href).toBe('/docs') })
  it('goes to the tab that already has the page, and keeps its new view', () => { arrive('/boards/1'); inNewTab(); arrive('/docs'); arrive('/boards/1?view=2'); expect(hrefs()).toEqual(['/boards/1?view=2', '/docs']); expect(front().href).toBe('/boards/1?view=2') })
  it('leaves a pinned page where it is', () => { arrive('/home'); pin(front().id); arrive('/docs'); expect(hrefs()).toEqual(['/home', '/docs']) })
  it('closes the longest unused one when there are too many, never a pinned one', () => { arrive('/home'); pin(front().id); usePanes.setState({ tabs: s().tabs.map((t) => ({ ...t, used: 0 })) }); for (let i = 0; i < MAX_TABS + 3; i++) { inNewTab(); arrive(`/boards/${i}`) } expect(s().tabs).toHaveLength(MAX_TABS); expect(hrefs()).toContain('/home') })
  it('says where to go after closing the page in front', () => { arrive('/home'); inNewTab(); arrive('/docs'); expect(closeTabs([front().id])).toBe('/home'); expect(closeTabs([front().id])).toBe('/home'); expect(s().tabs).toHaveLength(0) })
})
describe('beside', () => {
  it('opens a page once, with its own way back', () => { arrive('/home'); openBeside('/docs'); openBeside('/docs?x=1'); expect(front().beside).toHaveLength(1); const id = front().beside[0]!.id; goBeside(id, '/docs/1', true); expect(front().beside[0]!.href).toBe('/docs/1'); backBeside(id); expect(front().beside[0]!.href).toBe('/docs?x=1'); expect(front().href).toBe('/home') })
  it('replaces the last one when there is no room', () => { arrive('/home'); openBeside('/docs', '', 1); openBeside('/goals', '', 1); expect(front().beside.map((b) => b.href)).toEqual(['/goals']) })
  it('swaps sides', () => { arrive('/home'); openBeside('/docs'); expect(swap(front().beside[0]!.id)).toBe('/docs'); expect(front().href).toBe('/docs'); expect(front().beside[0]!.href).toBe('/home') })
})
