import type { Metadata } from 'next'
import { GalleryPreview } from '@/components/dashboards/gallery'
export const metadata: Metadata = { title: 'Ready-made dashboard' }
export default async function Page({ params }: { params: Promise<{ key: string }> }) { return <GalleryPreview id={(await params).key} /> }
