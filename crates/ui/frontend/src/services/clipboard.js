// Clipboard helper shared by pages (Maps, Messages, Assistant).

/**
 * Copy text to the clipboard. Falls back to a hidden textarea + execCommand
 * because navigator.clipboard is unavailable on plain-http LAN origins,
 * which is how Fyr is commonly reached off-grid.
 * @returns {Promise<boolean>} true when the copy succeeded.
 */
export const copyText = async (text, { nav = globalThis.navigator, doc = globalThis.document } = {}) => {
  const value = String(text ?? '')
  try {
    if (nav?.clipboard?.writeText) {
      await nav.clipboard.writeText(value)
      return true
    }
  } catch {
    // fall through to legacy path
  }
  if (!doc?.body) return false
  const area = doc.createElement('textarea')
  area.value = value
  area.setAttribute('readonly', '')
  area.style.position = 'fixed'
  area.style.opacity = '0'
  area.style.left = '-9999px'
  doc.body.appendChild(area)
  try {
    area.select()
    return typeof doc.execCommand === 'function' ? Boolean(doc.execCommand('copy')) : false
  } catch {
    return false
  } finally {
    doc.body.removeChild(area)
  }
}
