import { ItemPage } from '@/components/boards/item-page'
export default async function Page({ params }: { params: Promise<{ id: string }> }) { const { id } = await params; return <ItemPage key={id} id={id} /> }
