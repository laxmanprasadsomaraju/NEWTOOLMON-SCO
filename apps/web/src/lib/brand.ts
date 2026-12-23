export type Brand = { name: string; tagline: string | null; accent: string | null; logo: string | null }
export const DEFAULT_BRAND: Brand = { name: 'Keystead', tagline: null, accent: null, logo: null }
const lum = (hex: string) => { const [r, g, b] = [1, 3, 5].map((i) => { const c = parseInt(hex.slice(i, i + 2), 16) / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4 }); return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! }
/** CSS variables for a custom accent, with a label colour that stays readable on it. */
export function brandVars(accent: string | null): Record<string, string> {
  if (!accent || !/^#[0-9a-f]{6}$/i.test(accent)) return {}
  const l = lum(accent), white = 1.05 / (l + 0.05), black = (l + 0.05) / 0.05
  return { '--accent': accent, '--accent-hover': `color-mix(in oklab, ${accent} 85%, ${white > black ? 'black' : 'white'})`, '--on-accent': white >= 4.5 || white > black ? '#ffffff' : '#000000' }
}
