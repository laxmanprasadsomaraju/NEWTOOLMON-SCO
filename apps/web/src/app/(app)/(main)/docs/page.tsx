import type { Metadata } from 'next'
import { DocsStart } from '@/components/docs/start'
export const metadata: Metadata = { title: 'Docs' }
export default function Page() { return <DocsStart /> }
