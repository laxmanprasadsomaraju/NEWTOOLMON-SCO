import type { Metadata } from 'next'
import { BrowseAll } from '@/components/browse'
export const metadata: Metadata = { title: 'All records' }
export default function Page() { return <BrowseAll /> }
