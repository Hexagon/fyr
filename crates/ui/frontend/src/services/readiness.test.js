import { describe, expect, it } from 'vitest'
import { buildReadinessChecklist } from './readiness.js'

describe('buildReadinessChecklist', () => {
  it('marks everything to do on an empty install', () => {
    const items = buildReadinessChecklist({ maps: 0, books: 0, poi: 0, models: 0 }, false)
    expect(items.map((i) => i.id)).toEqual(['map', 'reference', 'location', 'poi', 'assistant'])
    expect(items.every((i) => !i.done)).toBe(true)
    expect(items.filter((i) => i.optional).map((i) => i.id)).toEqual(['poi', 'assistant'])
  })

  it('ticks items from content counts and saved location', () => {
    const items = buildReadinessChecklist({ maps: 2, books: 0, models: 1 }, true)
    const done = Object.fromEntries(items.map((i) => [i.id, i.done]))
    expect(done).toEqual({ map: true, reference: false, location: true, poi: false, assistant: true })
  })

  it('tolerates a missing status payload', () => {
    expect(buildReadinessChecklist(undefined, false).some((i) => i.done)).toBe(false)
  })

  it('links each item to the place that fixes it', () => {
    const byId = Object.fromEntries(buildReadinessChecklist({}, false).map((i) => [i.id, i.to]))
    expect(byId.map).toBe('/content?category=maps')
    expect(byId.location).toBe('/settings')
  })
})
