import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { decodeFlatGeobuf, packedIndexSize } from './flatgeobuf.js'
import { flatGeobufToGeoJSON } from './poi.js'

// Fixtures written by GDAL 3.12 (the reference FlatGeobuf writer) with its
// default packed R-tree index, so features are in Hilbert order.
const here = dirname(fileURLToPath(import.meta.url))
const fixture = (name) => new Uint8Array(readFileSync(join(here, 'fixtures', name)))
const byName = (fc) => Object.fromEntries(fc.features.map((f) => [f.properties.name, f]))

describe('decodeFlatGeobuf', () => {
  it('reads mixed geometry types and typed properties', () => {
    const fc = decodeFlatGeobuf(fixture('mixed.fgb'))
    expect(fc.type).toBe('FeatureCollection')
    expect(fc.features).toHaveLength(6)
    const f = byName(fc)
    expect(f['Café ✓'].geometry).toEqual({ type: 'Point', coordinates: [18.07, 59.33] })
    expect(f['Café ✓'].properties).toMatchObject({ count: 1, big: 2 ** 40, ratio: 0.5, flag: true })
    expect(String(f['Café ✓'].properties.day)).toMatch(/^2026-12-16/)
    expect(f.b.geometry).toEqual({ type: 'LineString', coordinates: [[10, 60], [11, 60.5], [12, 61]] })
    expect(f.b.properties).toMatchObject({ count: -2, flag: false })
    expect(f.c.geometry).toEqual({
      type: 'Polygon',
      coordinates: [
        [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]],
        [[1, 1], [2, 1], [2, 2], [1, 2], [1, 1]]
      ]
    })
    expect(f.d.geometry.type).toBe('MultiPolygon')
    expect(f.d.geometry.coordinates).toHaveLength(2)
    expect(f.d.geometry.coordinates[1]).toHaveLength(2) // second part has a hole
    expect(f.e.geometry).toEqual({ type: 'MultiLineString', coordinates: [[[0, 0], [1, 1]], [[2, 2], [3, 3], [4, 4]]] })
    expect(f.f.geometry).toEqual({ type: 'MultiPoint', coordinates: [[1, 2], [3, 4]] })
    expect(f.f.properties.big).toBe(-5)
  })

  it('reads 3D points and skips null properties', () => {
    const fc = decodeFlatGeobuf(fixture('points3d.fgb'))
    expect(fc.features).toHaveLength(40)
    const p1 = fc.features.find((x) => x.properties.name === 'P1')
    expect(p1.geometry.coordinates[0]).toBeCloseTo(10.1)
    expect(p1.geometry.coordinates[1]).toBeCloseTo(59.01)
    expect(p1.geometry.coordinates[2]).toBe(101)
    expect(fc.features.filter((x) => !('name' in x.properties))).toHaveLength(14)
  })

  it('computes the packed R-tree size like the reference implementation', () => {
    expect(packedIndexSize(0, 16)).toBe(0)
    expect(packedIndexSize(10, 0)).toBe(0)
    expect(packedIndexSize(1, 16)).toBe(2 * 40)
    expect(packedIndexSize(40, 16)).toBe((40 + 3 + 1) * 40)
  })

  it('rejects non-FlatGeobuf and truncated input', () => {
    expect(() => decodeFlatGeobuf(new TextEncoder().encode('{"type":"FeatureCollection"}'))).toThrow(/Not a FlatGeobuf/)
    const bytes = fixture('mixed.fgb')
    expect(() => decodeFlatGeobuf(bytes.subarray(0, bytes.length - 20))).toThrow()
  })

  it('is what the POI loader uses for .fgb files', async () => {
    const bytes = fixture('mixed.fgb')
    const fc = await flatGeobufToGeoJSON(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength))
    expect(fc.features).toHaveLength(6)
  })
})
