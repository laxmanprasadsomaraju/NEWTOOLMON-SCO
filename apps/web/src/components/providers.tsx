'use client'
import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { ThemeProvider, useTheme } from 'next-themes'
import { usePage } from '@/lib/page'
import { fillClipboard } from '@/lib/clipboard'
import { Tooltip } from 'radix-ui'
import { useEffect, useState, type ReactNode } from 'react'
import { Toaster, toast } from 'sonner'
import { ApiError } from '@/lib/api'

function Toasts() { const { resolvedTheme } = useTheme(); return <Toaster theme={resolvedTheme === 'dark' ? 'dark' : 'light'} position="bottom-center" toastOptions={{ style: { fontFamily: 'inherit' } }} /> }
fillClipboard()
/** Which page this is, where an agent can read it. */
function PageName() { const page = usePage(); useEffect(() => { document.body.dataset.page = page }, [page]); return null }
export function Providers({ children, nonce }: { children: ReactNode; nonce?: string }) {
  const [client] = useState(() => new QueryClient({
    queryCache: new QueryCache({ onError: (e) => { if (e instanceof ApiError && e.status === 401 && !/^\/(login|signup|invite|reset|forgot|f|s|sign|room|book|booking|agreement-form|verify|privacy)(\/|$)/.test(location.pathname)) location.assign(`/login?next=${encodeURIComponent(location.pathname + location.search)}`) } }),
    // Forms that show errors inline set meta.quiet; everything else gets a toast so no failure is silent.
    mutationCache: new MutationCache({ onError: (e, _v, _c, m) => { if (e instanceof ApiError && e.code === 'sso_required' && e.field && location.pathname !== '/login') return location.assign(`/login?org=${encodeURIComponent(e.field)}`); if (!m.meta?.quiet) toast.error(e instanceof Error ? e.message : 'Something went wrong') } }),
    defaultOptions: { queries: { staleTime: 20_000, retry: (n, e) => !(e instanceof ApiError && e.status < 500) && n < 2, refetchOnWindowFocus: false } },
  }))
  return <ThemeProvider nonce={nonce} attribute="class" disableTransitionOnChange><QueryClientProvider client={client}><PageName /><Tooltip.Provider delayDuration={350}>{children}</Tooltip.Provider><Toasts /></QueryClientProvider></ThemeProvider>
}
