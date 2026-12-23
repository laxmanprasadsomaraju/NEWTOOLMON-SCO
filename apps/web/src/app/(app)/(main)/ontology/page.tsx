import type { Metadata } from 'next'
import { Suspense } from 'react'
import { OntologyPage } from '@/components/ontology'
export const metadata: Metadata = { title: 'Ontology' }
export default function Page() { return <Suspense><OntologyPage /></Suspense> }
