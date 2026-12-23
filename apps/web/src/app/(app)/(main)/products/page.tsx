import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ProductsPage } from '@/components/finance/products-page'
export const metadata: Metadata = { title: 'Products and rates' }
export default function Page() { return <Suspense><ProductsPage /></Suspense> }
