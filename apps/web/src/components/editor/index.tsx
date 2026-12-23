'use client'
export type JSONContent = Record<string, unknown>
export function RichEditor(p: { value: JSONContent | null; onChange: (json: JSONContent, text: string) => void; placeholder?: string; editable?: boolean; minimal?: boolean }) { return <textarea placeholder={p.placeholder} readOnly={p.editable === false} onChange={(e) => p.onChange({ type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: e.target.value }] }] }, e.target.value)} /> }
export function RichText(p: { value: JSONContent | null }) { return <div>{JSON.stringify(p.value)}</div> }
