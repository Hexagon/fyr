// Curated catalog entries: translations and what their download button does.
//
// An entry downloads in one of three ways: a fixed `download_url`, the newest
// edition of a Kiwix archive (`kiwix`), or a region cut out of the world map
// (`region`). The last two are looked up first so the user sees the size.

/** Text in the UI language, falling back to the entry's own text. */
export const localizedField = (item, field, locale) =>
  String(item?.[`${field}_i18n`]?.[locale] || item?.[field] || '')

/** Lookup request for `POST /api/catalog/lookup`, or `null`. */
export const catalogLookup = (item) => {
  if (item?.kiwix?.name && item.kiwix.file) {
    return { kind: 'kiwix', name: item.kiwix.name, file: item.kiwix.file }
  }
  if (Array.isArray(item?.region?.bbox) && item.region.name) {
    return { kind: 'map', bbox: item.region.bbox, max_zoom: item.region.max_zoom }
  }
  return null
}

/** True when `size` cannot fit; unknown free space never blocks. */
export const exceedsFreeSpace = (size, freeBytes) =>
  Number.isFinite(freeBytes) && Number(size) > freeBytes

/** Translation key for a failed lookup, or `null` for other errors. */
export const lookupErrorKey = (error) => ({
  source_unreachable: 'content.offer.unreachable',
  source_changed: 'content.offer.changed'
})[error?.response?.data?.code] || null
