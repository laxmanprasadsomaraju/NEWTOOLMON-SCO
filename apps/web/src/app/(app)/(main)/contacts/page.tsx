import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ContactsPage } from '@/components/crm/contacts-page'
export const metadata: Metadata = { title: 'Contacts' }
export default function Page() { return <Suspense><ContactsPage /></Suspense> }
