/** Web Mercator, in the 256-pixel tile scheme public raster servers use. */
export type LngLat = { lat: number; lng: number }
export const TILE = 256
const clampLat = (l: number) => Math.max(-85.0511, Math.min(85.0511, l))
export function project(p: LngLat, z: number) { const s = TILE * 2 ** z, r = (clampLat(p.lat) * Math.PI) / 180; return { x: ((p.lng + 180) / 360) * s, y: ((1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2) * s } }
export function unproject(x: number, y: number, z: number): LngLat { const s = TILE * 2 ** z, n = Math.PI * (1 - (2 * y) / s); return { lng: ((((x / s) * 360) % 360) + 360) % 360 - 180, lat: (Math.atan(Math.sinh(n)) * 180) / Math.PI } }
/** Centre and largest whole zoom that shows every point. */
export function fit(points: LngLat[], w: number, h: number, pad = 60): { center: LngLat; zoom: number } {
  if (!points.length) return { center: { lat: 25, lng: 10 }, zoom: 2 }
  const lats = points.map((p) => p.lat), lngs = points.map((p) => p.lng), a = { lat: Math.max(...lats), lng: Math.min(...lngs) }, b = { lat: Math.min(...lats), lng: Math.max(...lngs) }
  let z = 14; for (; z > 2; z--) { const p = project(a, z), q = project(b, z); if (q.x - p.x <= Math.max(1, w - pad * 2) && q.y - p.y <= Math.max(1, h - pad * 2)) break }
  const p = project(a, z), q = project(b, z); return { center: unproject((p.x + q.x) / 2, (p.y + q.y) / 2, z), zoom: z }
}
export function tilesFor(center: LngLat, z: number, w: number, h: number) {
  const c = project(center, z), n = 2 ** z, out: { key: string; x: number; y: number; url: string }[] = [], left = c.x - w / 2, top = c.y - h / 2
  for (let ty = Math.floor(top / TILE); ty * TILE < top + h; ty++) for (let tx = Math.floor(left / TILE); tx * TILE < left + w; tx++) if (ty >= 0 && ty < n) out.push({ key: `${z}/${tx}/${ty}`, x: tx * TILE - left, y: ty * TILE - top, url: `https://tile.openstreetmap.org/${z}/${((tx % n) + n) % n}/${ty}.png` })
  return out
}
/** "52.52, 13.405", or a map link containing "@lat,lng". */
export function parseLatLng(s: string): LngLat | null { const m = s.match(/@(-?\d{1,2}\.\d+),(-?\d{1,3}\.\d+)/) ?? s.match(/^\s*(-?\d{1,2}(?:\.\d+)?)\s*[,; ]\s*(-?\d{1,3}(?:\.\d+)?)\s*$/); if (!m) return null; const lat = +m[1]!, lng = +m[2]!; return Math.abs(lat) <= 90 && Math.abs(lng) <= 180 ? { lat, lng } : null }
