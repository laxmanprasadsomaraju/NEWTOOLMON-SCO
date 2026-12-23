import type { Metadata } from 'next'
import { Suspense } from 'react'
import { ProjectsPage } from '@/components/projects/projects-page'
export const metadata: Metadata = { title: 'Projects' }
export default function Page() { return <Suspense><ProjectsPage /></Suspense> }
