import type { Metadata } from 'next'
import { CanvasList } from '@/components/canvas/list'
export const metadata: Metadata = { title: 'Canvases' }
export default function Page() { return <CanvasList /> }
