/** Makes a picture of part of the page, in the colours it has on screen. Nothing leaves the browser. */
import { fileName } from './csv'
export async function savePng(el: HTMLElement, title: string) {
  const { width, height } = el.getBoundingClientRect(), pad = 20, head = 34, copy = el.cloneNode(true) as HTMLElement
  // A picture knows no stylesheets, so what they decided is written onto every part.
  const from = [el, ...el.querySelectorAll<HTMLElement>('*')], to = [copy, ...copy.querySelectorAll<HTMLElement>('*')]
  from.forEach((a, i) => { const s = getComputedStyle(a), b = to[i]!; let css = ''; for (const p of s) css += `${p}:${s.getPropertyValue(p)};`; b.setAttribute('style', css); b.removeAttribute('class') }); for (const x of copy.querySelectorAll('.sr-only, iframe, img')) x.remove()
  copy.style.width = `${width}px`; copy.style.height = `${height}px`; copy.setAttribute('xmlns', 'http://www.w3.org/1999/xhtml')
  const root = getComputedStyle(document.body), paper = getComputedStyle(el.closest('.card') ?? document.body).backgroundColor, w = Math.ceil(width) + pad * 2, h = Math.ceil(height) + pad * 2 + head, text = document.createElement('div'); text.textContent = title
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><foreignObject x="${pad}" y="${pad + head}" width="${Math.ceil(width)}" height="${Math.ceil(height)}">${new XMLSerializer().serializeToString(copy)}</foreignObject></svg>`
  const img = new Image(); await new Promise((ok, no) => { img.onload = ok; img.onerror = no; img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}` })
  const c = Object.assign(document.createElement('canvas'), { width: w * 2, height: h * 2 }), g = c.getContext('2d')!; g.scale(2, 2); g.fillStyle = paper; g.fillRect(0, 0, w, h); g.fillStyle = root.color; g.font = `600 16px ${root.fontFamily}`; g.fillText(title, pad, pad + 16, w - pad * 2); g.drawImage(img, 0, 0)
  const blob = await new Promise<Blob>((ok, no) => c.toBlob((b) => (b ? ok(b) : no(new Error('empty'))), 'image/png')), url = URL.createObjectURL(blob); Object.assign(document.createElement('a'), { href: url, download: `${fileName(title)}.png` }).click(); setTimeout(() => URL.revokeObjectURL(url), 1000)
}
