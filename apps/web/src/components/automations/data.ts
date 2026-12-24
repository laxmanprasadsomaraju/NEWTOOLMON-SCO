'use client'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import type { Automation } from '@/lib/automation'
import type { FlowCatalog } from '@/lib/workflow'
import { useRows } from '@/lib/rows'
export const useCatalog = () => useQuery({ queryKey: ['automations', 'catalog'], queryFn: () => api.get<FlowCatalog>('/automations/catalog'), staleTime: Infinity })
export const useAutomations = (boardId?: string | null) => useRows<Automation>(['automations', 'list', boardId ?? 'all'], `/automations${boardId ? `?board_id=${boardId}` : ''}`)
export const GROUP_ICONS: Record<string, string> = { Items: 'square-check', Columns: 'columns-3', Subitems: 'list-tree', Dependencies: 'git-branch', Dates: 'calendar-clock', Collaboration: 'message-square', Communication: 'send', Time: 'timer', Business: 'briefcase', Integrations: 'plug', People: 'users', Flow: 'git-fork' }
