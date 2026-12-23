'use client'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import type { Summary } from './types'
export const useSummary = (on = true) => useQuery({ queryKey: ['agreements', 'summary'], queryFn: () => api.get<Summary>('/agreements/summary'), enabled: on })
