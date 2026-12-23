import { useParams, usePathname } from 'next/navigation'
/** The page as its pattern, `/projects/[id]`, for `data-page`. */
export const pattern = (path: string, params: Record<string, string | string[] | undefined> | null) => path.split('/').map((s) => { const k = Object.entries(params ?? {}).find(([, v]) => v === s); return k ? `[${k[0]}]` : s }).join('/')
export const usePage = () => pattern(usePathname() ?? '', useParams())
