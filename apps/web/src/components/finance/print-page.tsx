'use client'
import { ArrowLeft, Printer } from 'lucide-react'
import Link from 'next/link'
import { useEffect } from 'react'
import { useMe } from '@/lib/data'
import { Button, ErrorState } from '@/components/ui'
import { Rows } from '@/components/business'
import { DocumentPaper } from './document-paper'
import { docName } from './document-table'
import { useFull } from './use-document'

export function PrintPage({ id }: { id: string }) {
  const q = useFull(id); const me = useMe(); const name = q.data && `${docName(q.data.document)}${q.data.company ? ` ${q.data.company.name}` : ''}`
  // The page title becomes the suggested PDF file name.
  useEffect(() => { if (name) document.title = name }, [name])
  if (q.error || me.error) return <main className="grid min-h-dvh place-items-center"><ErrorState error={q.error ?? me.error} retry={() => { void q.refetch(); void me.refetch() }} /></main>
  if (!q.data) return <main className="mx-auto max-w-3xl p-8"><Rows n={10} /></main>
  const brand = q.data.org.settings?.branding ?? {}
  return <main className="min-h-dvh bg-sunken pb-10 print:bg-white print:pb-0"><style>{'@page { size: auto; margin: 16mm 14mm }'}</style><div className="no-print sticky top-0 z-10 mb-6 flex items-center gap-2 border-b border-line bg-surface px-4 py-2.5"><Link data-action="finance.print-page.back-to" href={`/documents/${id}`} className="mr-auto flex items-center gap-1.5 text-sm text-ink-2 hover:text-ink"><ArrowLeft className="size-4" />Back to {docName(q.data.document)}</Link><span className="text-sm text-ink-3 max-sm:hidden">Choose “Save as PDF” in the print dialog for a file</span><Button data-action="finance.print-page.print" variant="primary" icon={Printer} onClick={() => window.print()}>Print</Button></div><DocumentPaper data={{ ...q.data, org: { name: q.data.org.name, logo: brand.logo, color: brand.color, address: brand.address, vat_number: brand.vat_number, bank_details: brand.bank_details } }} /></main>
}
