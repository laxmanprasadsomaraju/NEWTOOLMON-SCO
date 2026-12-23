import type { Option } from '@/components/ui'
/** Currency and timezone choices from the browser's own tables, so there is no list to maintain. */
export const currencies = (): Option[] => { const n = new Intl.DisplayNames(undefined, { type: 'currency' }); return Intl.supportedValuesOf('currency').map((c) => ({ value: c, label: `${c} · ${n.of(c) ?? c}` })) }
export const timezones = (): Option[] => { const z = Intl.supportedValuesOf('timeZone'); return (z.includes('UTC') ? z : ['UTC', ...z]).map((v) => ({ value: v, label: v.replace(/_/g, ' ') })) }
export const localTimezone = () => Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
/** Best guess at someone's currency from their browser region. A starting value they can change, not a rule. */
export function localCurrency(locale = typeof navigator === 'undefined' ? 'en-US' : navigator.language): string {
  const region = new Intl.Locale(locale).maximize().region ?? 'US'
  const euro = 'AT BE HR CY EE FI FR DE GR IE IT LV LT LU MT NL PT SK SI ES BG'.split(' ')
  const own: Record<string, string> = { GB: 'GBP', IN: 'INR', CA: 'CAD', AU: 'AUD', NZ: 'NZD', CH: 'CHF', SE: 'SEK', NO: 'NOK', DK: 'DKK', PL: 'PLN', CZ: 'CZK', HU: 'HUF', RO: 'RON', JP: 'JPY', CN: 'CNY', KR: 'KRW', SG: 'SGD', HK: 'HKD', BR: 'BRL', MX: 'MXN', ZA: 'ZAR', AE: 'AED', SA: 'SAR', IL: 'ILS', TR: 'TRY', ID: 'IDR', MY: 'MYR', TH: 'THB', PH: 'PHP', VN: 'VND', PK: 'PKR', BD: 'BDT', NG: 'NGN', KE: 'KES', EG: 'EGP', UA: 'UAH' }
  return euro.includes(region) ? 'EUR' : own[region] ?? 'USD'
}
