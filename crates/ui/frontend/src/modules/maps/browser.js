// Small browser helpers for the Maps page (file download, file read; clipboard re-export).
import { localizedError } from '../../i18n/errors.js'

// Re-exported so existing imports keep working; the helper lives in services.
export { copyText } from '../../services/clipboard.js'

/** Trigger a client-side download of `text` as `filename`. */
export const downloadText = (filename, text, mimeType = 'application/octet-stream', { doc = globalThis.document, url = globalThis.URL } = {}) => {
  const blob = new Blob([text], { type: mimeType })
  const href = url.createObjectURL(blob)
  const a = doc.createElement('a')
  a.href = href
  a.download = filename
  a.rel = 'noopener'
  a.style.display = 'none'
  doc.body.appendChild(a)
  a.click()
  doc.body.removeChild(a)
  setTimeout(() => url.revokeObjectURL(href), 1000)
}

/** Read a File/Blob as text (File.text() with a FileReader fallback). */
export const readFileText = (file) => {
  if (file && typeof file.text === 'function') return file.text()
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result || ''))
    reader.onerror = () => reject(reader.error || localizedError('files.readFailed', 'Could not read file'))
    reader.readAsText(file)
  })
}
