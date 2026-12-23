import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { catalogLookup, exceedsFreeSpace, localizedField, lookupErrorKey } from './curatedCatalog.js'

const HERE = dirname(fileURLToPath(import.meta.url))
const catalog = JSON.parse(readFileSync(join(HERE, '../../../../../public/data/curated-content.json'), 'utf8'))

describe('bundled catalog', () => {
  const { books, maps } = catalog.items

  it('offers books and maps that download without leaving Fyr', () => {
    expect(books.filter(catalogLookup).length).toBeGreaterThan(3)
    expect(maps.filter(catalogLookup).length).toBeGreaterThan(3)
  })

  it('has unique ids, valid regions and a Swedish text for every entry', () => {
    const items = [...books, ...maps]
    expect(new Set(items.map((item) => item.id)).size).toBe(items.length)
    for (const item of items) {
      expect(localizedField(item, 'notes', 'sv'), item.id).not.toBe(item.notes)
      const lookup = catalogLookup(item)
      if (lookup?.kind === 'map') {
        const [west, south, east, north] = lookup.bbox
        expect(west < east && south < north && lookup.max_zoom <= 15, item.id).toBe(true)
      } else if (lookup) {
        expect(lookup.file.startsWith(lookup.name), item.id).toBe(true)
      }
    }
  })
})

describe('catalog helpers', () => {
  it('falls back to the untranslated text', () => {
    const item = { label: 'Sweden', label_i18n: { sv: 'Sverige' } }
    expect(localizedField(item, 'label', 'sv')).toBe('Sverige')
    expect(localizedField(item, 'label', 'de')).toBe('Sweden')
    expect(localizedField({}, 'label', 'sv')).toBe('')
  })

  it('has no lookup for plain links', () => {
    expect(catalogLookup({ source: 'https://example.com' })).toBeNull()
    expect(catalogLookup(null)).toBeNull()
  })

  it('compares with free space only when it is known', () => {
    expect(exceedsFreeSpace(10, 5)).toBe(true)
    expect(exceedsFreeSpace(5, 10)).toBe(false)
    expect(exceedsFreeSpace(10, undefined)).toBe(false)
    expect(exceedsFreeSpace(10, null)).toBe(false)
  })

  it('maps lookup errors to texts', () => {
    expect(lookupErrorKey({ response: { data: { code: 'source_unreachable' } } })).toBe('content.offer.unreachable')
    expect(lookupErrorKey(new Error('x'))).toBeNull()
  })
})
