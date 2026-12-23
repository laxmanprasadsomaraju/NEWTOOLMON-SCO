/** Browsers offer the clipboard only on https and localhost. On plain http this fills in the older way, so every copy button works. */
export function fillClipboard() {
  if (typeof navigator === 'undefined' || navigator.clipboard) return
  const writeText = async (text: string) => {
    const t = document.createElement('textarea'), at = document.activeElement as HTMLElement | null; t.value = text; t.setAttribute('readonly', ''); t.style.cssText = 'position:fixed;top:0;opacity:0'
    // Inside an open dialog, or the dialog takes the focus straight back.
    ;(at?.closest('[role=dialog]') ?? document.body).append(t); t.select(); const ok = document.execCommand('copy'); t.remove(); at?.focus(); if (!ok) throw new Error('Copying is blocked here')
  }
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
}
