import type { Metadata } from 'next'
import { Suspense } from 'react'
import { BankPage } from '@/components/finance/bank-page'
export const metadata: Metadata = { title: 'Bank' }
export default function Page() { return <Suspense><BankPage /></Suspense> }
