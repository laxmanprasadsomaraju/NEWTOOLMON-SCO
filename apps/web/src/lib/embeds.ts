/** Which web addresses can be shown in place, and how. Everything else stays a link. */
export type Embed = { kind: 'image' | 'video' | 'audio' | 'frame'; src: string; from: string; tall?: boolean }
const id = (s: string | null | undefined) => (s && /^[\w-]{4,64}$/.test(s) ? s : null)
export function embedFor(address: string): Embed | null {
  let u: URL; try { u = new URL(address) } catch { return null }
  if (u.protocol !== 'https:' || u.username || u.password) return null
  const host = u.hostname.replace(/^(www|m)\./, ''), p = u.pathname.split('/').filter(Boolean), frame = (src: string, from: string, tall = false): Embed => ({ kind: 'frame', src, from, tall })
  if (host === 'youtube.com' || host === 'youtu.be' || host === 'youtube-nocookie.com') { const v = id(host === 'youtu.be' ? p[0] : ['shorts', 'embed', 'live'].includes(p[0] ?? '') ? p[1] : u.searchParams.get('v')); return v ? frame(`https://www.youtube-nocookie.com/embed/${v}`, 'YouTube') : null }
  if (host === 'vimeo.com' && /^\d+$/.test(p[0] ?? '')) return frame(`https://player.vimeo.com/video/${p[0]}?dnt=1`, 'Vimeo')
  if (host === 'loom.com' && p[0] === 'share' && id(p[1])) return frame(`https://www.loom.com/embed/${p[1]}`, 'Loom')
  if (host === 'figma.com' && ['file', 'design', 'proto', 'board', 'slides'].includes(p[0] ?? '')) return frame(`https://www.figma.com/embed?embed_host=share&url=${encodeURIComponent(u.href)}`, 'Figma', true)
  if (host === 'docs.google.com' && ['document', 'spreadsheets', 'presentation'].includes(p[0] ?? '') && p[1] === 'd' && id(p[2]) && p[2] !== 'e') return frame(`https://docs.google.com/${p[0]}/d/${p[2]}/preview`, 'Google Docs', true)
  if (host === 'drive.google.com' && p[0] === 'file' && p[1] === 'd' && id(p[2])) return frame(`https://drive.google.com/file/d/${p[2]}/preview`, 'Google Drive', true)
  if (host === 'miro.com' && p[0] === 'app' && p[1] === 'board' && /^[\w=-]+$/.test(p[2] ?? '')) return frame(`https://miro.com/app/live-embed/${p[2]}/`, 'Miro', true)
  const ext = /\.([a-z0-9]+)$/i.exec(u.pathname)?.[1]?.toLowerCase() ?? '', file = (kind: Embed['kind']): Embed => ({ kind, src: u.href, from: host })
  return ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif'].includes(ext) ? file('image') : ['mp4', 'webm'].includes(ext) ? file('video') : ['mp3', 'ogg', 'wav', 'weba', 'm4a'].includes(ext) ? file('audio') : null
}
/** A file uploaded here, from the address our own editor puts in the text. */
export function ownFile(href: string, name: string): { id: string; name: string; mime: string } | null {
  const m = /^\/api\/v1\/files\/([0-9a-f-]{36})\/content/.exec(href); if (!m) return null
  const ext = name.split('.').pop()?.toLowerCase() ?? '', mime = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', avif: 'image/avif', mp4: 'video/mp4', webm: 'video/webm', mp3: 'audio/mpeg', ogg: 'audio/ogg', wav: 'audio/wav', weba: 'audio/webm', m4a: 'audio/m4a', pdf: 'application/pdf' }[ext]
  return mime ? { id: m[1]!, name, mime } : null
}
