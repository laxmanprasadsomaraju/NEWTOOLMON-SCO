'use client'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { api, type Page, type Row } from '@/lib/api'
import { useList } from '@/lib/data'

export function usePipelines() {
  const p = useList('pipelines', { limit: 100 }), s = useList('deal_stages', { limit: 1000, sort: 'position' })
  return { pipelines: p.data?.data ?? [], stages: s.data?.data ?? [], loading: p.isPending || s.isPending, error: p.error ?? s.error, refetch: () => { void p.refetch(); void s.refetch() } }
}
/** Updates a deal at once in every cached list, and puts it back if the server refuses. */
export function useMoveDeal() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ id, ...b }: Partial<Row> & { id: string }) => api.patch<Row>(`/r/deals/${id}`, b),
    onMutate: async (v) => {
      await qc.cancelQueries({ queryKey: ['deals'] }); const before = qc.getQueriesData<Page>({ queryKey: ['deals', 'list'] })
      qc.setQueriesData<Page>({ queryKey: ['deals', 'list'] }, (old) => old && { ...old, data: old.data.map((d) => (d.id === v.id ? { ...d, ...v } : d)) }); return before
    },
    onError: (_e, _v, before) => before?.forEach(([k, d]) => qc.setQueryData(k, d)),
    onSettled: () => { void qc.invalidateQueries({ queryKey: ['deals'] }) },
  })
}
