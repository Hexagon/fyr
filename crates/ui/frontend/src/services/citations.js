// Library sources and [n] citations for the assistant ("ask your library").
//
// The server emits a `sources` SSE event with `[{ n, title, source, link }]`
// before the answer tokens. The model is told to cite sources inline as
// `[n]`; `linkCitations` turns those markers into in-app links to the Books
// reader, leaves code spans untouched and removes numbers without a source.

import { t } from '../i18n/index.js'

const MAX_SOURCE_NUMBER = 99

const escapeHtml = (value) => String(value ?? '')
  .replace(/&/g, '&amp;')
  .replace(/</g, '&lt;')
  .replace(/>/g, '&gt;')
  .replace(/"/g, '&quot;')
  .replace(/'/g, '&#39;')

// Only same-origin, path-absolute links are accepted (no `//host`, no
// `javascript:`), so a malformed payload can never navigate off the app.
const isSafeInternalLink = (link) => typeof link === 'string' && link.startsWith('/') && !link.startsWith('//') && !link.includes('\\')

export const normalizeSources = (raw) => {
  if (!Array.isArray(raw)) return []
  const seen = new Set()
  const out = []
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue
    const n = Number(item.n)
    if (!Number.isInteger(n) || n < 1 || n > MAX_SOURCE_NUMBER || seen.has(n)) continue
    const source = typeof item.source === 'string' ? item.source : ''
    const title = typeof item.title === 'string' && item.title.trim() ? item.title.trim() : source || t('assistant.sourceN', { n })
    seen.add(n)
    out.push({
      n,
      title,
      source,
      link: isSafeInternalLink(item.link) ? item.link : ''
    })
  }
  return out.sort((a, b) => a.n - b.n)
}

// Parse the `data` of a `sources` SSE event. Malformed payloads yield [].
export const parseSourcesEvent = (data) => {
  try {
    return normalizeSources(JSON.parse(String(data ?? '')))
  } catch {
    return []
  }
}

// `[1]`, `[1, 2]`, `[1;3]` — but not markdown links `[1](...)` or reference
// definitions `[1]: ...`.
const CITATION_PATTERN = /\[(\d{1,2}(?:\s*[,;]\s*\d{1,2})*)\](?![(:])/g
// The same with the space before it, optionally alone in parentheses, so that
// removing it leaves no gap or `()`.
const REMOVABLE_PATTERN = /[ \t]*(?:\(\s*\[(\d{1,2}(?:\s*[,;]\s*\d{1,2})*)\]\s*\)|\[(\d{1,2}(?:\s*[,;]\s*\d{1,2})*)\](?![(:]))/g
// The server never sends more sources than this (`MAX_SOURCES_LIMIT`).
const MAX_SERVER_SOURCES = 8

const parseGroup = (group) => group.split(/[,;]/).map((part) => Number(part.trim()))

// `[0, 1]` and `[10, 20]` are intervals, not citations.
const looksLikeCitation = (numbers) => numbers.every((n) => n > 0)
  && (numbers.length === 1 || numbers.every((n) => n <= MAX_SERVER_SOURCES))

// Apply `transform` to the prose of a markdown text, leaving fenced code
// blocks and inline code spans alone.
const mapProse = (text, transform) => {
  let inFence = false
  let fenceMarker = ''
  return text
    .split('\n')
    .map((line) => {
      const fence = /^\s*(```|~~~)/.exec(line)
      if (fence) {
        if (!inFence) {
          inFence = true
          fenceMarker = fence[1]
        } else if (fence[1] === fenceMarker) {
          inFence = false
        }
        return line
      }
      if (inFence) return line
      // Alternate between prose and inline code spans.
      return line
        .split(/(`+[^`]*`+)/)
        .map((part, index) => (index % 2 === 1 ? part : transform(part)))
        .join('')
    })
    .join('\n')
}

const removeCitations = (markdown, isKnown) => {
  const text = String(markdown ?? '')
  if (!text.includes('[')) return text
  return mapProse(text, (part) => part.replace(REMOVABLE_PATTERN, (match, inParens, plain) => {
    const group = inParens ?? plain
    const numbers = parseGroup(group)
    const known = numbers.filter(isKnown)
    if (known.length === numbers.length) return match
    if (known.length) return match.replace(`[${group}]`, `[${known.join(', ')}]`)
    return looksLikeCitation(numbers) ? '' : match
  }))
}

// Remove citations of sources that do not exist. Small models invent numbers.
// Only answers given with the library on have a source list (possibly empty);
// anything else is returned unchanged.
export const dropUnknownCitations = (markdown, sources) => {
  if (!Array.isArray(sources)) return String(markdown ?? '')
  const known = new Set(normalizeSources(sources).map((source) => source.n))
  return removeCitations(markdown, (n) => known.has(n))
}

// An earlier answer as conversation history: its numbers refer to that
// answer's sources, so the model must not see them next to a new list.
export const withoutCitations = (markdown, sources) => (
  Array.isArray(sources) ? removeCitations(markdown, () => false) : String(markdown ?? '')
)

const renderCitation = (source) => {
  const { n } = source
  const label = `&#91;${n}&#93;`
  const title = escapeHtml(source.source ? `${source.title} — ${source.source}` : source.title)
  if (!source.link) {
    return `<span class="citation" data-citation="${n}" title="${title}">${label}</span>`
  }
  return `<a class="citation" href="${escapeHtml(source.link)}" data-citation="${n}" title="${title}">${label}</a>`
}

// Replace `[n]` citations in markdown with links to their sources and remove
// citations of sources that do not exist.
export const linkCitations = (markdown, sources) => {
  const text = dropUnknownCitations(markdown, sources)
  const byNumber = new Map(normalizeSources(sources).map((source) => [source.n, source]))
  if (!byNumber.size || !text.includes('[')) return text
  return mapProse(text, (part) => part.replace(CITATION_PATTERN, (match, group) => {
    const numbers = parseGroup(group)
    return numbers.every((n) => byNumber.has(n)) ? numbers.map((n) => renderCitation(byNumber.get(n))).join('') : match
  }))
}

// Numbers cited in an answer (ignoring code), e.g. to highlight used sources.
export const citedNumbers = (markdown, sources) => {
  const linked = linkCitations(markdown, sources)
  const out = new Set()
  for (const match of linked.matchAll(/data-citation="(\d+)"/g)) {
    out.add(Number(match[1]))
  }
  return out
}
