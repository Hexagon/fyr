// Minimal FlatGeobuf (https://flatgeobuf.org, format v3) reader that turns a
// whole .fgb file into a GeoJSON FeatureCollection. Only what POI files need:
// the header, skipping the optional packed R-tree index, every feature's
// geometry (2D/3D, all simple and multi types, collections) and properties.
// Written by hand instead of using the `flatgeobuf` package, whose optional
// OpenLayers/GeoTIFF dependencies would add a large install footprint.

const MAGIC = [0x66, 0x67, 0x62, 0x03, 0x66, 0x67, 0x62] // "fgb" 3 "fgb" (patch byte follows)
const NODE_ITEM_BYTES = 40 // packed R-tree node: 4 doubles + u64 offset
const DEFAULT_INDEX_NODE_SIZE = 16

const GEOMETRY = {
  Unknown: 0,
  Point: 1,
  LineString: 2,
  Polygon: 3,
  MultiPoint: 4,
  MultiLineString: 5,
  MultiPolygon: 6,
  GeometryCollection: 7
}

const COLUMN = {
  Byte: 0, UByte: 1, Bool: 2, Short: 3, UShort: 4, Int: 5, UInt: 6, Long: 7,
  ULong: 8, Float: 9, Double: 10, String: 11, Json: 12, DateTime: 13, Binary: 14
}

const utf8 = new TextDecoder('utf-8')

/** FlatBuffers table/vector access on a DataView (little endian, unaligned-safe). */
class Reader {
  constructor (bytes) {
    this.bytes = bytes
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  }

  check (pos, len) {
    if (pos < 0 || pos + len > this.bytes.byteLength) throw new Error('FlatGeobuf file is truncated or damaged')
  }

  u8 (pos) { this.check(pos, 1); return this.view.getUint8(pos) }
  u16 (pos) { this.check(pos, 2); return this.view.getUint16(pos, true) }
  u32 (pos) { this.check(pos, 4); return this.view.getUint32(pos, true) }
  i32 (pos) { this.check(pos, 4); return this.view.getInt32(pos, true) }
  f64 (pos) { this.check(pos, 8); return this.view.getFloat64(pos, true) }

  /** Position of the root table of the flatbuffer that starts at `pos`. */
  root (pos) { return pos + this.u32(pos) }

  /** Absolute position of field `id` in the table at `table`, or 0 when absent. */
  field (table, id) {
    const vtable = table - this.i32(table)
    const vtableSize = this.u16(vtable)
    const entry = 4 + id * 2
    if (entry >= vtableSize) return 0
    const offset = this.u16(vtable + entry)
    return offset ? table + offset : 0
  }

  scalar (table, id, read, fallback) {
    const pos = this.field(table, id)
    return pos ? read.call(this, pos) : fallback
  }

  /** Follow the uoffset stored in field `id` (tables, vectors, strings). */
  ref (table, id) {
    const pos = this.field(table, id)
    return pos ? pos + this.u32(pos) : 0
  }

  /** `{ start, length }` of the vector in field `id`, or null when absent. */
  vector (table, id) {
    const pos = this.ref(table, id)
    return pos ? { start: pos + 4, length: this.u32(pos) } : null
  }

  string (table, id) {
    const vec = this.vector(table, id)
    if (!vec) return null
    this.check(vec.start, vec.length)
    return utf8.decode(this.bytes.subarray(vec.start, vec.start + vec.length))
  }

  doubles (table, id) {
    const vec = this.vector(table, id)
    if (!vec) return null
    this.check(vec.start, vec.length * 8)
    const out = new Array(vec.length)
    for (let i = 0; i < vec.length; i++) out[i] = this.view.getFloat64(vec.start + i * 8, true)
    return out
  }

  uints (table, id) {
    const vec = this.vector(table, id)
    if (!vec) return null
    this.check(vec.start, vec.length * 4)
    const out = new Array(vec.length)
    for (let i = 0; i < vec.length; i++) out[i] = this.view.getUint32(vec.start + i * 4, true)
    return out
  }

