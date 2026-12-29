'use client'
import { Send } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useCan } from '@/lib/data'
import { Button, Dialog, FormField, Input, Select, Switch, Textarea } from '@/components/ui'
import { addresses, answerTo, type About, type Letter } from './mail'
/** A new mail or an answer, from one's own mailbox. */
export function Write({ open, onClose, boxes, about, to, answers }: { open: boolean; onClose: () => void; boxes: Row[]; about: About; to?: string; answers?: Letter | null }) {
  const can = useCan()('crm', true); const [box, setBox] = useState(''), [whom, setWhom] = useState(''), [cc, setCc] = useState<string | null>(null), [subject, setSubject] = useState(''), [text, setText] = useState(''), [keep, setKeep] = useState(true)
  useEffect(() => { if (open) { setBox(answers?.mailbox ?? boxes[0]?.id ?? ''); setWhom((answers ? answerTo(answers) : to ? [to] : []).join(', ')); setCc(null); setSubject(''); setText(''); send.reset() } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const send = useAction(() => api.post<{ kept: boolean }>(`/mailboxes/${box}/send`, { to: addresses(whom), cc: addresses(cc ?? ''), subject, text, ...(answers && { answers: answers.id }), ...about, keep: keep && can }), ['activities', 'mail'], true)
  const err = (k: string) => (send.error instanceof ApiError && send.error.field === k ? send.error.message : undefined), other = send.error && !['to', 'cc', 'subject', 'text'].some(err) ? send.error.message : null; const ready = !!box && !!addresses(whom).length && !!text.trim() && (!!answers || !!subject.trim())
  const go = () => { if (ready && !send.isPending) send.mutate(undefined, { onSuccess: (r) => { toast.success(keep && can && !r.kept ? 'Sent. It couldn’t be added to the history.' : 'Sent'); onClose() } }) }
  return <Dialog data-action="mail.write" size="lg" open={open} onOpenChange={onClose} title={answers ? `Answer: ${answers.subject || 'no subject'}` : 'New email'} footer={<><Button data-action="mail.write.cancel" variant="ghost" onClick={onClose}>Cancel</Button><Button data-action="mail.write.send" variant="primary" icon={Send} loading={send.isPending} disabled={!ready} onClick={go}>Send</Button></>}>
    <div className="grid grid-cols-1 gap-3" onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); go() } }}>
      {boxes.length > 1 && !answers && <FormField label="From">{(p) => <Select data-action="mail.write.from" {...p} value={box} onChange={(v) => v && setBox(v)} options={boxes.map((b) => ({ value: b.id, label: b.email }))} />}</FormField>}
      <FormField label="To" error={err('to')}>{(p) => <div className="flex gap-2"><Input data-action="mail.write.to" {...p} value={whom} onChange={(e) => setWhom(e.target.value)} placeholder="name@client.com" />{cc === null && <Button data-action="mail.write.add-cc" variant="ghost" onClick={() => setCc('')}>Cc</Button>}</div>}</FormField>
      {cc !== null && <FormField label="Cc" error={err('cc')}>{(p) => <Input data-action="mail.write.cc" {...p} value={cc} onChange={(e) => setCc(e.target.value)} />}</FormField>}
      {!answers && <FormField label="Subject" error={err('subject')}>{(p) => <Input data-action="mail.write.subject" {...p} value={subject} maxLength={300} onChange={(e) => setSubject(e.target.value)} />}</FormField>}
      <FormField label="Message" error={err('text')}>{(p) => <Textarea data-action="mail.write.text" {...p} rows={10} value={text} onChange={(e) => setText(e.target.value)} />}</FormField>
      {can && <label className="flex items-center gap-2.5 text-sm"><Switch data-action="mail.write.keep" checked={keep} onChange={setKeep} label="Add to the client’s history" /><span aria-hidden>Add to the client’s history, where colleagues see it</span></label>}
      {other && <p role="alert" className="text-sm text-danger">{other}</p>}</div>
  </Dialog>
}
