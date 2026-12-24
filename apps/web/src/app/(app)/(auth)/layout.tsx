import { connection } from 'next/server'
import type { CSSProperties, ReactNode } from 'react'
import { Arch } from '@/components/auth/arch'
import { brandVars } from '@/lib/brand'
import { getBrand } from '@/payload/content'

export default async function AuthLayout({ children }: { children: ReactNode }) {
  await connection(); const brand = await getBrand()
  return <div className="grid min-h-dvh lg:grid-cols-[minmax(0,1fr)_minmax(0,44%)]" style={brandVars(brand.accent) as CSSProperties}>
    <main id="main" className="flex flex-col px-5 py-6 sm:px-10">
      <div className="flex items-center gap-2.5 font-semibold"><img src={brand.logo ?? '/icon.svg'} alt="" className="h-7 max-w-36 object-contain" /*eslint-disable-line @next/next/no-img-element*/ />{brand.name}</div>
      <div className="mx-auto flex w-full max-w-sm flex-1 flex-col justify-center py-10">{children}</div>
    </main>
    <aside className="on-black hidden flex-col justify-end gap-10 bg-rail p-12 text-rail-ink lg:flex"><Arch className="mx-auto w-full max-w-lg" /><p className="max-w-md text-2xl leading-tight font-semibold text-balance">{brand.tagline ?? 'The work and the business around it, holding each other up.'}</p></aside>
  </div>
}
