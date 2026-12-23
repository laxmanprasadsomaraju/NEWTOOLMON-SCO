import type { Metadata } from 'next'
import { DashboardList } from '@/components/dashboards/list'
export const metadata: Metadata = { title: 'Dashboards' }
export default function Page() { return <DashboardList /> }
