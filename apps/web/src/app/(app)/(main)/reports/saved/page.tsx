import type { Metadata } from 'next'
import { SavedReports } from '@/components/reports/saved-list'
export const metadata: Metadata = { title: 'Saved reports' }
export default function Page() { return <SavedReports /> }
