import { beforeEach, describe, expect, it, vi } from 'vitest'
import { loadMapSource, mbtilesZoomRange } from './mapSources.js'
import { MAP_SOURCE_ID } from './style.js'

const fakeMap = () => {
  const map = { sources: {}, layers: [] }
  map.addSource = vi.fn((id, spec) => {
    if (map.sources[id]) throw new Error(`Source ${id} already exists`)
    map.sources[id] = spec
  })
  map.addLayer = vi.fn((layer) => { map.layers.push(layer) })
  return map
}

const jsonResponse = (body, ok = true) => ({ ok, json: async () => body })

beforeEach(() => {
  vi.spyOn(console, 'log').mockImplementation(() => {})
  vi.spyOn(console, 'warn').mockImplementation(() => {})
})

describe('loadMapSource: PMTiles', () => {
  const origin = 'http://fyr.local'

  it('loads vector tilesets (tileType 1) with the advertised layers', async () => {
    const map = fakeMap()
    const diagnostics = vi.fn(async () => ({ header: { tileType: 1, minZoom: 0, maxZoom: 14 }, vectorLayers: ['water', 'roads'] }))
    expect(await loadMapSource(map, 'se.pmtiles', { origin, diagnostics })).toBe('vector')
    expect(diagnostics).toHaveBeenCalledWith('http://fyr.local/data/maps/se.pmtiles')
    expect(map.sources[MAP_SOURCE_ID]).toEqual({ type: 'vector', url: 'pmtiles://http://fyr.local/data/maps/se.pmtiles', minzoom: 0, maxzoom: 14 })
    expect(map.layers.length).toBeGreaterThan(0)
    expect(map.layers.every((l) => ['water', 'roads'].includes(l['source-layer']))).toBe(true)
  })

  it('loads raster tilesets (tileType 2–5)', async () => {
    for (const tileType of [2, 3, 4, 5]) {
      const map = fakeMap()
      const diagnostics = async () => ({ header: { tileType, minZoom: 0, maxZoom: 9 }, vectorLayers: [] })
      expect(await loadMapSource(map, 'r.pmtiles', { origin, diagnostics })).toBe('raster')
      expect(map.sources[MAP_SOURCE_ID]).toMatchObject({ type: 'raster', tileSize: 256, maxzoom: 9 })
      expect(map.layers.map((l) => l.id)).toEqual(['raster-layer'])
    }
  })

  it('falls back to vector when diagnostics fail', async () => {
    const map = fakeMap()
    const diagnostics = async () => { throw new Error('range requests unsupported') }
    expect(await loadMapSource(map, 'x.pmtiles', { origin, diagnostics })).toBe('vector')
    expect(map.sources[MAP_SOURCE_ID]).toMatchObject({ type: 'vector', maxzoom: 28 })
  })

  it('returns null when nothing can be added', async () => {
    const map = fakeMap()
    map.addSource = vi.fn(() => { throw new Error('nope') })
    const diagnostics = async () => ({ header: { tileType: 1 }, vectorLayers: [] })
    expect(await loadMapSource(map, 'x.pmtiles', { origin, diagnostics })).toBeNull()
  })
})

