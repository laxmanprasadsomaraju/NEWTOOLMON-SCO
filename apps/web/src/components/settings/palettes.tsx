'use client'
import { Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { ApiError, api } from '@/lib/api'
import { useAction, type Me } from '@/lib/data'
import { contrast, isHex, PALETTES, PAPER, visible, type Brand } from '@/lib/look'
import { ColorButton } from '@/components/color-pick'
import { Button, IconButton, Input } from '@/components/ui'
import { Panel } from './parts'

const slug = (s: string) => s.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 36)
const far = (a: string, b: string) => { const c = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)), [x, y] = [c(a), c(b)]; return Math.hypot(...x.map((v, i) => v - y[i]!)) }
/** What a palette will look like on both pages, and what to know before using it. */
function checked(l: string[]): string[] {
  const own = l.filter(isHex), out: string[] = [], pale = own.filter((c) => contrast(c, PAPER[0]) < 3), dim = own.filter((c) => contrast(c, PAPER[1]) < 3); if (pale.length) out.push(`${pale.join(', ')} ${pale.length === 1 ? 'is' : 'are'} shown darker on a light page, to be seen there.`)
  if (dim.length) out.push(`${dim.join(', ')} ${dim.length === 1 ? 'is' : 'are'} shown lighter on a dark page.`); own.forEach((a, i) => own.slice(i + 1).forEach((b) => { if (far(a, b) < 45) out.push(`${a} and ${b} are hard to tell apart.`) })); return out
}
/** Colours of the organisation, defined once by an admin and offered wherever a chart gets its colours. */
export function BrandPalettes({ me }: { me: Me }) {
  const start = (me.org.settings.brand_palettes as Brand[] | undefined) ?? [], [l, set] = useState<Brand[]>(start), save = useAction((b: Brand[]) => api.patch('/org', { settings: { brand_palettes: b } }), ['me']), put = (i: number, p: Partial<Brand>) => set(l.map((x, k) => (k === i ? { ...x, ...p } : x))), dirty = JSON.stringify(l) !== JSON.stringify(start), err = save.error instanceof ApiError ? save.error.message : null
  // The key stays when a palette is renamed, so charts that use it keep it.
  const add = () => set([...l, { key: '', name: '', colors: [...PALETTES.standard.colors[0].slice(0, 4)] }]), keep = () => { const taken = new Set(l.map((b) => b.key)); save.mutate(l.map((b) => { if (b.key) return { ...b, name: b.name.trim() }; const base = slug(b.name) || 'palette'; let key = base, n = 2; while (taken.has(key)) key = `${base}-${n++}`; taken.add(key); return { ...b, key, name: b.name.trim() } }), { onSuccess: (o) => set(((o as { settings: { brand_palettes?: Brand[] } }).settings.brand_palettes) ?? []) }) }
  return <Panel title="Chart colours" body="Palettes of your own that everyone can pick for charts and dashboards. Change one here and every chart that uses it follows."><div className="grid gap-4">{l.map((b, i) => <div key={b.key || `new${i}`} data-item={b.key} className="grid gap-2.5 rounded-lg border border-line p-3"><div className="flex items-center gap-2"><Input data-action="settings.palettes.name" aria-label="Name of the palette" placeholder="Name, such as House colours" maxLength={60} value={b.name} onChange={(e) => put(i, { name: e.target.value })} /><IconButton data-action="settings.palettes.remove" label={`Remove ${b.name || 'this palette'}`} icon={Trash2} onClick={() => set(l.filter((_, k) => k !== i))} /></div>
      <div className="flex flex-wrap items-center gap-1.5">{b.colors.map((c, k) => <ColorButton key={k} label={`${b.name || 'palette'}, colour ${k + 1}`} value={c} auto={b.colors.length > 1 ? 'Remove' : null} onPick={(x) => put(i, { colors: x ? b.colors.map((y, j) => (j === k ? x : y)) : b.colors.filter((_, j) => j !== k) })} />)}{b.colors.length < 12 && <IconButton data-action="settings.palettes.add-colour" label="Add a colour" icon={Plus} onClick={() => put(i, { colors: [...b.colors, PALETTES.vivid.colors[0][b.colors.length % 8]!] })} />}</div>
      <div className="grid gap-2 sm:grid-cols-2">{([['On a light page', false], ['On a dark page', true]] as const).map(([name, dark]) => <figure key={name} className="rounded-md border border-line p-2" style={{ background: PAPER[dark ? 1 : 0] }}><div className="flex h-10 items-end gap-1">{b.colors.map((c, k) => <span key={k} className="flex-1 rounded-t-sm" style={{ height: `${100 - ((k * 23) % 60)}%`, background: visible(c, dark, 3) }} />)}</div><figcaption className="pt-1 text-xs" style={{ color: dark ? '#b4b6bd' : '#50525a' }}>{name}</figcaption></figure>)}</div>
      {checked(b.colors).map((t) => <p key={t} className="text-xs text-ink-2">{t}</p>)}</div>)}
    {err && <p role="alert" className="text-sm text-danger">{err}</p>}<div className="flex gap-2"><Button data-action="settings.palettes.add" icon={Plus} disabled={l.length >= 12} onClick={add}>Add a palette</Button>{(dirty || save.isPending) && <><Button data-action="settings.palettes.save" variant="primary" disabled={l.some((b) => !b.name.trim())} loading={save.isPending} onClick={keep}>Save palettes</Button><Button data-action="settings.palettes.cancel" variant="ghost" onClick={() => set(start)}>Cancel</Button></>}</div></div></Panel>
}
