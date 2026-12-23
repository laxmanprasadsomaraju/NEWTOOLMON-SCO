import { expect, it } from 'vitest'
import { embedFor, ownFile } from './embeds'
it('shows known players from their privacy-friendly address', () => {
  for (const u of ['https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3', 'https://youtu.be/dQw4w9WgXcQ', 'https://m.youtube.com/shorts/dQw4w9WgXcQ']) expect(embedFor(u)?.src).toBe('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ')
  expect(embedFor('https://vimeo.com/76979871')?.src).toBe('https://player.vimeo.com/video/76979871?dnt=1'); expect(embedFor('https://docs.google.com/spreadsheets/d/1AbCdEf/edit#gid=0')?.src).toBe('https://docs.google.com/spreadsheets/d/1AbCdEf/preview')
  expect(embedFor('https://x.test/a/photo.PNG?w=2')).toMatchObject({ kind: 'image', from: 'x.test' })
})
it('leaves everything else a link', () => { for (const u of ['javascript:alert(1)', 'http://youtube.com/watch?v=dQw4w9WgXcQ', 'https://youtube.com.evil.test/watch?v=dQw4w9WgXcQ', 'https://youtube.com/watch?v="><script>', 'https://user:pw@x.test/a.png', 'https://x.test/page', 'nonsense']) expect(embedFor(u)).toBeNull() })
it('recognises files uploaded here', () => { const id = '0b7c1f3e-6a51-4a55-9a53-0d3f7b2f1c11'; expect(ownFile(`/api/v1/files/${id}/content`, 'plan.pdf')).toEqual({ id, name: 'plan.pdf', mime: 'application/pdf' }); expect(ownFile(`https://evil.test/api/v1/files/${id}/content`, 'a.png')).toBeNull(); expect(ownFile(`/api/v1/files/${id}/content`, 'notes.xlsx')).toBeNull() })