  /** Positions of the tables in a vector of tables. */
  tables (table, id) {
    const vec = this.vector(table, id)
    if (!vec) return []
    const out = []
    for (let i = 0; i < vec.length; i++) {
      const slot = vec.start + i * 4
      out.push(slot + this.u32(slot))
    }
    return out
  }
}

const readColumns = (r, table, id) => r.tables(table, id).map((col) => ({
  name: r.string(col, 0) || '',
  type: r.scalar(col, 1, Reader.prototype.u8, COLUMN.Byte)
}))

/** Size in bytes of the packed Hilbert R-tree that follows the header. */
export const packedIndexSize = (featuresCount, nodeSize) => {
  if (!nodeSize || !featuresCount) return 0
  const size = Math.min(Math.max(nodeSize, 2), 65535)
  let n = featuresCount
  let numNodes = n
  do {
    n = Math.ceil(n / size)
    numNodes += n
  } while (n !== 1)
  return numNodes * NODE_ITEM_BYTES
}

const readHeader = (r, pos) => {
  const table = r.root(pos)
  return {
    geometryType: r.scalar(table, 2, Reader.prototype.u8, GEOMETRY.Unknown),
    hasZ: Boolean(r.scalar(table, 3, Reader.prototype.u8, 0)),
    columns: readColumns(r, table, 7),
    // ulong; JavaScript numbers are exact up to 2^53, far beyond any real file.
    featuresCount: Number(r.scalar(table, 8, function (p) { this.check(p, 8); return this.view.getBigUint64(p, true) }, 0n)),
    indexNodeSize: r.scalar(table, 9, Reader.prototype.u16, DEFAULT_INDEX_NODE_SIZE)
  }
}

/** Coordinates of one geometry table as `[[x, y(, z)], …]`. */
const readCoords = (r, geom, hasZ) => {
  const xy = r.doubles(geom, 1) || []
  const z = hasZ ? r.doubles(geom, 2) : null
  const coords = []
  for (let i = 0; i + 1 < xy.length; i += 2) {
    const c = [xy[i], xy[i + 1]]
    if (z && z.length > i / 2) c.push(z[i / 2])
    coords.push(c)
  }
  return coords
}

/** Split coordinates at the `ends` indices (rings or lines); one run when absent. */
const splitAtEnds = (coords, ends) => {
  if (!ends || ends.length === 0) return [coords]
  const parts = []
  let start = 0
  for (const end of ends) {
    parts.push(coords.slice(start, end))
    start = end
  }
  return parts
}

const readGeometry = (r, geom, type, hasZ) => {
  if (!geom) return null
  const ownType = r.scalar(geom, 6, Reader.prototype.u8, GEOMETRY.Unknown)
  const kind = type || ownType
  switch (kind) {
    case GEOMETRY.Point: {
      const [c] = readCoords(r, geom, hasZ)
      return c ? { type: 'Point', coordinates: c } : null
    }
    case GEOMETRY.LineString:
      return { type: 'LineString', coordinates: readCoords(r, geom, hasZ) }
    case GEOMETRY.Polygon:
      return { type: 'Polygon', coordinates: splitAtEnds(readCoords(r, geom, hasZ), r.uints(geom, 0)) }
    case GEOMETRY.MultiPoint:
      return { type: 'MultiPoint', coordinates: readCoords(r, geom, hasZ) }
    case GEOMETRY.MultiLineString:
      return { type: 'MultiLineString', coordinates: splitAtEnds(readCoords(r, geom, hasZ), r.uints(geom, 0)) }
    case GEOMETRY.MultiPolygon: {
      const parts = r.tables(geom, 7)
      if (parts.length) {
        return {
          type: 'MultiPolygon',
          coordinates: parts.map((part) => splitAtEnds(readCoords(r, part, hasZ), r.uints(part, 0)))
        }
      }
      // A multipolygon with a single part may be stored flat.
      return { type: 'MultiPolygon', coordinates: [splitAtEnds(readCoords(r, geom, hasZ), r.uints(geom, 0))] }
    }
    case GEOMETRY.GeometryCollection:
      return {
        type: 'GeometryCollection',
        geometries: r.tables(geom, 7).map((part) => readGeometry(r, part, GEOMETRY.Unknown, hasZ)).filter(Boolean)
      }
    default:
      // Curves, TINs and other exotic types have no GeoJSON equivalent.
      return null
  }
}

