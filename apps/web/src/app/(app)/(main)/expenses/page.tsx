import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ExpensesPage } from '@/components/finance/expenses-page'
export const metadata: Metadata = { title: 'Expenses' }
export default function Page() { return <Suspense><ExpensesPage /></Suspense> }
