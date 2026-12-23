/** Where to go after sign-in. Only paths on this site: `//host` and `/\host` would leave it. */
export const safeNext = (next: string | null | undefined, fallback = '/home') => (next && /^\/(?![/\\])/.test(next) && !/[\x00-\x1f]/.test(next) && !/^\/(login|signup)(\/|\?|$)/.test(next) ? next : fallback)
