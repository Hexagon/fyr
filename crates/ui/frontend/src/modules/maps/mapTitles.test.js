import { describe, expect, it } from 'vitest'
import { buildMapTitles, humanizeMapFilename } from './mapTitles.js'

const catalog = [
  { label: 'Sweden', label_i18n: { sv: 'Sverige' }, region: { name: 'sweden' } },
  { label: 'Protomaps CLI' }
]

describe('humanizeMapFilename', () => {
  it('turns file names into words', () => {
    expect(humanizeMapFilename('alps_hiking-guide.v2.pmtiles')).toBe('Alps hiking guide v2')
    expect(humanizeMapFilename('öland.mbtiles')).toBe('Öland')
    expect(humanizeMapFilename('--.pmtiles')).toBe('--.pmtiles')
  })
})

describe('buildMapTitles', () => {
  it('uses the catalog name in the active language, else the file name', () => {
    const files = ['sweden.pmtiles', 'my-area.pmtiles']
    expect([...buildMapTitles(files, catalog, 'sv').values()]).toEqual(['Sverige', 'My area'])
    expect([...buildMapTitles(files, catalog, 'en').values()]).toEqual(['Sweden', 'My area'])
    expect([...buildMapTitles(files, undefined, 'en').values()]).toEqual(['Sweden', 'My area'])
  })

  it('tells maps with the same title apart', () => {
    const titles = buildMapTitles(['sweden.pmtiles', 'sweden.mbtiles', 'alps.pmtiles'], catalog, 'en')
    expect([...titles.values()]).toEqual(['Sweden (sweden.pmtiles)', 'Sweden (sweden.mbtiles)', 'Alps'])
  })
})
