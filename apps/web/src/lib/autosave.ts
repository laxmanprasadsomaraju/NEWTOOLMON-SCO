import { ApiError } from './api'
export type SaveState = 'saved' | 'dirty' | 'saving' | 'conflict' | 'error'
/**
 * Saves edits one request at a time against the version they were made on.
 * A 409 stops everything until the person chooses, so nobody's words are overwritten silently.
 */
export class Autosaver<T extends object> {
  pending: Partial<T> | null = null; /** Others are reading along: don't wait for a pause to save. */ live = false
  /** Asked when somebody else saved first: the same edits on top of theirs, or null when that can't be done. */
  onStale?: () => Promise<{ version: number; patch: Partial<T> | null } | null>
  private since = 0; private timer?: ReturnType<typeof setTimeout>; private busy: Promise<void> | null = null; state: SaveState = 'saved'; message = ''
  constructor(public version: number, private send: (patch: Partial<T>, version: number) => Promise<{ version: number }>, private onState: (s: SaveState, message: string) => void, private delay = 900) {}
  get saving() { return this.busy !== null }
  get dirty() { return this.pending !== null || this.busy !== null }
  private set(s: SaveState, message = '') { this.state = s; this.message = message; this.onState(s, message) }
  private plan() { clearTimeout(this.timer); this.since ||= Date.now(); this.timer = setTimeout(() => void this.flush(), this.live ? Math.max(0, Math.min(this.delay / 2, this.since + this.delay - Date.now())) : this.delay) }
  /** Go on from what others saved, with what is left of my edits. */
  rebase(version: number, patch: Partial<T> | null) { this.version = version; this.pending = patch; if (patch) { this.set('dirty'); this.plan() } else { clearTimeout(this.timer); this.since = 0; this.set('saved') } }
  change(patch: Partial<T>) {
    this.pending = { ...this.pending, ...patch }; if (this.state === 'conflict') return
    if (!this.busy) this.set('dirty'); this.plan()
  }
  async flush(): Promise<void> {
    clearTimeout(this.timer); if (this.busy) { await this.busy; if (this.state === 'dirty' || this.state === 'error') return this.flush(); return }
    const body = this.pending; if (!body || this.state === 'conflict') return
    this.pending = null; this.since = 0; this.set('saving')
    this.busy = this.send(body, this.version).then((r) => { this.version = r.version; this.busy = null; this.set(this.pending ? 'dirty' : 'saved') }, (e: unknown) => {
      this.busy = null; this.pending = { ...body, ...this.pending } // newer edits win over the ones that failed
      if (e instanceof ApiError && e.status === 409) return this.stale()
      this.set('error', e instanceof Error ? e.message : 'Not saved')
      // Retry on its own only when waiting can help.
      if (!(e instanceof ApiError) || e.status === 0 || e.status >= 500) this.timer = setTimeout(() => void this.flush(), 8000)
    })
    await this.busy; if (this.pending && (this.state as SaveState) === 'dirty') this.plan()
  }
  private stale(): Promise<void> | void {
    if (!this.onStale) return this.set('conflict')
    this.busy = this.onStale().then((r) => { this.busy = null; if (!r) return this.set('conflict'); this.rebase(r.version, r.patch) }, (e: unknown) => { this.busy = null; this.set('error', e instanceof Error ? e.message : 'Not saved'); this.timer = setTimeout(() => void this.flush(), 8000) })
    return this.busy
  }
  /** Save my edits over the version that is on the server now. */
  async keepMine(latest: number) { this.version = latest; this.set('dirty'); await this.flush() }
  /** Drop my edits and continue from the server's version. */
  takeTheirs(latest: number) { this.pending = null; clearTimeout(this.timer); this.version = latest; this.set('saved') }
  stop() { clearTimeout(this.timer) }
}
