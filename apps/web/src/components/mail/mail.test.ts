import { expect, it } from 'vitest'
import { addresses, answerTo, problem, together, type Letter } from './mail'
const l = (id: string, at: string, more: Partial<Letter> = {}): Letter => ({ id, mailbox: 'm', subject: id, from: { name: '', address: 'ada@x.org' }, to: [{ name: '', address: 'me@y.org' }], cc: [], at, snippet: '', attachments: [], sent: false, activity_id: null, ...more })
it('takes addresses however they are separated, each once', () => { expect(addresses(' A@x.org; b@y.org,a@x.org\n c@z.org ')).toEqual(['a@x.org', 'b@y.org', 'c@z.org']); expect(addresses(' ')).toEqual([]) })
it('answers the writer, or the people one wrote to', () => { expect(answerTo(l('1', ''))).toEqual(['ada@x.org']); expect(answerTo(l('1', '', { sent: true }))).toEqual(['me@y.org']) })
it('puts pages into one list, newest first', () => { expect(together([[l('b', '2026-02-01'), l('a', '2026-01-01')], [l('c', '2026-03-01'), l('a', '2026-01-01')], [l('a', '2025-01-01', { mailbox: 'n' })]]).map((x) => x.mailbox + x.id)).toEqual(['mc', 'mb', 'ma', 'na']) })
it('never shows what stands in the address', () => { expect(problem('connected')).toBeNull(); expect(problem('<b>x</b>')).toBe('That didn’t work. Try again.') })
