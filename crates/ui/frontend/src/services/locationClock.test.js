import { describe, expect, it } from 'vitest'
import { daylightLeft, estimateTimeZoneOffsetMinutes, getLocationClock } from './locationClock.js'

describe('locationClock', () => {
  it('estimates solar time zone offsets from longitude', () => {
    expect(estimateTimeZoneOffsetMinutes(0)).toBe(0)
    expect(estimateTimeZoneOffsetMinutes(15)).toBe(60)
    expect(estimateTimeZoneOffsetMinutes(-75)).toBe(-300)
  })

  it('falls back to system mode without a location', () => {
    const clock = getLocationClock(new Date('2026-06-21T12:00:00Z'), null)
    expect(clock.mode).toBe('system')
    expect(clock.sunriseText).toBeNull()
  })

  it('computes sunrise before sunset for a mid-latitude summer day', () => {
    const clock = getLocationClock(new Date('2026-06-21T12:00:00Z'), { latitude: 59.33, longitude: 18.07 })
    expect(clock.mode).toBe('location')
    expect(clock.sunriseText).toMatch(/^\d{2}:\d{2}$/)
    expect(clock.sunsetText).toMatch(/^\d{2}:\d{2}$/)
    expect(clock.sunriseText < clock.sunsetText).toBe(true)
  })

  it('reports sunrise and sunset in the same local offset as the clock', () => {
    // Stockholm, late November: sunrise ~07:10 UTC and sunset ~14:00 UTC,
    // i.e. ~08:10 / ~15:00 at the estimated UTC+1 the clock displays.
    const clock = getLocationClock(new Date('2026-11-28T10:00:00Z'), { latitude: 59.33, longitude: 18.07 })
    expect(clock.offsetMinutes).toBe(60)
    expect(clock.sunriseText).toBe('08:10')
    expect(clock.sunsetText).toBe('15:00')
    expect(clock.daylightLeftMinutes).toBe(240)
  })

  it('has no daylight figure without a location or during polar night', () => {
    expect(getLocationClock(new Date('2026-06-21T12:00:00Z'), null).daylightLeftMinutes).toBeNull()
    const polar = getLocationClock(new Date('2026-12-21T12:00:00Z'), { latitude: 78.22, longitude: 15.65 })
    expect(polar.sunriseText).toBeNull()
    expect(polar.daylightLeftMinutes).toBeNull()
  })

  it('counts daylight left only between sunrise and sunset', () => {
    expect(daylightLeft(600, 480, 900)).toBe(300)
    expect(daylightLeft(400, 480, 900)).toBe(0)
    expect(daylightLeft(950, 480, 900)).toBe(0)
    expect(daylightLeft(600, null, 900)).toBeNull()
  })
})
