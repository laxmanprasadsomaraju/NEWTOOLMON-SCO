import { cookies } from 'next/headers'
import { redirect } from 'next/navigation'
import { getWebsite } from '@/payload/content'
/** People who work here go to their work. Everybody else sees the website first, if the owner wants that. */
export default async function Index() { if (!(await cookies()).has('ks_session')) { const w = await getWebsite(); if (w.shown && w.front) redirect('/welcome') } redirect('/home') }
