import { ApiError } from './api'
export type SaveState = 'saved' | 'dirty' | 'saving' | 'conflict' | 'error'
/**
 * Saves edits one request at a time against the version they were made on.
 * A 409 stops everything until the person chooses, so nobody's words are overwritten silently.
 */
export class Autosaver<T extends object> {
  private pending: Partial<T> | null = null; private timer?: ReturnType<typeof setTimeout>; private busy: Promise<void> | null = null; state: SaveState = 'saved'; message = ''
  constructor(public version: number, private send: (patch: Partial<T>, version: number) => Promise<{ version: number }>, private onState: (s: SaveState, message: string) => void, private delay = 900) {}
  get dirty() { return this.pending !== null || this.busy !== null }
  private set(s: SaveState, message = '') { this.state = s; this.message = message; this.onState(s, message) }
  change(patch: Partial<T>) {
    this.pending = { ...this.pending, ...patch }; if (this.state === 'conflict') return
    if (!this.busy) this.set('dirty'); clearTimeout(this.timer); this.timer = setTimeout(() => void this.flush(), this.delay)
  }
  async flush(): Promise<void> {
    clearTimeout(this.timer); if (this.busy) { await this.busy; if (this.state === 'dirty' || this.state === 'error') return this.flush(); return }
    const body = this.pending; if (!body || this.state === 'conflict') return
    this.pending = null; this.set('saving')
    this.busy = this.send(body, this.version).then((r) => { this.version = r.version; this.busy = null; this.set(this.pending ? 'dirty' : 'saved') }, (e: unknown) => {
      this.busy = null; this.pending = { ...body, ...this.pending } // newer edits win over the ones that failed
      if (e instanceof ApiError && e.status === 409) return this.set('conflict')
      this.set('error', e instanceof Error ? e.message : 'Not saved')
      // Retry on its own only when waiting can help.
      if (!(e instanceof ApiError) || e.status === 0 || e.status >= 500) this.timer = setTimeout(() => void this.flush(), 8000)
    })
    await this.busy; if (this.pending && (this.state as SaveState) === 'dirty') this.timer = setTimeout(() => void this.flush(), this.delay)
  }
  /** Save my edits over the version that is on the server now. */
  async keepMine(latest: number) { this.version = latest; this.set('dirty'); await this.flush() }
  /** Drop my edits and continue from the server's version. */
  takeTheirs(latest: number) { this.pending = null; clearTimeout(this.timer); this.version = latest; this.set('saved') }
  stop() { clearTimeout(this.timer) }
}
