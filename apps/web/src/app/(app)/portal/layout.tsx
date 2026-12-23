import type { Metadata } from 'next'
import type { ReactNode } from 'react'
import { PortalFrame } from '@/components/portal/pages'
export const metadata: Metadata = { title: 'Your projects' }
export default function Layout({ children }: { children: ReactNode }) { return <PortalFrame>{children}</PortalFrame> }
