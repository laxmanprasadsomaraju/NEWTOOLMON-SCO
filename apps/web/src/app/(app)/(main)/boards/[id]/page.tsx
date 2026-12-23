import { Suspense } from 'react'
import { BoardPage } from '@/components/boards/board-page'
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <Suspense><BoardPage key={id} id={id} /></Suspense> }
