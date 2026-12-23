// Translated labels for place kinds from the server's place index
// (`place_kind` on `kind: "place"` search hits: city, village, lake, peak…).
// Kinds come from map data, so unknown ones fall back to a readable form of
// the raw value. Labels live in the `core` catalogue because both the Maps
// and the Search page show them.

import { t } from '../../i18n/index.js'

const KINDS = [
  { kind: 'continent', labelKey: 'placeKind.continent', icon: 'globe' },
  { kind: 'country', labelKey: 'placeKind.country', icon: 'globe' },
  { kind: 'state', labelKey: 'placeKind.state', icon: 'map' },
  { kind: 'province', labelKey: 'placeKind.province', icon: 'map' },
  { kind: 'region', labelKey: 'placeKind.region', icon: 'map' },
  { kind: 'county', labelKey: 'placeKind.county', icon: 'map' },
  { kind: 'municipality', labelKey: 'placeKind.municipality', icon: 'building' },
  { kind: 'city', labelKey: 'placeKind.city', icon: 'building' },
  { kind: 'town', labelKey: 'placeKind.town', icon: 'home' },
  { kind: 'village', labelKey: 'placeKind.village', icon: 'home' },
  { kind: 'hamlet', labelKey: 'placeKind.hamlet', icon: 'home' },
  { kind: 'suburb', labelKey: 'placeKind.suburb', icon: 'home' },
  { kind: 'borough', labelKey: 'placeKind.borough', icon: 'home' },
  { kind: 'quarter', labelKey: 'placeKind.quarter', icon: 'home' },
  { kind: 'neighbourhood', labelKey: 'placeKind.neighbourhood', icon: 'home' },
  { kind: 'neighborhood', labelKey: 'placeKind.neighbourhood', icon: 'home' },
  { kind: 'locality', labelKey: 'placeKind.locality', icon: 'pin' },
  { kind: 'isolated_dwelling', labelKey: 'placeKind.isolatedDwelling', icon: 'home' },
  { kind: 'farm', labelKey: 'placeKind.farm', icon: 'home' },
  { kind: 'island', labelKey: 'placeKind.island', icon: 'pin' },
  { kind: 'islet', labelKey: 'placeKind.islet', icon: 'pin' },
  { kind: 'archipelago', labelKey: 'placeKind.archipelago', icon: 'pin' },
  { kind: 'ocean', labelKey: 'placeKind.ocean', icon: 'droplet' },
  { kind: 'sea', labelKey: 'placeKind.sea', icon: 'droplet' },
  { kind: 'bay', labelKey: 'placeKind.bay', icon: 'droplet' },
  { kind: 'strait', labelKey: 'placeKind.strait', icon: 'droplet' },
  { kind: 'fjord', labelKey: 'placeKind.fjord', icon: 'droplet' },
  { kind: 'lake', labelKey: 'placeKind.lake', icon: 'droplet' },
  { kind: 'lagoon', labelKey: 'placeKind.lagoon', icon: 'droplet' },
  { kind: 'reservoir', labelKey: 'placeKind.reservoir', icon: 'droplet' },
  { kind: 'pond', labelKey: 'placeKind.pond', icon: 'droplet' },
  { kind: 'river', labelKey: 'placeKind.river', icon: '〰️' },
  { kind: 'stream', labelKey: 'placeKind.stream', icon: '〰️' },
  { kind: 'canal', labelKey: 'placeKind.canal', icon: '〰️' },
  { kind: 'water', labelKey: 'placeKind.water', icon: 'droplet' },
  { kind: 'peak', labelKey: 'placeKind.peak', icon: 'mountain' },
  { kind: 'volcano', labelKey: 'placeKind.volcano', icon: 'mountain' },
  { kind: 'hill', labelKey: 'placeKind.hill', icon: 'mountain' },
  { kind: 'saddle', labelKey: 'placeKind.saddle', icon: 'mountain' },
  { kind: 'ridge', labelKey: 'placeKind.ridge', icon: 'mountain' },
  { kind: 'mountain_range', labelKey: 'placeKind.mountainRange', icon: 'mountain' },
  { kind: 'glacier', labelKey: 'placeKind.glacier', icon: 'mountain' },
  { kind: 'cape', labelKey: 'placeKind.cape', icon: 'pin' },
  { kind: 'park', labelKey: 'placeKind.park', icon: 'tree' },
  { kind: 'national_park', labelKey: 'placeKind.nationalPark', icon: 'tree' },
  { kind: 'nature_reserve', labelKey: 'placeKind.natureReserve', icon: 'tree' },
  { kind: 'protected_area', labelKey: 'placeKind.protectedArea', icon: 'tree' },
  { kind: 'aerodrome', labelKey: 'placeKind.airport', icon: 'plane' },
  { kind: 'airport', labelKey: 'placeKind.airport', icon: 'plane' },
  { kind: 'place', labelKey: 'placeKind.place', icon: 'pin' },
  { kind: 'poi', labelKey: 'placeKind.poi', icon: 'pin' }
]

const BY_KIND = new Map(KINDS.map((entry) => [entry.kind, entry]))

/** "mountain_range" → "Mountain range" (fallback for kinds we do not know). */
export function humanizeKind(kind) {
  const text = String(kind || '').replace(/[_-]+/g, ' ').replace(/\s+/g, ' ').trim()
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : ''
}

/** Translated label for a place kind ('' for none). */
export function placeKindLabel(kind) {
  if (!kind) return ''
  const entry = BY_KIND.get(String(kind))
  return entry ? t(entry.labelKey) : humanizeKind(kind)
}

/** Icon for a place kind. */
export function placeKindIcon(kind) {
  return BY_KIND.get(String(kind || ''))?.icon || 'pin'
}
