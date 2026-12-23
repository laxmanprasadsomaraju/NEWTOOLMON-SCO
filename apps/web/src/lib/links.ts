/** Where a record of a given type opens. Types without their own page return null. */
export function urlFor(type: string, id: string): string | null {
  switch (type) {
    case 'company': return `/companies/${id}`; case 'contact': return `/contacts?contact=${id}`; case 'deal': return `/deals?deal=${id}`; case 'project': return `/projects/${id}`; case 'document': return `/documents/${id}`
    case 'item': return `/items/${id}`; case 'board': return `/boards/${id}`; case 'doc': return `/docs/${id}`; case 'dashboard': return `/dashboards/${id}`; case 'retainer': return `/retainers?retainer=${id}`; case 'agreement': return `/agreements/${id}`
    default: return null
  }
}
/** Endpoints return either a bare array or {data}; accept both. */
export const listOf = <T>(r: T[] | { data?: T[] } | null | undefined): T[] => (Array.isArray(r) ? r : r?.data ?? [])
