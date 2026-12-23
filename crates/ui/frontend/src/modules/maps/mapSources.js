// Attach a PMTiles or MBTiles archive to a MapLibre map as the base source.
// Works on any object with the MapLibre addSource/addLayer API, so it can be
// unit-tested with a fake map.

import { PMTiles } from 'pmtiles'
import {
  buildMapDataUrl,
  getMapFormat,
  mbtilesMetadataUrl,
  mbtilesTileUrl,
  isVectorTileFormat,
  parseMbtilesVectorLayers
} from './mapFiles.js'
import { MAP_SOURCE_ID, buildVectorLayers } from './style.js'

const addVectorLayers = (map, availableLayers, labelLanguage) => {
  const { layers, skipped, mapping } = buildVectorLayers(availableLayers, MAP_SOURCE_ID, { labelLanguage })
  console.log('Vector schema mapping:', { availableLayers, ...mapping })
  for (const def of skipped) {
    console.warn(`Skipping layer '${def.id}', missing source-layer '${def.layer}'`)
  }

  let layersAdded = 0
  for (const layer of layers) {
    try {
      map.addLayer(layer)
      layersAdded++
    } catch (error) {
      console.warn(`Layer add failed for '${layer.id}': ${error.message}`)
    }
  }
  console.log(`Vector layers added: ${layersAdded}`)
}

const addRasterLayer = (map) => {
  map.addLayer({
    id: 'raster-layer',
    type: 'raster',
    source: MAP_SOURCE_ID,
    paint: { 'raster-opacity': 1 }
  })
}

export const getPmtilesDiagnostics = async (url, PMTilesImpl = PMTiles) => {
  const archive = new PMTilesImpl(url)
  const header = await archive.getHeader()
  const metadata = await archive.getMetadata()
  const vectorLayers = Array.isArray(metadata?.vector_layers)
    ? metadata.vector_layers.map((layer) => layer.id)
    : []
  console.log('PMTiles diagnostics:', {
    url,
    tileType: header.tileType,
    minZoom: header.minZoom,
    maxZoom: header.maxZoom,
    vectorLayers
  })
  return { header, vectorLayers, attribution: metadata?.attribution }
}

// The credit an archive carries (OpenStreetMap maps must show one). MapLibre
// sanitizes the HTML before it is shown.
const attributionOption = (attribution) =>
  (typeof attribution === 'string' && attribution.trim() ? { attribution } : {})

// PMTiles tile type 6 is MapLibre Tile (MLT); MapLibre must be told to decode it.
const PMTILES_MLT = 6

const tryVector = (map, pmtilesUrl, header, availableLayers, labelLanguage, attribution) => {
  try {
    const source = {
      type: 'vector',
      url: pmtilesUrl,
      minzoom: header?.minZoom ?? 0,
      maxzoom: header?.maxZoom ?? 28,
      ...attributionOption(attribution)
    }
    if (header?.tileType === PMTILES_MLT) source.encoding = 'mlt'
    map.addSource(MAP_SOURCE_ID, source)
    addVectorLayers(map, availableLayers || [], labelLanguage)
    return 'vector'
  } catch (error) {
    console.warn(`Vector load failed: ${error.message}`)
    return null
  }
}

const tryRaster = (map, pmtilesUrl, header, attribution) => {
  try {
    map.addSource(MAP_SOURCE_ID, {
      type: 'raster',
      url: pmtilesUrl,
      tileSize: 256,
      minzoom: header?.minZoom ?? 0,
      maxzoom: header?.maxZoom ?? 22,
      ...attributionOption(attribution)
    })
    addRasterLayer(map)
    return 'raster'
  } catch (error) {
    console.warn(`Raster load failed: ${error.message}`)
    return null
  }
}

/** Parse an MBTiles `minzoom`/`maxzoom` metadata value (stored as text). */
const zoomFrom = (value, fallback) => {
  const n = Number.parseInt(value, 10)
  return Number.isFinite(n) && n >= 0 && n <= 30 ? n : fallback
}

