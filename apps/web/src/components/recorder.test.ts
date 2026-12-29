import { expect, it } from 'vitest'
import { ownFile } from '@/lib/embeds'
import { clock, nameOf } from './recorder'

it('names recordings so that they play where they are mentioned', () => {
  const d = new Date(2026, 0, 5, 9, 7), of = (n: string) => ownFile('/api/v1/files/0b1c2d3e-0000-4000-8000-000000000001/content', n)
  expect(nameOf('voice', d, 'weba')).toBe('Voice note 2026-01-05 09.07.weba'); expect(clock(65)).toBe('1:05')
  expect([of(nameOf('voice', d, 'weba')), of(nameOf('voice', d, 'm4a')), of(nameOf('screen', d, 'webm')), of(nameOf('screen', d, 'mp4'))].map((f) => f && f.mime.split('/')[0])).toEqual(['audio', 'audio', 'video', 'video'])
})
