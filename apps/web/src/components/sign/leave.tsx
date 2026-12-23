'use client'
import { useMutation } from '@tanstack/react-query'
import { useState } from 'react'
import { api, ApiError } from '@/lib/api'
import type { Key } from '@/lib/i18n/sign'
import { FormField, Input, Textarea } from '@/components/ui'
import type { Request } from './types'
import { Alert, Big, Modal, useWords } from './words'

export type Way = 'another' | 'decline' | 'delegate' | 'withdraw'
const PATH: Record<Way, string> = { another: 'another-way', decline: 'decline', delegate: 'delegate', withdraw: 'withdraw-consent' }
/** Every way not to sign here. None of them is harder to find than signing. */
export function Leave({ way, token, r, onClose, onDone }: { way: Way; token: string; r: Request; onClose: () => void; onDone: (way: Way, name?: string) => void }) {
  const { t, problem } = useWords(), [reason, setReason] = useState(''), [name, setName] = useState(''), [email, setEmail] = useState(''), [tried, setTried] = useState(false), org = r.org.name
  const go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post(`/public/sign/${token}/${PATH[way]}`, way === 'another' ? { message: reason } : way === 'delegate' ? { name, email, reason } : { reason }), onSuccess: () => onDone(way, name) })
  const need = way === 'delegate' && tried, mail = /^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email), e = go.error instanceof ApiError ? go.error : null
  const submit = () => { setTried(true); if (way === 'delegate' && (!name.trim() || !mail || !reason.trim())) return; go.mutate() }
  return <Modal title={t(way as Key)} onClose={onClose}><form className="grid gap-4" onSubmit={(x) => { x.preventDefault(); submit() }}><p className="text-ink-2">{t(`${way}_text` as Key, { org })}</p>
    {way === 'delegate' && <><FormField label={t('name')} error={need && !name.trim() ? t('err_required') : undefined}>{(p) => <Input data-action="sign.leave.name" {...p} className="h-11 text-base" value={name} onChange={(x) => setName(x.target.value)} />}</FormField><FormField label={t('email')} error={need && !mail ? t('err_email') : undefined}>{(p) => <Input data-action="sign.leave.email" {...p} type="email" className="h-11 text-base" value={email} onChange={(x) => setEmail(x.target.value)} />}</FormField></>}
    <FormField label={`${t(way === 'another' ? 'message' : 'reason')}${way === 'delegate' ? '' : ` (${t('optional')})`}`} error={need && !reason.trim() ? t('err_required') : undefined}>{(p) => <Textarea data-action="sign.leave.reason" {...p} className="text-base" maxLength={2000} value={reason} onChange={(x) => setReason(x.target.value)} />}</FormField>
    {e && <Alert>{problem(e)}</Alert>}<div className="flex flex-wrap justify-end gap-2"><Big type="button" onClick={onClose}>{t('cancel')}</Big><Big type="submit" variant={way === 'decline' || way === 'withdraw' ? 'danger' : 'primary'} loading={go.isPending}>{t(way === 'another' || way === 'delegate' ? 'send' : (way as Key))}</Big></div></form></Modal>
}
