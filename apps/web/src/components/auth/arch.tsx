/** The keystone arch: every part of the business leans on the same stone. Geometry is computed so the stones always fit. */
const STONES = ['Contacts', 'Deals', 'Quotes', 'Projects', '', 'Tasks', 'Time', 'Invoices', 'Reports']
export function Arch({ className }: { className?: string }) {
  const n = STONES.length, R = 190, r = 122, cx = 210, cy = 214, gap = 0.012
  const pt = (rad: number, a: number) => `${(cx - Math.cos(a) * rad).toFixed(2)},${(cy - Math.sin(a) * rad).toFixed(2)}`
  return <svg viewBox="0 0 420 330" className={className} role="img" aria-label="An arch of stones held by its keystone">
    {STONES.map((s, i) => { const a = (Math.PI * i) / n + gap, b = (Math.PI * (i + 1)) / n - gap, m = (a + b) / 2, key = !s, up = key ? 16 : 0, deg = (m * 180) / Math.PI - 90
      return <g key={i}><path d={`M${pt(r - up / 2, a)} L${pt(R + up, a)} A${R + up} ${R + up} 0 0 1 ${pt(R + up, b)} L${pt(r - up / 2, b)} A${r} ${r} 0 0 0 ${pt(r - up / 2, a)}Z`} fill={key ? 'var(--signal)' : 'var(--rail-active)'} stroke={key ? 'none' : '#ffffff24'} />{s && <text x={cx - Math.cos(m) * ((R + r) / 2)} y={cy - Math.sin(m) * ((R + r) / 2)} transform={`rotate(${deg} ${cx - Math.cos(m) * ((R + r) / 2)} ${cy - Math.sin(m) * ((R + r) / 2)})`} textAnchor="middle" dominantBaseline="central" fontSize="11.5" fontWeight="550" fill="var(--rail-ink-2)">{s}</text>}</g> })}
    {[cx - R, cx + r].map((x) => [0, 1].map((k) => <rect key={`${x}${k}`} x={x + 1} y={cy + 4 + k * 52} width={R - r - 2} height={48} rx={1.5} fill="var(--rail-active)" stroke="#ffffff24" />))}
    <line x1={0} x2={420} y1={cy + 109} y2={cy + 109} stroke="#ffffff30" />
  </svg>
}
