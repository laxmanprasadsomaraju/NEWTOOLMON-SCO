import type { Metadata } from 'next'
import { Suspense } from 'react'
import { MyWeekPage } from '@/components/time/my-week-page'
export const metadata: Metadata = { title: 'My week' }
export default function Page() { return <Suspense><MyWeekPage /></Suspense> }