const readProperties = (r, start, length, columns) => {
  const props = {}
  const end = start + length
  let pos = start
  while (pos + 2 <= end) {
    const column = columns[r.u16(pos)]
    pos += 2
    if (!column) throw new Error('FlatGeobuf feature refers to an unknown column')
    const v = r.view
    switch (column.type) {
      case COLUMN.Byte: r.check(pos, 1); props[column.name] = v.getInt8(pos); pos += 1; break
      case COLUMN.UByte: props[column.name] = r.u8(pos); pos += 1; break
      case COLUMN.Bool: props[column.name] = Boolean(r.u8(pos)); pos += 1; break
      case COLUMN.Short: r.check(pos, 2); props[column.name] = v.getInt16(pos, true); pos += 2; break
      case COLUMN.UShort: props[column.name] = r.u16(pos); pos += 2; break
      case COLUMN.Int: props[column.name] = r.i32(pos); pos += 4; break
      case COLUMN.UInt: props[column.name] = r.u32(pos); pos += 4; break
      case COLUMN.Long: r.check(pos, 8); props[column.name] = Number(v.getBigInt64(pos, true)); pos += 8; break
      case COLUMN.ULong: r.check(pos, 8); props[column.name] = Number(v.getBigUint64(pos, true)); pos += 8; break
      case COLUMN.Float: r.check(pos, 4); props[column.name] = v.getFloat32(pos, true); pos += 4; break
      case COLUMN.Double: props[column.name] = r.f64(pos); pos += 8; break
      case COLUMN.String:
      case COLUMN.DateTime:
      case COLUMN.Json:
      case COLUMN.Binary: {
        const len = r.u32(pos)
        pos += 4
        r.check(pos, len)
        const raw = r.bytes.subarray(pos, pos + len)
        pos += len
        if (column.type === COLUMN.Binary) break // not representable in GeoJSON properties
        const text = utf8.decode(raw)
        if (column.type === COLUMN.Json) {
          try { props[column.name] = JSON.parse(text) } catch { props[column.name] = text }
        } else {
          props[column.name] = text
        }
        break
      }
      default:
        throw new Error(`Unsupported FlatGeobuf column type ${column.type}`)
    }
  }
  return props
}

/** True when `bytes` starts with the FlatGeobuf v3 magic. */
export const isFlatGeobufBytes = (bytes) => MAGIC.every((b, i) => bytes[i] === b)

/**
 * Decode a complete FlatGeobuf file into a GeoJSON FeatureCollection.
 * Throws on files that are not FlatGeobuf or are truncated.
 * @param {ArrayBuffer|Uint8Array} input
 */
export const decodeFlatGeobuf = (input) => {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input)
  if (bytes.byteLength < 12 || !isFlatGeobufBytes(bytes)) throw new Error('Not a FlatGeobuf file')
  const r = new Reader(bytes)
  const headerSize = r.u32(8)
  const header = readHeader(r, 12)
  let pos = 12 + headerSize + packedIndexSize(header.featuresCount, header.indexNodeSize)

  const features = []
  while (pos + 4 <= bytes.byteLength) {
    const size = r.u32(pos)
    if (size === 0) break
    const table = r.root(pos + 4)
    const columns = r.vector(table, 2) ? readColumns(r, table, 2) : header.columns
    const props = r.vector(table, 1)
    features.push({
      type: 'Feature',
      geometry: readGeometry(r, r.ref(table, 0), header.geometryType, header.hasZ),
      properties: props ? readProperties(r, props.start, props.length, columns) : {}
    })
    pos += 4 + size
  }
  return { type: 'FeatureCollection', features }
}
