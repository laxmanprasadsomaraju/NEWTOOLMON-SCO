'use client'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import type { FieldDef } from '@/lib/fields'
import { rowsOf } from '@/lib/rows'
import { defaultDate, embedUrl, sandbox, type Result, type Widget } from '@/lib/widgets'
import { RichText } from '@/components/editor'
import { MeasureView, type Drill } from './measure-views'
import { PictureView } from './picture'
import { ActivityView, CalendarView, CountdownView, GanttView, GoalView, RecordsView, ReportView, WorkloadView, type Open, type ReportData, type ReportDrill } from './work-views'

export type BodyProps = { widget: Pick<Widget, 'type' | 'title' | 'settings'>; data: unknown; prev?: unknown; trend?: { bucket: string; points: { at: string; value: number }[] }; fields?: FieldDef[]; titleKey?: string; onDrill?: Drill; open?: Open; /** A cell, bar or total of a built-in report. */ onReport?: ReportDrill; live?: (k: Row) => number | null | undefined; month?: Date; onMonth?: (d: Date) => void; weekStart?: number; links?: boolean; slots?: unknown[]; table?: boolean; plain?: boolean }
/** Draws a widget from data in the shape its endpoint returns. Used live, in previews and on shared pages. */
export function WidgetBody({ widget: { type, title, settings: s }, data, prev, trend, fields = [], titleKey, onDrill, onReport, open, live, month, onMonth, weekStart, links = true, slots, table, plain }: BodyProps) {
  const [own, setOwn] = useState(() => new Date())
  switch (type) {
    case 'text': return <div className="prose-ks h-full overflow-auto text-sm">{s.content ? <RichText value={s.content} /> : null}</div>
    case 'image': return <PictureView s={s} title={title} />
    case 'embed': { const u = embedUrl(s.url); return u ? <iframe title={title || 'Web page'} src={u} sandbox={sandbox(u)} referrerPolicy="no-referrer" loading="lazy" className="size-full rounded border-0 bg-white" /> : null }
    case 'countdown': return s.date ? <CountdownView to={s.date} label={s.label} /> : null
    case 'list': { const d = data as { data?: Row[]; total?: number }; return <RecordsView rows={rowsOf(d)} total={d?.total ?? 0} fields={fields} columns={s.columns} titleKey={titleKey} open={open} look={s.look} /> }
    case 'calendar': return <CalendarView rows={rowsOf(data as Row[])} dateField={s.date_field ?? defaultDate(fields) ?? 'date'} titleKey={titleKey} month={month ?? own} onMonth={onMonth ?? setOwn} weekStart={weekStart} open={open} />
    case 'gantt': return <GanttView data={(data ?? {}) as object} link={links} />
    case 'workload': return <WorkloadView data={(data ?? {}) as object} />
    case 'activity': return <ActivityView rows={rowsOf(data as never[])} link={links} />
    case 'goal': { const d = data as { goal?: Row; key_results?: Row[] } & Row; const goal = d.goal ?? d; return <GoalView goal={goal} krs={d.key_results ?? []} live={live} /> }
    case 'report': return <ReportView data={data as ReportData} before={prev as { totals?: Row | null } | undefined} title={title} view={table ? 'table' : s.report?.view} look={s.look} column={s.report?.column} target={s.target} lines={s.lines} onDrill={onReport} />
    default: return <MeasureView type={type} title={title} settings={s} data={(data ?? {}) as Result} prev={prev as Result | undefined} trend={trend} weekStart={weekStart} fields={fields} onDrill={onDrill} slots={slots} table={table} plain={plain} open={open} />
  }
}
