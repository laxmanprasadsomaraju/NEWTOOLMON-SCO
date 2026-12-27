import { useMe } from '@/lib/data'
import { date, iso } from '@/lib/format'
import { dayIn } from '@/lib/timesheet'
/** Around midnight, or far from the office, it can be another day for the organisation. The sheets go by the day of whoever looks at them. */
export function DayNote() {
  const org = useMe().data?.org; if (!org) return null; const now = new Date(), here = iso(now), there = dayIn(org.timezone, now); if (here === there) return null
  return <p role="note" className="mb-3 rounded-md bg-sunken px-3 py-2 text-sm text-ink-2">It is {date(here, 'EEEE d MMMM')} where you are, and {there > here ? 'already' : 'still'} {date(there, 'EEEE d MMMM')} at {org.name} ({org.timezone.replace(/_/g, ' ')}). This sheet goes by your day.</p>
}
