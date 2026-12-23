import type { RichNode } from '@/lib/doc-markdown'
const h = (level: number, text: string): RichNode => ({ type: 'heading', attrs: { level }, content: [{ type: 'text', text }] }), p = (text = ''): RichNode => ({ type: 'paragraph', content: text ? [{ type: 'text', text }] : [] })
const ul = (...x: string[]): RichNode => ({ type: 'bulletList', content: x.map((t) => ({ type: 'listItem', content: [p(t)] })) }), todo = (...x: string[]): RichNode => ({ type: 'taskList', content: x.map((t) => ({ type: 'taskItem', attrs: { checked: false }, content: [p(t)] })) })
const doc = (...content: RichNode[]): RichNode => ({ type: 'doc', content })
export const DOC_TEMPLATES: { key: string; name: string; description: string; icon: string; content: RichNode }[] = [
  { key: 'meeting', name: 'Meeting notes', description: 'Agenda, decisions and who does what', icon: 'notebook-pen', content: doc(h(2, 'People'), p(), h(2, 'Agenda'), ul(''), h(2, 'Decisions'), ul(''), h(2, 'Actions'), todo('')) },
  { key: 'brief', name: 'Project brief', description: 'Why, what, by when and for how much', icon: 'rocket', content: doc(h(2, 'Problem'), p('What is wrong today, and for whom?'), h(2, 'Outcome'), p('How will we know it worked?'), h(2, 'In scope'), ul(''), h(2, 'Out of scope'), ul(''), h(2, 'Milestones'), ul(''), h(2, 'Budget and people'), p(), h(2, 'Risks'), ul('')) },
  { key: 'decision', name: 'Decision record', description: 'What was decided, and what was rejected', icon: 'scale', content: doc(h(2, 'Context'), p(), h(2, 'Decision'), p(), h(2, 'Options we rejected'), ul(''), h(2, 'Consequences'), ul('')) },
  { key: 'update', name: 'Status update', description: 'Progress, problems and next steps', icon: 'megaphone', content: doc(h(2, 'In one line'), p(), h(2, 'Done'), ul(''), h(2, 'Next'), ul(''), h(2, 'Blocked'), ul('')) },
  { key: 'process', name: 'How-to', description: 'Steps someone else can follow', icon: 'clipboard-list', content: doc(h(2, 'When to use this'), p(), h(2, 'Before you start'), todo(''), h(2, 'Steps'), { type: 'orderedList', content: [{ type: 'listItem', content: [p()] }] }, h(2, 'If something goes wrong'), p()) },
]
