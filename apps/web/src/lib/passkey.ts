import { api, ApiError } from './api'
type Json = Record<string, any> // eslint-disable-line @typescript-eslint/no-explicit-any
export const toBytes = (s: string) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0))
export const toText = (b: ArrayBuffer | null) => (b ? btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : undefined)
const ids = (l?: Json[]) => l?.map((c) => ({ ...c, id: toBytes(c.id) }))
/** Passkeys need https, or this very computer. */
export const hasPasskeys = () => typeof window !== 'undefined' && window.isSecureContext && 'PublicKeyCredential' in window
/** Browsers say "NotAllowedError" for closing the window, waiting too long and having no key alike. */
const plain = (e: unknown): never => { const n = (e as Error)?.name; throw new ApiError(0, 'passkey', n === 'InvalidStateError' ? 'This device already has a passkey for your account.' : n === 'NotAllowedError' ? 'No passkey was used. Try again, or use another way.' : "Your browser couldn't use a passkey here.") }

/** Asks the device to sign in. The answer goes to the server as it is. */
export async function askPasskey() {
  const { token, options } = await api.get<{ token: string; options: Json }>('/auth/passkey'), o = options.publicKey
  const c = (await navigator.credentials.get({ publicKey: { ...o, challenge: toBytes(o.challenge), allowCredentials: ids(o.allowCredentials) } as PublicKeyCredentialRequestOptions }).catch(plain)) as PublicKeyCredential | null
  if (!c) return plain(null); const r = c.response as AuthenticatorAssertionResponse
  return { token, credential: { id: c.id, rawId: toText(c.rawId), type: c.type, extensions: {}, response: { authenticatorData: toText(r.authenticatorData), clientDataJSON: toText(r.clientDataJSON), signature: toText(r.signature), userHandle: toText(r.userHandle) } } }
}
/** Makes a passkey for the signed-in person. */
export async function makePasskey(password: string, name: string) {
  const { token, options } = await api.post<{ token: string; options: Json }>('/auth/passkeys/new', { password }), o = options.publicKey
  const c = (await navigator.credentials.create({ publicKey: { ...o, challenge: toBytes(o.challenge), user: { ...o.user, id: toBytes(o.user.id) }, excludeCredentials: ids(o.excludeCredentials) } as PublicKeyCredentialCreationOptions }).catch(plain)) as PublicKeyCredential | null
  if (!c) return plain(null); const r = c.response as AuthenticatorAttestationResponse
  return api.post<{ recovery_codes: string[] | null }>('/auth/passkeys', { token, name, credential: { id: c.id, rawId: toText(c.rawId), type: c.type, extensions: {}, response: { attestationObject: toText(r.attestationObject), clientDataJSON: toText(r.clientDataJSON) } } })
}