describe('loadMapSource: MBTiles', () => {
  it('loads raster MBTiles through the tile endpoint', async () => {
    const map = fakeMap()
    const fetchImpl = vi.fn(async () => jsonResponse({ format: 'jpg' }))
    expect(await loadMapSource(map, 'a b.mbtiles', { fetchImpl })).toBe('raster')
    expect(fetchImpl).toHaveBeenCalledWith('/api/maps/tiles/a%20b.mbtiles/metadata')
    expect(map.sources[MAP_SOURCE_ID]).toEqual({ type: 'raster', tiles: ['/api/maps/tiles/a%20b.mbtiles/{z}/{x}/{y}'], tileSize: 256, minzoom: 0, maxzoom: 19 })
  })

  it('loads vector MBTiles and filters layers from the json metadata row', async () => {
    const map = fakeMap()
    const fetchImpl = async () => jsonResponse({ format: 'pbf', json: JSON.stringify({ vector_layers: [{ id: 'transportation' }] }) })
    expect(await loadMapSource(map, 'omt.mbtiles', { fetchImpl })).toBe('vector')
    expect(map.sources[MAP_SOURCE_ID].type).toBe('vector')
    expect(map.layers.length).toBeGreaterThan(0)
    expect(map.layers.every((l) => l['source-layer'] === 'transportation')).toBe(true)
  })

  it('defaults to raster PNG when metadata is unavailable', async () => {
    const map = fakeMap()
    const fetchImpl = async () => { throw new Error('offline') }
    expect(await loadMapSource(map, 'x.mbtiles', { fetchImpl })).toBe('raster')
    const map2 = fakeMap()
    expect(await loadMapSource(map2, 'x.mbtiles', { fetchImpl: async () => jsonResponse({}, false) })).toBe('raster')
  })

  it('uses the archive zoom range so MapLibre over-zooms past maxzoom', async () => {
    const map = fakeMap()
    const fetchImpl = async () => jsonResponse({ format: 'png', minzoom: '3', maxzoom: '12' })
    expect(await loadMapSource(map, 'topo.mbtiles', { fetchImpl })).toBe('raster')
    expect(map.sources[MAP_SOURCE_ID]).toMatchObject({ minzoom: 3, maxzoom: 12 })

    const vector = fakeMap()
    const vectorFetch = async () => jsonResponse({ format: 'pbf', maxzoom: '15' })
    expect(await loadMapSource(vector, 'city.mbtiles', { fetchImpl: vectorFetch })).toBe('vector')
    expect(vector.sources[MAP_SOURCE_ID]).toMatchObject({ minzoom: 0, maxzoom: 15 })
  })
})

describe('mbtilesZoomRange', () => {
  it('falls back to defaults for missing or invalid values', () => {
    expect(mbtilesZoomRange(null, true)).toEqual({ minzoom: 0, maxzoom: 14 })
    expect(mbtilesZoomRange({}, false)).toEqual({ minzoom: 0, maxzoom: 19 })
    expect(mbtilesZoomRange({ minzoom: 'x', maxzoom: '99' }, false)).toEqual({ minzoom: 0, maxzoom: 19 })
    expect(mbtilesZoomRange({ minzoom: '10', maxzoom: '4' }, true)).toEqual({ minzoom: 0, maxzoom: 4 })
  })
})

describe('loadMapSource: options', () => {
  it('decodes MapLibre Tile (MLT) PMTiles archives', async () => {
    const map = fakeMap()
    const diagnostics = async () => ({ header: { tileType: 6, minZoom: 0, maxZoom: 14 }, vectorLayers: ['water'] })
    expect(await loadMapSource(map, 'mlt.pmtiles', { origin: 'http://fyr.local', diagnostics })).toBe('vector')
    expect(map.sources[MAP_SOURCE_ID]).toMatchObject({ type: 'vector', encoding: 'mlt' })
  })

  it('labels in the requested language before the local name', async () => {
    const map = fakeMap()
    const diagnostics = async () => ({ header: { tileType: 1 }, vectorLayers: ['places'] })
    await loadMapSource(map, 'se.pmtiles', { origin: 'http://fyr.local', diagnostics, labelLanguage: 'sv' })
    const places = map.layers.find((l) => l.id === 'place-name-layer')
    expect(places.layout['text-field']).toEqual(['coalesce', ['get', 'name:sv'], ['get', 'name_sv'], ['get', 'name']])
  })

  it('passes on the credit the archive carries', async () => {
    const attribution = '<a href="https://www.openstreetmap.org/copyright">&copy; OpenStreetMap</a>'
    for (const tileType of [1, 2]) {
      const map = fakeMap()
      const diagnostics = async () => ({ header: { tileType }, vectorLayers: ['water'], attribution })
      await loadMapSource(map, 'se.pmtiles', { origin: 'http://fyr.local', diagnostics })
      expect(map.sources[MAP_SOURCE_ID].attribution).toBe(attribution)
    }
    for (const format of ['pbf', 'png']) {
      const map = fakeMap()
      await loadMapSource(map, 'se.mbtiles', { fetchImpl: async () => jsonResponse({ format, attribution }) })
      expect(map.sources[MAP_SOURCE_ID].attribution).toBe(attribution)
    }
  })
})
