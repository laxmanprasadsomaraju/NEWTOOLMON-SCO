'use client'
import { Compass } from 'lucide-react'
import Link from 'next/link'
import { buttonClass, Empty } from '@/components/ui'
export default function NotFound() {
  return <Empty className="pt-[18vh]" icon={Compass} title="There is no page at this address" body="It may have been moved or mistyped. Search finds everything you can open." action={<Link data-action="app.not-found.home" href="/home" className={buttonClass({ variant: 'primary' })}>Go to Home</Link>} />
}
