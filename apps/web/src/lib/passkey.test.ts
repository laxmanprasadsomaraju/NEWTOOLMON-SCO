import { expect, it } from 'vitest'
import { toBytes, toText } from './passkey'
it('bytes survive the trip as url-safe text', () => { const b = Uint8Array.from({ length: 256 }, (_, i) => i); const t = toText(b.buffer)!; expect(t).not.toMatch(/[+/=]/); expect([...toBytes(t)]).toEqual([...b]); expect(toText(null)).toBeUndefined() })
