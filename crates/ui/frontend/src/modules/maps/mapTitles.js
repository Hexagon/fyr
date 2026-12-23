// Readable map names: file names stay the identifiers, people see titles.

import { localizedField } from '../../services/curatedCatalog.js'

const stem = (filename) => String(filename || '').replace(/\.[^.]*$/, '')

/** "alps_hiking-guide.pmtiles" → "Alps hiking guide". */
export const humanizeMapFilename = (filename) => {
  const words = stem(filename).replace(/[\s_.-]+/g, ' ').trim()
  return words ? words.charAt(0).toLocaleUpperCase() + words.slice(1) : String(filename || '')
}

/**
 * Titles for `filenames` as a Map (filename → title). Maps downloaded from
 * the catalog get its name in the UI language, others a tidied file name.
 * Maps that would share a title also show their file name.
 */
export const buildMapTitles = (filenames, catalogMaps, locale) => {
  const catalog = new Map((Array.isArray(catalogMaps) ? catalogMaps : [])
    .filter((item) => item?.region?.name)
    .map((item) => [item.region.name, localizedField(item, 'label', locale)]))
  const titles = new Map(filenames.map((name) => [name, catalog.get(stem(name)) || humanizeMapFilename(name)]))
  const uses = new Map()
  for (const title of titles.values()) uses.set(title, (uses.get(title) || 0) + 1)
  for (const [name, title] of titles) {
    if (uses.get(title) > 1) titles.set(name, `${title} (${name})`)
  }
  return titles
}
