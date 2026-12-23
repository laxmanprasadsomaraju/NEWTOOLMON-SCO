import type { Metadata } from 'next'
import { Suspense } from 'react'
import { TemplatesPage } from '@/components/agreements/templates-page'
export const metadata: Metadata = { title: 'Agreement templates' }
export default function Page() { return <Suspense><TemplatesPage /></Suspense> }
