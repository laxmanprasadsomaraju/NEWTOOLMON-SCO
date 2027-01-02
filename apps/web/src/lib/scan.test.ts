import { createServer, type AddressInfo, type Server } from 'node:net'
import { afterEach, expect, test } from 'vitest'
import { virusIn } from './scan'

let s: Server | undefined
afterEach(() => { s?.close() })
/** Reads the pieces back, then answers. */
const scanner = (say: (b: string) => string) => new Promise<string>((ready) => {
  s = createServer((c) => { let b = Buffer.alloc(0); c.on('data', (d: Buffer) => { b = Buffer.concat([b, d]); let at = 10, all = ''; while (b.length >= at + 4) { const n = b.readUInt32BE(at); if (!n) { c.end(say(all)); return } all += b.subarray(at + 4, at + 4 + n); at += 4 + n } }) }).listen(0, '127.0.0.1', () => ready(`127.0.0.1:${(s!.address() as AddressInfo).port}`))
})
test('says what the scanner says', async () => {
  const at = await scanner((b) => (b.includes('bad') ? 'stream: Test.Bad FOUND\0' : b === 'odd' ? 'INSTREAM size limit exceeded. ERROR\0' : 'stream: OK\0')), ask = (t: string) => virusIn(new TextEncoder().encode(t), at)
  expect(await ask('fine')).toBeNull(); expect(await ask('very bad')).toBe('Test.Bad'); await expect(ask('odd')).rejects.toThrow(/limit/)
})
test('no scanner set is no check, one that is gone is an error', async () => { expect(await virusIn(new Uint8Array(1), '')).toBeNull(); await expect(virusIn(new Uint8Array(1), '127.0.0.1:1')).rejects.toThrow() })
