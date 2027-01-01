import { createConnection } from 'node:net'

/** Asks the ClamAV server of `VIRUS_SCANNER` about a file, the way the engine does in `scan.rs`. Null: nothing found, or no scanner set. Throws when it can't say. */
export function virusIn(data: Uint8Array, at = process.env.VIRUS_SCANNER): Promise<string | null> {
  if (!at) return Promise.resolve(null)
  const cut = at.lastIndexOf(':'), host = at.slice(0, cut), port = Number(at.slice(cut + 1))
  return new Promise((done, fail) => {
    const s = createConnection({ host, port }), size = Buffer.alloc(4); let said = ''
    size.writeUInt32BE(data.length); s.setTimeout(120_000, () => s.destroy(new Error('no answer')))
    s.on('connect', () => { s.write('zINSTREAM\0'); if (data.length) { s.write(size); s.write(data) } s.write(Buffer.alloc(4)) })
    s.on('data', (b) => { said += b.toString() }); s.on('error', fail)
    s.on('close', () => { const t = said.replace(/[\0\n]+$/, '').replace(/^stream: /, ''); if (t === 'OK') done(null); else if (t.endsWith(' FOUND')) done(t.slice(0, -6)); else fail(new Error(`The scanner said “${t}”`)) })
  })
}
