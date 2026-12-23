'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useCan } from '@/lib/data'
import { RecordTable } from '@/components/records'
import { UserAvatar, Button, PageFrame } from '@/components/ui'
import { useNewDoc } from '@/components/docs/new-doc'
import { ago } from '@/lib/format'
export function CanvasList() {
  const router = useRouter(), can = useCan()('work', true), make = useNewDoc()
  return <PageFrame title="Canvases" actions={can && <Button data-action="canvas.list.new-canvas" variant="primary" icon={Plus} loading={make.pending} onClick={() => make.create({ kind: 'canvas', title: 'Untitled canvas' })}>New canvas</Button>}><RecordTable resource="docs" canCreate={false} filter={{ field: 'kind', op: 'eq', value: 'canvas' }} sort="-updated_at" onOpen={(r) => router.push(`/canvas/${r.id}`)} columns={['title', { key: 'created_by', label: 'Made by', render: (r) => <UserAvatar id={r.created_by} size={20} withName /> }, { key: 'updated_at', label: 'Last changed', render: (r) => ago(r.updated_at) }, 'visibility']} empty={{ title: 'No canvases yet', body: 'Sketch a process, plan a workshop or map an idea together.' }} /></PageFrame>
}
