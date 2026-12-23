'use client'
import { useEffect, useRef, useState } from 'react'
import { cn } from '@/lib/format'
import { toPng } from '@/lib/agreements/pdf'
import { Button, FormField, Input } from '@/components/ui'
import type { Mark } from './types'
import { useWords } from './words'

type Point = { x: number; y: number }
const W = 900, H = 300
/** Draws strokes as plain lines. Only the picture is kept: no speed, pressure or timing, which could identify a person. */
function paint(c: HTMLCanvasElement, strokes: Point[][]) {
  const g = c.getContext('2d')!; g.clearRect(0, 0, c.width, c.height); g.lineWidth = 6; g.lineCap = g.lineJoin = 'round'; g.strokeStyle = g.fillStyle = '#111c5c'
  for (const s of strokes) { if (s.length === 1) { g.beginPath(); g.arc(s[0]!.x, s[0]!.y, 4, 0, 7); g.fill(); continue } g.beginPath(); g.moveTo(s[0]!.x, s[0]!.y); for (let i = 1; i < s.length - 1; i++) g.quadraticCurveTo(s[i]!.x, s[i]!.y, (s[i]!.x + s[i + 1]!.x) / 2, (s[i]!.y + s[i + 1]!.y) / 2); g.lineTo(s.at(-1)!.x, s.at(-1)!.y); g.stroke() }
}
/** Only the inked part, so it fills its field. */
function cut(c: HTMLCanvasElement, strokes: Point[][]) {
  const p = strokes.flat(), x0 = Math.max(0, Math.min(...p.map((q) => q.x)) - 10), y0 = Math.max(0, Math.min(...p.map((q) => q.y)) - 10), w = Math.min(W, Math.max(...p.map((q) => q.x)) + 10) - x0, h = Math.min(H, Math.max(...p.map((q) => q.y)) + 10) - y0
  const o = document.createElement('canvas'); o.width = Math.ceil(w); o.height = Math.ceil(h); o.getContext('2d')!.drawImage(c, -x0, -y0); return o.toDataURL('image/png')
}
function Draw({ onChange }: { onChange: (m: Mark | null) => void }) {
  const { t } = useWords(), ref = useRef<HTMLCanvasElement>(null), strokes = useRef<Point[][]>([]), on = useRef(false), [n, setN] = useState(0)
  const at = (e: React.PointerEvent) => { const r = ref.current!.getBoundingClientRect(); return { x: ((e.clientX - r.left) / r.width) * W, y: ((e.clientY - r.top) / r.height) * H } }
  const end = () => { if (!on.current) return; on.current = false; setN(strokes.current.length); onChange({ method: 'drawn', image: cut(ref.current!, strokes.current) }) }
  return <div className="grid gap-1.5"><p id="draw-l" className="text-sm font-medium text-ink-2">{t('sig_draw_label')}</p><div className="relative"><canvas ref={ref} width={W} height={H} role="img" aria-labelledby="draw-l" aria-describedby="draw-h" className="aspect-[3/1] w-full touch-none rounded-md border border-line-strong bg-white"
    onPointerDown={(e) => { if (e.button) return; e.currentTarget.setPointerCapture(e.pointerId); on.current = true; strokes.current.push([at(e)]); paint(ref.current!, strokes.current) }} onPointerMove={(e) => { if (on.current) { strokes.current.at(-1)!.push(at(e)); paint(ref.current!, strokes.current) } }} onPointerUp={end} onPointerCancel={end} /><span aria-hidden className="pointer-events-none absolute inset-x-[8%] bottom-[24%] border-b border-dashed border-[#b8b4a8]" /></div>
    <div className="flex items-center gap-3"><p id="draw-h" className="flex-1 text-sm text-ink-2">{t('sig_draw_hint')}</p>{n > 0 && <Button data-action="sign.signature-pad.press" className="h-9" onClick={() => { strokes.current = []; paint(ref.current!, []); setN(0); onChange(null) }}>{t('sig_clear')}</Button>}</div></div>
}
function Upload({ value, onChange }: { value: Mark | null; onChange: (m: Mark | null) => void }) {
  const { t } = useWords(), [bad, setBad] = useState(false)
  return <FormField label={t('sig_upload_label')} error={bad ? t('err_image') : undefined}>{(p) => <div className="grid gap-2"><input data-action="sign.signature-pad.method" {...p} type="file" accept="image/*" className="text-sm file:me-3 file:h-10 file:rounded-md file:border file:border-line-strong file:bg-surface file:px-3" onChange={async (e) => { const f = e.target.files?.[0]; if (!f) return; try { const image = await toPng(f); setBad(false); onChange({ method: 'uploaded', image }) } catch { setBad(true); onChange(null) } }} />{value?.method === 'uploaded' && <img src={value.image} alt={t('signature')} className="max-h-28 max-w-full justify-self-start rounded border border-line bg-white object-contain p-2" />}</div>}</FormField>
}
/** Typing comes first: it works for everyone and counts the same. */
export function SignaturePad({ what, name, value, onChange, error }: { what: 'signature' | 'initials'; name: string; value: Mark | null; onChange: (m: Mark | null) => void; error?: string }) {
  const { t } = useWords(), [how, setHow] = useState<'typed' | 'drawn' | 'uploaded'>(value?.method ?? 'typed'), first = what === 'initials' ? name.split(/\s+/).filter(Boolean).map((x) => x[0]).join('').slice(0, 4) : name, [text, setText] = useState(value?.method === 'typed' ? value.text : first)
  const type = (s: string) => { setText(s); onChange(s.trim() ? { method: 'typed', text: s.trim() } : null) }
  useEffect(() => { if (how === 'typed' && !value && text.trim()) onChange({ method: 'typed', text: text.trim() }) }, [how]) // eslint-disable-line react-hooks/exhaustive-deps
  return <div className="grid gap-3"><div role="radiogroup" aria-label={t(what)} className="grid grid-cols-3 rounded-lg bg-sunken p-1">{(['typed', 'drawn', 'uploaded'] as const).map((m) => <label key={m} data-item={m} className={cn('grid h-10 cursor-pointer place-items-center rounded-md text-sm font-medium has-focus-visible:outline-2 has-focus-visible:outline-accent', how === m ? 'bg-surface shadow-1' : 'text-ink-2')}><input data-action="sign.signature-pad.how" type="radio" name={`how-${what}`} className="sr-only" checked={how === m} onChange={() => { setHow(m); onChange(null) }} />{t(m === 'typed' ? 'sig_type' : m === 'drawn' ? 'sig_draw' : 'sig_upload')}</label>)}</div>
    {how === 'typed' ? <><FormField label={t(what === 'signature' ? 'sig_type_label' : 'sig_type_initials')}>{(p) => <Input data-action="sign.signature-pad.value" {...p} className="h-11 text-base" autoComplete="off" maxLength={200} value={text} onChange={(e) => type(e.target.value)} />}</FormField>{text.trim() && <p aria-hidden className="signature truncate rounded-md border border-line bg-white px-3 py-2 text-2xl text-[#111c5c]">{text}</p>}</> : how === 'drawn' ? <Draw onChange={onChange} /> : <Upload value={value} onChange={onChange} />}
    {error && <p role="alert" className="text-sm text-danger">{error}</p>}</div>
}
