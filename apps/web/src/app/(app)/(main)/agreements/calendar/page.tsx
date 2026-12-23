import type { Metadata } from 'next'
import { Suspense } from 'react'
import { CalendarPage } from '@/components/agreements/calendar-page'
export const metadata: Metadata = { title: 'Contract calendar' }
export default function Page() { return <Suspense><CalendarPage /></Suspense> }
