import { Suspense, type ReactNode } from 'react'
import { Shell } from '@/components/shell'
import { Spinner } from '@/components/ui'
export default function Layout({ children }: { children: ReactNode }) { return <Suspense fallback={<div className="grid h-dvh place-items-center"><Spinner /></div>}><Shell>{children}</Shell></Suspense> }
