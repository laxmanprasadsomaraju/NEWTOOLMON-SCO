import type { Filter, Row } from '@/lib/api'

export type Option = { id: string; label: string; color: string; done?: boolean; position?: number }
export type ColumnType =
  | 'text' | 'long_text' | 'email' | 'phone' | 'link' | 'number' | 'rating' | 'progress' | 'status' | 'dropdown' | 'tags' | 'checkbox' | 'date' | 'timeline'
  | 'week' | 'hour' | 'people' | 'country' | 'location' | 'color' | 'timezone' | 'vote' | 'time_tracking' | 'file' | 'relation' | 'dependency' | 'record'
  | 'button' | 'doc' | 'formula' | 'mirror' | 'rollup' | 'auto_number' | 'item_id' | 'created_log' | 'updated_log'
export type ColumnSettings = {
  options?: Option[]; multiple?: boolean; unit?: string; unit_position?: 'left' | 'right'; decimals?: number; footer?: Footer | null; with_time?: boolean; max?: number; icon?: string
  board_ids?: string[]; two_way_column_id?: string; resource?: string; label?: string; color?: string; expression?: string; format?: string
  relation_column?: string; source_column?: string; agg?: string; filter?: Filter; min?: number | string; pattern?: string; pattern_hint?: string; on_delete?: 'keep' | 'clear' | 'refuse'; default?: unknown
}
export type Footer = 'sum' | 'avg' | 'min' | 'max' | 'median' | 'count' | 'filled' | 'empty' | 'unique' | 'percent_filled' | 'none'
export type Column = {
  id: string; board_id: string; key: string; name: string; type: ColumnType; description: string | null; settings: ColumnSettings; width: number; position: number
  required: boolean; uniq: boolean; locked: boolean; hidden: boolean; scope: 'item' | 'subitem'; view_restricted_to: string[] | null
}
export type ColumnTypeInfo = { type: ColumnType; label: string; category: string; icon: string; default_settings: ColumnSettings; readonly: boolean }
export type Cells = Record<string, unknown>
export type Item = {
  id: string; board_id: string; group_id: string | null; parent_id: string | null; name: string; key: string; seq: number; cells: Cells; computed: Cells
  position: number; version: number; update_count: number; file_count: number; subitem_count: number; created_at: string; created_by: string | null; updated_at: string
  description?: unknown; archived_at?: string | null; labels?: Record<string, string>
}
export type Group = { id: string; board_id: string; name: string; color: string; position: number; collapsed: boolean }
export type SortRule = { field: string; desc: boolean }
export type ColorRule = { filter: Filter; color: string; scope: 'row' | 'cell'; column?: string }
export type ChartSettings = { type: 'bar' | 'hbar' | 'stacked_bar' | 'line' | 'area' | 'pie' | 'donut'; x: string; y?: string; agg: 'count' | 'sum' | 'avg' | 'min' | 'max'; stack?: string; bucket?: 'day' | 'week' | 'month' | 'quarter' }
export type ViewSettings = {
  filter?: Filter; sort?: SortRule[]; group_by?: string | null; sub_group_by?: string | null; hidden_columns?: string[]; column_order?: string[]; color_rules?: ColorRule[]
  date_column?: string; end_column?: string; kanban_column?: string; card_columns?: string[]; cover_column?: string; wip_limits?: Record<string, number>; row_height?: 'compact' | 'normal' | 'tall'
  chart?: ChartSettings; scale?: string; effort_column?: string; person_column?: string; location_column?: string; form_id?: string; url?: string; content?: unknown; baseline_id?: string; name_width?: number; capacity?: number
  /** Last column that stays in place while the others scroll, columns folded to a sliver, and how groups show. */
  pinned_to?: string | null; collapsed_columns?: string[]; hide_empty_groups?: boolean; groups_reversed?: boolean
}
export type ViewType = 'table' | 'kanban' | 'calendar' | 'timeline' | 'gantt' | 'workload' | 'chart' | 'cards' | 'files' | 'form' | 'doc' | 'map' | 'list' | 'mindmap' | 'activity' | 'team' | 'embed'
export type View = { id: string; board_id: string; name: string; type: ViewType; settings: ViewSettings; personal: boolean; locked: boolean; is_default: boolean; position: number; created_by?: string | null }
export type Access = 'owner' | 'editor' | 'viewer'
export type Board = {
  id: string; name: string; description: string | null; workspace_id: string; folder_id: string | null; icon: string; color: string; visibility: 'main' | 'private' | 'shareable'
  item_name: string; key_prefix: string; object_type_id: string | null; permissions: 'edit' | 'content' | 'assigned' | 'view'
  settings: { dependency_mode?: 'none' | 'flexible' | 'strict'; sprints_enabled?: boolean } & Record<string, unknown>; archived_at: string | null; created_by?: string | null
}
export type BoardFull = { board: Board; access: Access; groups: Group[]; columns: Column[]; views: View[]; members: { user_id: string; access: Access; scope?: 'all' | 'assigned'; role?: string }[]; can?: { structure: boolean; items: boolean; manage: boolean } }
export type PersonRef = { id: string; kind: 'user' | 'team' }
export type DepType = 'FS' | 'SS' | 'FF' | 'SF'
export type DepRef = { id: string; type: DepType; lag: number }
export type FileRow = Row & { name: string; mime: string; size: number; column_key: string | null; object_id: string; approved: boolean | null; created_at: string; created_by: string | null }
/** Names needed to turn stored ids into words. */
export type Names = { users: Map<string, string>; teams: Map<string, string>; labels: Map<string, string>; tags: Map<string, { name: string; color: string }>; me?: string }
export const NO_NAMES: Names = { users: new Map(), teams: new Map(), labels: new Map(), tags: new Map() }
