import { cookies } from 'next/headers'
import { redirect } from 'next/navigation'
import { getWebsite } from '@/payload/content'
/** People who work here go to their work. Everybody else sees the website first, if the owner wants that. */
export default async function Index() { if (!(await cookies()).getAll().some((c) => /^(__Host-)?ks_session$/.test(c.name))) { const w = await getWebsite(); if (w.shown && w.front) redirect('/welcome') } redirect('/home') }
