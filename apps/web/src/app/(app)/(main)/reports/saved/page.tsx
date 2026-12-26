import type { Metadata } from 'next'
import { NewReport } from '@/components/reports/builder'
export const metadata: Metadata = { title: 'New report' }
export default function Page() { return <NewReport /> }
