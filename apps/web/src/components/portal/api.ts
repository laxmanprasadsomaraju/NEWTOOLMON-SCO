import type { Row } from '@/lib/api'
import type { MediaFile } from '@/components/media'
export type Doc = { id: string; kind: string; number: string | null; title: string | null; status: string; issue_date: string; due_date: string | null; currency: string; total: number; balance: number; project_id: string | null; waiting: boolean; can_decide?: boolean }
export type Task = { id: string; name: string; group: string | null; status: { label: string; color: string } | null; due: string | null; done: boolean }
export type Person = { name: string; color: string; avatar_url: string | null; title?: string | null }
export type Message = { id: string; body: string; from_client: boolean; created_at: string; author: Person | null; files: MediaFile[] }
export type ProjectCard = { id: string; name: string; number: string | null; status: string; status_label?: { name: string; color: string } | null; start_date: string | null; due_date: string | null; color: string | null; company: string; manager: Person | null; tasks_total: number; tasks_done: number; next: Task | null; last_message: { body: string; created_at: string; from_client: boolean; author: string } | null }
export type Home = { org: { name: string; logo?: string | null; color?: string | null }; companies: { id: string; name: string; finance?: boolean }[]; projects: ProjectCard[]; documents: Doc[]; boards: { id: string; name: string; icon: string | null; color: string | null; items: number }[]; agreements: ToSign[] }
export type ToSign = { id: string; title: string; number: string | null; status: string; sent_at: string; expires_at: string | null; completed_at: string | null; waiting: boolean }
export type Shares = ('tasks' | 'budget' | 'time' | 'messages')[]
export type ProjectView = { project: ProjectCard; shares: Shares; tasks: Task[]; phases: { id: string; name: string; start_date: string | null; due_date: string | null }[]; hours: { used: number; budget: number | null } | null; time: { month: string; hours: number }[]; documents: Doc[]; messages: Message[] }
export type Seat = Person & { user_id: string; email: string; finance: boolean; decide: boolean; project_ids: string[] | null; last_seen_at: string | null; active: boolean }
export type Settings = { shares: Shares | null; company_id: string | null; people: Seat[]; hidden_item_ids: string[]; messages: Message[] }
export type { Row }
