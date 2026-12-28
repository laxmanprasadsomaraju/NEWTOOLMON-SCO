import type { Resource } from './data'
const PAGES: Record<string, (id: string) => string> = {
  item: (id) => `/items/${id}`, board: (id) => `/boards/${id}`, company: (id) => `/companies/${id}`, project: (id) => `/projects/${id}`, document: (id) => `/documents/${id}`,
  deal: (id) => `/deals?deal=${id}`, contact: (id) => `/contacts?contact=${id}`, retainer: (id) => `/retainers?retainer=${id}`, doc: (id) => `/docs/${id}`, dashboard: (id) => `/dashboards/${id}`, goal: (id) => `/goals?goal=${id}`, room: (id) => `/rooms/${id}`, agreement: (id) => `/agreements/${id}`, agreement_template: (id) => `/agreements/templates/${id}`, onboarding_plan: (id) => `/onboarding/plans/${id}`, onboarding_journey: (id) => `/onboarding/journeys/${id}`, onboarding_step: (id) => `/onboarding/steps/${id}`,
}
const SPECIAL: Record<string, string> = { item: 'items', board: 'boards', user: 'users', file: 'files' }
/** Accepts a singular type (`company`) or a resource key (`companies`). */
export const resourceOf = (type: string, resources: Resource[] = []) => resources.find((r) => r.singular === type || r.key === type)
export const singularOf = (type: string, resources: Resource[] = []) => resourceOf(type, resources)?.singular ?? Object.keys(SPECIAL).find((k) => SPECIAL[k] === type) ?? type
/** Where a record opens. Anything without its own page has one in the record browser. */
export function recordUrl(type: string, id: string, resources: Resource[] = []): string | null {
  const own = PAGES[singularOf(type, resources)]; if (own) return own(id)
  const r = resourceOf(type, resources); return r ? `/r/${r.key}/${id}` : null
}
const LISTS: Record<string, string> = { deals: 'deal', contacts: 'contact', retainers: 'retainer', goals: 'goal', invoices: 'document', quotes: 'document', purchasing: 'document', tasks: 'item' }
/** `/deals/<id>`, as people and agents guess it, opens the record; null for what is no address at all. */
export const lostAddress = ([list = '', id = '', ...rest]: string[]) => !rest.length && LISTS[list] && /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(id) ? recordUrl(LISTS[list], id) : null