/**
 * Zoom range of an MBTiles archive from its metadata. The source's maxzoom
 * must be the archive's real maxzoom: MapLibre then over-zooms the deepest
 * tiles instead of requesting tiles that do not exist (a blank map when
 * zooming in past, say, z12 of a raster archive).
 */
export const mbtilesZoomRange = (meta, vector) => {
  const minzoom = zoomFrom(meta?.minzoom, 0)
  const maxzoom = zoomFrom(meta?.maxzoom, vector ? 14 : 19)
  return maxzoom >= minzoom ? { minzoom, maxzoom } : { minzoom: 0, maxzoom }
}

const loadMbtiles = async (map, filename, fetchImpl, labelLanguage) => {
  try {
    let meta = null
    try {
      const res = await fetchImpl(mbtilesMetadataUrl(filename))
      if (res.ok) meta = await res.json()
    } catch (_) { /* use default */ }
    const tileFormat = meta?.format || 'png'
    const tileUrl = mbtilesTileUrl(filename)

    if (isVectorTileFormat(tileFormat)) {
      map.addSource(MAP_SOURCE_ID, { type: 'vector', tiles: [tileUrl], ...mbtilesZoomRange(meta, true), ...attributionOption(meta?.attribution) })
      addVectorLayers(map, parseMbtilesVectorLayers(meta), labelLanguage)
      return 'vector'
    }
    map.addSource(MAP_SOURCE_ID, { type: 'raster', tiles: [tileUrl], tileSize: 256, ...mbtilesZoomRange(meta, false), ...attributionOption(meta?.attribution) })
    addRasterLayer(map)
    return 'raster'
  } catch (error) {
    console.warn(`MBTiles load failed: ${error.message}`)
    return null
  }
}

/**
 * Load the archive `filename` into `map` as source MAP_SOURCE_ID.
 * PMTiles tile types 1/6 (MVT/MLT) load as vector, 2–5 (PNG/JPEG/WebP/AVIF)
 * as raster, with the other mode as fallback. MBTiles use the tile endpoint.
 * `labelLanguage` (e.g. 'sv') picks the `name:<lang>` label before the local name.
 * @returns {Promise<'vector'|'raster'|null>} the render mode, or null when nothing could be loaded.
 */
export const loadMapSource = async (map, filename, {
  origin = globalThis.location?.origin,
  fetchImpl = (...args) => globalThis.fetch(...args),
  diagnostics = getPmtilesDiagnostics,
  labelLanguage = 'en'
} = {}) => {
  if (getMapFormat(filename) === 'mbtiles') return loadMbtiles(map, filename, fetchImpl, labelLanguage)

  const rawUrl = buildMapDataUrl(filename, origin)
  const pmtilesUrl = `pmtiles://${rawUrl}`
  let header = null
  let vectorLayers = []
  let tileType = null
  let attribution
  try {
    const d = await diagnostics(rawUrl)
    header = d.header
    vectorLayers = d.vectorLayers
    tileType = d.header?.tileType
    attribution = d.attribution
  } catch (diagError) {
    console.warn(`PMTiles diagnostics failed, using fallback loading: ${diagError.message}`)
  }

  if (tileType === 1 || tileType === 6) {
    return tryVector(map, pmtilesUrl, header, vectorLayers, labelLanguage, attribution) || tryRaster(map, pmtilesUrl, header, attribution)
  }
  if (tileType >= 2 && tileType <= 5) {
    return tryRaster(map, pmtilesUrl, header, attribution) || tryVector(map, pmtilesUrl, header, vectorLayers, labelLanguage, attribution)
  }
  return tryVector(map, pmtilesUrl, header, vectorLayers, labelLanguage, attribution) || tryRaster(map, pmtilesUrl, header, attribution)
}
