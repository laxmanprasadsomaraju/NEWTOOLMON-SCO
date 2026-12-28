import { useQuery } from '@tanstack/react-query'
import { api, qs } from '@/lib/api'
import { useAction } from '@/lib/data'

export type Named = { id: string; name: string } | null
export type Coming = { id: string; starts_on: string; cost_rate: number; bill_rate: number; level: string | null } | null
export type Priced = { user_id: string; name: string; employment: 'employee' | 'freelancer'; outside: boolean; department: string | null; level: Named; role: Named; weekly_hours: number; billable_target: number | null; cost: number; cost_source: string | null; own_cost: number | null; price: number; price_source: string | null; own_price: number | null; margin_pct: number | null; since: string | null; next: Coming; projects: { id: string; name: string; member_id: string; price: number; cost: number; role: string | null; level: string | null; starts_on: string | null; ends_on: string | null }[]; gaps: string[] }
export type People = { on: string; currency: string; summary: { people: number; margin_pct: number | null; no_cost: number; no_price: number; below_cost: number; coming: number }; people: Priced[] }
export type Step = { key?: string; label: string; sum: string; amount?: number; value?: number; unit?: 'money' | 'hours'; url?: string }
export type Over = { id: string; starts_on: string | null; until: string | null; cost_rate: number; bill_rate: number; level: Named; note: string | null; change: string | null; by: string | null; state: 'past' | 'now' | 'coming' }
export type One = { user_id: string; name: string; currency: string; today: string; now: Priced | null; over_time: Over[]; salary_kept: boolean }
export type Rule = { source: string; label: string; amount: number; wins: boolean; url?: string; from?: string | null; until?: string | null }
export type Why = { on: string; currency: string; price: number; price_source: string | null; summary: string; rules: Rule[]; steps: Step[]; project_price?: { amount: number; currency: string }; cost?: number; cost_source?: string | null; cost_rules?: Rule[]; margin_pct?: number | null; kept?: { price: number; cost: number; status: string; same: boolean } }
export type Ask = Partial<Record<'user_id' | 'job_role_id' | 'job_level_id' | 'project_id' | 'company_id' | 'work_type_id' | 'on' | 'time_entry_id', string | null>>
/** Everything a new price can show in. */
export const TOUCHED = ['prices', 'people_profiles', 'person_rates', 'project_members', 'job_levels', 'rate_cards', 'rates', 'rate_changes', 'time_entries', 'projects', 'reports', 'documents', 'planner', 'members']
export const usePeople = (on?: string) => useQuery({ queryKey: ['prices', 'people', on ?? ''], queryFn: () => api.get<People>(`/rates/people${qs({ on })}`) })
export const usePerson = (id: string) => useQuery({ queryKey: ['prices', 'person', id], queryFn: () => api.get<One>(`/rates/people/${id}`) })
export const useWhy = (ask: Ask, enabled: boolean) => useQuery({ queryKey: ['prices', 'why', ask], enabled, queryFn: () => api.get<Why>(`/rates/explain${qs(Object.fromEntries(Object.entries(ask).filter(([, v]) => v)))}`) })
export const useSetPrice = () => useAction((v: { user_id: string } & Record<string, unknown>) => { const { user_id, ...b } = v; return api.put<One>(`/rates/people/${user_id}`, b) }, TOUCHED, true)
/** Where a price comes from, in two or three words. */
export const FROM: Record<string, string> = { project: 'This project', client_card: 'Client’s rate card', card: 'Rate card', person: 'Their own', role: 'From the role', level: 'From the level' }
export const GAPS: Record<string, string> = { no_cost: 'No cost', no_price: 'No price', below_cost: 'Sold below cost' }
