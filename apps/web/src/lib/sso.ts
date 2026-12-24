import { api } from './api'
/** Why single sign-on didn't work, from the word the server puts in the address. Nothing else from there is ever shown. */
const WHY: Record<string, string> = {
  expired: 'That took too long or was already used. Start again.', browser: 'The sign-in was started in another browser. Start again here.', declined: 'The sign-in was cancelled at your provider.',
  provider: "Your organisation's provider didn't complete the sign-in. Try again; if it keeps happening, tell your administrator.", no_email: "Your provider didn't say what your email address is. Tell your administrator.",
  email_unverified: "Your provider hasn't confirmed your email address. Tell your administrator.", other_domain: "Your address at the provider isn't in one of your organisation's domains. Tell your administrator.",
  not_invited: 'You need an invitation to join. Ask your administrator.', inactive: 'Your access to this organisation is switched off. Ask your administrator.',
  prove_first: 'There is already an account with your address, and nobody has shown yet that it is yours. Choose “Forgot your password?”, open the link we email you, sign in once, and then use single sign-on.',
  other_identity: 'This account is connected to another identity at your provider. An owner can disconnect it under Settings, Security.', network: 'Your organisation only allows access from its own networks.', taken: 'That identity is already connected to another account here.',
}
export const ssoProblem = (code?: string | null) => (code ? WHY[code] ?? 'Single sign-on didn’t work. Try again.' : null)
/** Leaves for the provider. */
export async function leave(path: string, body: unknown) { const { url } = await api.post<{ url: string }>(path, body); if (!/^https?:\/\//.test(url)) throw new Error('Bad address'); location.assign(url); return new Promise<never>(() => {}) }
