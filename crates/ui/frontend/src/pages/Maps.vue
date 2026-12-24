<template>
  <div class="maps-page">
    <div class="maps-container">
      <div id="map" class="map-canvas"></div>

      <div v-if="mapsError || mapsLoading || maps.length" class="overlay overlay-selector" :class="{ collapsed: !showSelector }">
        <button
          class="overlay-toggle"
          :aria-label="showSelector ? t('maps.panels.hideSelector') : t('maps.panels.showSelector')"
          :aria-expanded="String(showSelector)"
          aria-controls="maps-selector-panel"
          @click="showSelector = !showSelector"
          :title="showSelector ? t('maps.panels.hideMaps') : t('maps.panels.showMaps')"
        >
          <Icon :name="showSelector ? 'close' : 'map'" :size="18" />
        </button>
        <div id="maps-selector-panel" v-show="showSelector" class="overlay-content">
          <h3>{{ t('maps.available') }}</h3>
          <p v-if="mapsError" class="error-state">{{ mapsError }}</p>
          <div v-else-if="mapsLoading" class="status-state">{{ t('maps.loading') }}</div>
          <div v-else class="maps-list">
            <button
              v-for="map in sortedMaps"
              :key="map.filename"
              @click="selectMap(map)"
              class="map-item"
              :class="{ active: selectedMap?.filename === map.filename }"
              :title="map.filename"
            >
              <span class="map-name">{{ mapTitle(map.filename) }}</span>
              <span class="map-size">{{ formatBytes(map.size) }}</span>
            </button>
          </div>
        </div>
      </div>

      <div v-if="selectedMap" class="overlay overlay-layers" :class="{ collapsed: !showLayers }">
        <button
          class="overlay-toggle"
          :aria-label="showLayers ? t('maps.panels.hideLayersPanel') : t('maps.panels.showLayersPanel')"
          :aria-expanded="String(showLayers)"
          aria-controls="maps-layers-panel"
          @click="showLayers = !showLayers"
          :title="showLayers ? t('maps.panels.hideLayers') : t('maps.panels.showLayers')"
        >
          <Icon :name="showLayers ? 'close' : 'layers'" :size="18" />
        </button>
        <div id="maps-layers-panel" v-show="showLayers" class="overlay-content">
          <h3>{{ t('maps.layers.title') }}</h3>
          <p class="overlay-meta" v-if="renderMode === 'raster'">
            {{ t('maps.layers.rasterNotice') }}
          </p>
          <div class="layer-toggles">
            <label
              v-for="toggle in layerToggles"
              :key="toggle.group"
              class="layer-toggle"
              :class="{ disabled: !isVectorMode }"
            >
              <input
                type="checkbox"
                :disabled="!isVectorMode"
                v-model="layerVisibility[toggle.group]"
                @change="toggleLayer(toggle.group)"
              >
              <span class="layer-name">{{ t(toggle.labelKey) }}</span>
            </label>
          </div>
        </div>
      </div>

      <div v-if="selectedMap" class="overlay overlay-info" :class="{ collapsed: !showInfo }">
        <button
          class="overlay-toggle"
          :aria-label="showInfo ? t('maps.panels.hideInfoPanel') : t('maps.panels.showInfoPanel')"
          :aria-expanded="String(showInfo)"
          aria-controls="maps-info-panel"
          @click="showInfo = !showInfo"
          :title="showInfo ? t('maps.panels.hideInfo') : t('maps.panels.showInfo')"
        >
          <Icon :name="showInfo ? 'close' : 'info'" :size="18" />
        </button>
        <div id="maps-info-panel" v-show="showInfo" class="overlay-content">
          <h3>{{ mapTitle(selectedMap.filename) }}</h3>
          <p class="overlay-meta">{{ t('maps.info.file', { file: selectedMap.path || selectedMap.filename }) }}</p>
          <p class="overlay-meta">{{ t('maps.info.size', { size: formatBytes(selectedMap.size) }) }}</p>
          <p class="overlay-meta">{{ t('maps.info.added', { date: new Date(selectedMap.modified).toLocaleDateString(locale) }) }}</p>
          <p class="overlay-meta">{{ t('maps.info.mode', { mode: renderModeLabel }) }}</p>
          <p v-if="selectedMapBounds" class="overlay-meta">
            {{ t('maps.info.coverage', { bounds: formatBoundsText(selectedMapBounds) }) }}
          </p>
        </div>
      </div>

      <div v-if="!selectedMap" class="empty-view">
        <p v-if="mapsLoading">{{ t('maps.loading') }}</p>
        <p v-else-if="maps.length">{{ t('maps.selectMap') }}</p>
        <div v-else-if="!mapsError" class="no-maps">
          <Icon name="map" :size="40" />
          <h3>{{ t('maps.empty.title') }}</h3>
          <template v-if="canEdit">
            <p>{{ t('maps.empty.admin') }}</p>
            <router-link class="no-maps-action" to="/content?category=maps">{{ t('maps.empty.add') }}</router-link>
          </template>
          <p v-else-if="authState.loaded">{{ t('maps.empty.guest') }}</p>
        </div>
      </div>

      <div v-if="mapError" class="map-error-banner">{{ mapError }}</div>

      <div v-if="selectedMap" class="overlay overlay-tools" :class="{ collapsed: !showTools }">
        <button
          class="overlay-toggle"
          :aria-label="showTools ? t('maps.panels.hideToolsPanel') : t('maps.panels.showToolsPanel')"
          :aria-expanded="String(showTools)"
          aria-controls="maps-tools-panel"
          @click="showTools = !showTools"
          :title="showTools ? t('maps.panels.hideTools') : t('maps.panels.showTools')"
        >
          <Icon :name="showTools ? 'close' : 'wrench'" :size="18" />
        </button>
        <div id="maps-tools-panel" v-show="showTools" class="overlay-content">
          <h3>{{ t('nav.tools') }}</h3>

          <div class="tool-group place-search">
            <form class="goto-row" role="search" @submit.prevent="submitPlaceSearch">
              <input
                ref="placeInput"
                v-model="placeQuery"
                type="text"
                inputmode="search"
                class="poi-input"
                :placeholder="t('maps.search.placeholder')"
                :aria-label="t('maps.search.label')"
                :title="t('maps.search.title')"
                autocomplete="off"
                spellcheck="false"
                enterkeyhint="search"
                @input="onPlaceInput"
                @keydown="onPlaceKeydown"
              />
              <button class="tool-btn-secondary" type="submit" :disabled="!placeQuery.trim()">{{ t('maps.search.go') }}</button>
              <button
                v-if="placeQuery"
                class="tool-btn-icon"
                type="button"
                @click="clearPlaceSearch"
                :title="t('maps.search.clear')"
                :aria-label="t('maps.search.clear')"
              ><Icon name="close" :size="14" /></button>
            </form>
            <p v-if="placeState.status === 'loading'" class="tool-hint" role="status">{{ t('maps.search.searching') }}</p>
            <p v-else-if="placeState.status === 'short'" class="tool-hint">{{ t('maps.search.tooShort', { count: MIN_PLACE_QUERY_CHARS }) }}</p>
            <p v-else-if="placeState.status === 'error'" class="tool-error" role="alert">{{ t('maps.search.error') }}</p>
            <template v-else-if="placeState.status === 'done'">
              <ul v-if="placeState.results.length" class="place-results" :aria-label="t('maps.search.results')">
                <li v-for="(result, index) in placeState.results" :key="result.id">
                  <button
                    type="button"
                    class="place-result"
                    :class="{ active: index === placeActive }"
                    @click="choosePlace(result)"
                    @mousemove="placeActive = index"
                  >
                    <Icon :name="result.icon" :size="16" class="place-result-icon" />
                    <span class="place-result-text">
                      <span class="place-result-title">{{ result.title }}</span>
                      <span class="place-result-detail">{{ result.detail }}</span>
                    </span>
                  </button>
                </li>
              </ul>
              <template v-else>
                <p class="tool-hint" role="status">{{ t('maps.search.none', { query: placeState.query }) }}</p>
                <p class="tool-hint">{{ t('maps.search.hint') }}</p>
              </template>
            </template>
          </div>

          <div class="tool-group">
            <button
              class="tool-btn"
              :class="{ loading: locating }"
              :disabled="locating"
              @click="centerOnUserLocation"
              :title="t('maps.tools.myLocationHint')"
            >
              <Icon name="locate" :size="16" />
              {{ locating ? t('maps.tools.locating') : t('maps.tools.myLocation') }}
            </button>
            <p v-if="locationError" class="tool-error">{{ locationError }}</p>
          </div>

          <div class="tool-group">
            <form class="goto-row" @submit.prevent="goToCoordinate">
              <input
                v-model="gotoInput"
                class="poi-input"
                :placeholder="t('maps.goto.placeholder')"
                :aria-label="t('maps.goto.label')"
                autocomplete="off"
                spellcheck="false"
              />
              <button class="tool-btn-secondary" type="submit" :disabled="!gotoInput.trim()">{{ t('maps.goto.go') }}</button>
            </form>
            <p v-if="gotoError" class="tool-error">{{ gotoError }}</p>
            <div v-if="deepLinkTarget" class="marker-row">
              <span class="tool-hint" :title="markerSummary"><Icon name="pushpin" :size="14" /> {{ markerSummary }}</span>
              <button class="tool-btn-icon" @click="clearDeepLinkMarker" :title="t('maps.goto.removeMarker')" :aria-label="t('maps.goto.removeMarker')"><Icon name="close" :size="14" /></button>
            </div>
          </div>

          <div class="tool-group">
            <button
              class="tool-btn"
              :class="{ active: activeTool === 'measure' }"
              @click="toggleTool('measure')"
              :title="t('maps.measure.hint')"
            >
              <Icon name="ruler" :size="16" />
              {{ activeTool === 'measure' ? t('maps.measure.stop') : t('maps.measure.start') }}
            </button>
            <div v-if="activeTool === 'measure'" class="tool-sub-panel">
              <p class="tool-hint">{{ t('maps.measure.clickHint') }}</p>
              <div v-if="measurePoints.length === 0" class="tool-dim">{{ t('maps.measure.noPoints') }}</div>
              <div v-else class="measure-info">
                <span>{{ t('maps.measure.points', { count: measurePoints.length }, measurePoints.length) }}</span>
                <span class="measure-distance">{{ formatDistance(measureTotalDistance) }}</span>
              </div>
              <button
                class="tool-btn-secondary"
                :disabled="measurePoints.length === 0"
                @click="clearMeasure"
              >{{ t('maps.measure.clear') }}</button>
            </div>
          </div>

          <div class="tool-group">
            <button
              class="tool-btn"
              :class="{ active: trackState.recording }"
              @click="toggleRecording"
              :title="trackState.recording ? t('maps.track.stopHint') : t('maps.track.recordHint')"
            >
              <Icon :name="trackState.recording ? 'stop' : 'record'" :size="16" />
              {{ trackState.recording ? t('maps.track.stop') : t('maps.track.record') }}
            </button>
            <div v-if="trackState.recording || finishedTrack" class="tool-sub-panel">
              <div class="measure-info">
                <span>{{ formatDuration(trackState.durationMs) }} · {{ t('maps.track.points', { count: trackState.points }, trackState.points) }}</span>
                <span class="measure-distance">{{ formatDistance(trackState.distanceKm) }}</span>
              </div>
              <p v-if="trackState.recording" class="tool-hint">
                {{ trackState.accuracy !== null ? t('maps.track.recordingAccuracy', { accuracy: Math.round(trackState.accuracy) }) : t('maps.track.recording') }}
              </p>
              <p v-if="trackState.recovered" class="tool-hint">{{ t('maps.track.recovered') }}</p>
              <template v-if="finishedTrack && !trackState.recording">
                <input v-model="trackName" class="poi-input" :placeholder="t('maps.track.name')" :aria-label="t('maps.track.name')" />
                <template v-if="canEdit">
                  <div class="poi-create-row">
                    <input
                      v-model="trackTargetFile"
                      class="poi-input"
                      list="maps-poi-file-options"
                      placeholder="tracks.geojson"
                      :aria-label="t('maps.track.saveTo')"
                    />
                    <button class="tool-btn-secondary" :disabled="trackSaving" @click="saveTrack">
                      {{ trackSaving ? t('maps.saving') : t('maps.save') }}
                    </button>
                  </div>
                  <datalist id="maps-poi-file-options">
                    <option v-for="f in poiFileOptions.filter((o) => isEditablePoiFile(o.filename))" :key="f.filename" :value="f.filename" />
                  </datalist>
                </template>
                <p v-else class="tool-hint">{{ t('maps.track.readOnly') }}</p>
                <div class="tool-row">
                  <button class="tool-btn-secondary" @click="downloadTrackGpx"><Icon name="download" :size="14" /> GPX</button>
                  <button class="tool-btn-secondary" @click="discardTrack">{{ t('maps.track.discard') }}</button>
                </div>
              </template>
            </div>
            <p v-if="trackState.error" class="tool-error">{{ trackState.error }}</p>
            <p v-else-if="trackState.warning" class="tool-warning">{{ trackState.warning }}</p>
            <p v-if="trackMessage" :class="trackMessage.type === 'error' ? 'tool-error' : 'tool-success'">{{ trackMessage.text }}</p>
          </div>

          <div class="tool-group">
            <button
              class="tool-btn"
              :class="{ active: activeTool === 'poi' }"
              @click="toggleTool('poi')"
              :title="canEdit ? t('maps.poi.editHint') : t('maps.poi.viewHint')"
            >
              <Icon name="tag" :size="16" />
              {{ activeTool === 'poi' ? t('maps.poi.close') : (canEdit ? t('maps.poi.edit') : t('maps.poi.view')) }}
            </button>
            <div v-if="activeTool === 'poi'" class="tool-sub-panel">
              <div class="poi-file-row">
                <select v-model="selectedPoiFile" @change="onPoiFileChange" class="poi-select" :aria-label="t('maps.poi.file')">
                  <option value="">— {{ t('maps.poi.selectFile') }} —</option>
                  <option v-for="f in poiFileOptions" :key="f.filename" :value="f.filename">
                    {{ f.filename }}{{ f.unsaved ? ` (${t('maps.poi.notSaved')})` : '' }}
                  </option>
                </select>
                <button
                  v-if="canEdit"
                  class="tool-btn-icon"
                  :class="{ active: showNewPoiFile }"
                  @click="showNewPoiFile = !showNewPoiFile"
                  :title="t('maps.poi.newFile')"
                  :aria-label="t('maps.poi.newFile')"
                >+</button>
              </div>
              <div v-if="showNewPoiFile && canEdit" class="poi-create-row">
                <input
                  v-model="newPoiFileName"
                  :placeholder="t('maps.poi.newFilePlaceholder')"
                  :aria-label="t('maps.poi.newFile')"
                  class="poi-input"
                  @keydown.enter="createPoiFile"
                  @keydown.escape="showNewPoiFile = false"
                />
                <button class="tool-btn-secondary" :disabled="!newPoiFileName.trim()" @click="createPoiFile">{{ t('maps.poi.create') }}</button>
              </div>
              <div class="tool-row">
                <button class="tool-btn-secondary" @click="openGpxPicker" :title="t('maps.gpx.importHint')"><Icon name="upload" :size="14" /> {{ t('maps.gpx.import') }}</button>
                <button
                  class="tool-btn-secondary"
                  :disabled="!poiData || poiData.features.length === 0"
                  @click="exportPoiGpx"
                  :title="t('maps.gpx.downloadAs', { format: 'GPX' })"
                ><Icon name="download" :size="14" /> GPX</button>
                <button
                  class="tool-btn-secondary"
                  :disabled="!poiData || poiData.features.length === 0"
                  @click="exportPoiGeoJson"
                  :title="t('maps.gpx.downloadAs', { format: 'GeoJSON' })"
                ><Icon name="download" :size="14" /> GeoJSON</button>
                <input
                  ref="gpxInput"
                  type="file"
                  accept=".gpx,application/gpx+xml,application/xml,text/xml"
                  class="visually-hidden"
                  @change="onGpxFileSelected"
                />
              </div>
              <p v-if="poiMessage" :class="poiMessage.type === 'error' ? 'tool-error' : 'tool-success'">{{ poiMessage.text }}</p>
              <template v-if="selectedPoiFile && poiData">
                <p class="tool-hint">
                  <template v-if="canEditPoi">{{ t('maps.poi.clickToPlace') }} </template>
                  {{ t('maps.poi.featuresLoaded', { count: poiData.features.length }, poiData.features.length) }}
                </p>
                <div v-if="pendingPoiCoords" class="poi-name-row">
                  <input
                    ref="poiNameInput"
                    v-model="pendingPoiName"
                    :placeholder="t('maps.poi.name')"
                    :aria-label="t('maps.poi.name')"
                    class="poi-input"
                    @keydown.enter="confirmPoi"
                    @keydown.escape="cancelPoi"
                  />
                  <button class="tool-btn-secondary" :disabled="!pendingPoiName.trim()" @click="confirmPoi">{{ t('maps.poi.add') }}</button>
                  <button class="tool-btn-icon" @click="cancelPoi" :title="t('common.cancel')" :aria-label="t('common.cancel')"><Icon name="close" :size="14" /></button>
                </div>
                <p v-if="!selectedPoiEditable" class="tool-hint">{{ t('maps.poi.readOnlyFormat') }}</p>
                <div v-if="poiData.features.length > 0" class="poi-list">
                  <div v-for="(feat, idx) in poiData.features.slice(0, POI_LIST_LIMIT)" :key="idx" class="poi-list-item">
                    <button class="poi-list-name" @click="zoomToFeature(feat)" :title="t('maps.poi.show', { name: featureLabel(feat) })">
                      <Icon :name="featureIcon(feat)" :size="14" /> {{ featureLabel(feat) }}
                    </button>
                    <button v-if="canEditPoi" class="poi-remove-btn" @click="removePoi(idx)" :title="t('common.remove')" :aria-label="t('common.remove')"><Icon name="close" :size="14" /></button>
                  </div>
                  <p v-if="poiData.features.length > POI_LIST_LIMIT" class="tool-hint">
                    {{ t('maps.poi.moreFeatures', { count: poiData.features.length - POI_LIST_LIMIT }) }}
                  </p>
                </div>
                <div v-if="canEditPoi" class="poi-save-row">
                  <button
                    class="tool-btn"
                    :class="{ saved: !poiDirty }"
                    :disabled="!poiDirty || poiSaving"
                    @click="savePoiFile"
                  >
                    {{ poiSaving ? t('maps.saving') : poiDirty ? t('maps.poi.saveChanges') : `${t('maps.poi.saved')} ✓` }}
                  </button>
                </div>
                <p v-else-if="poiDirty && !canEdit" class="tool-hint">{{ t('maps.poi.readOnly') }}</p>
              </template>
            </div>
          </div>

        </div>
      </div>

      <div class="map-note" v-if="selectedMap">
        <button
          v-if="displayCoord"
          class="coord-readout"
          @click="copyDisplayedCoordinate"
          :title="t('maps.coord.copyHint', { source: displayCoord.source === 'cursor' ? t('maps.coord.cursor') : t('maps.coord.center') })"
        >
          <Icon :name="displayCoord.source === 'cursor' ? 'pointer' : 'crosshair'" :size="12" class="coord-source" />
          {{ displayCoordText }}
          <span v-if="coordCopied" class="coord-copied">{{ t('common.copied') }}</span>
        </button>
        <button
          class="coord-mode-btn"
          @click="toggleCoordMode"
          :title="coordMode === 'dms' ? t('maps.coord.showDecimal') : t('maps.coord.showDms')"
        >{{ coordMode === 'dms' ? 'DMS' : 'DEC' }}</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, onMounted, watch, onBeforeUnmount, computed, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { errorText, formatBytes } from '../i18n/index.js'
import { apiService } from '../services/api'
import { useLocationState } from '../services/location'
import { isAdminLocked, useAuthState } from '../services/auth'
import Icon from '../components/Icon.vue'
import * as maplibregl from 'maplibre-gl'
// MapLibre 6 runs its renderer worker from a separate module file. Ship it
// as a local asset (Fyr is offline) and point MapLibre at it explicitly.
import maplibreWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?url'
import { PMTiles, Protocol } from 'pmtiles'
import 'maplibre-gl/dist/maplibre-gl.css'
import {
  formatDistance,
  formatDuration,
  pathLength,
  boundsContain
} from '../modules/maps/geo'
import { buildMapDataUrl as buildMapDataUrlFor, mbtilesMetadataUrl } from '../modules/maps/mapFiles'
import { buildMapTitles } from '../modules/maps/mapTitles'
import { loadMapSource } from '../modules/maps/mapSources'
import {
  emptyGeoJSON,
  normalizePoiData,
  isPoiFilenameTaken,
  normalizePoiFilename,
  uniquePoiFilename,
  slugifyFilename,
  makePointFeature,
  buildMeasureGeoJSON,
  isEditablePoiFile
} from '../modules/maps/poi'
import {
  MEASURE_SOURCE_ID,
  POI_SOURCE_ID,
  TRACK_SOURCE_ID,
  POI_INTERACTIVE_LAYER_IDS,
  layerGroups,
  defaultLayerVisibility,
  buildBaseStyle,
  buildMeasureLayers,
  buildPoiLayers,
  poiLayerIds,
  buildTrackLayers,
  labelTextField,
  LABEL_LAYERS
} from '../modules/maps/style'
import { formatCoordinate, formatDecimal, formatDms, parseCoordinate } from '../modules/maps/coords'
import { parseMapsQuery, buildMapsQuery, deepLinkKey, DEFAULT_POINT_ZOOM } from '../modules/maps/deepLink'
import { createPlaceSearch, MIN_PLACE_QUERY_CHARS, PLACE_SEARCH_KINDS, PLACE_SEARCH_LIMIT } from '../modules/maps/placeSearch'
import { moveSelection, normalizeQuery } from '../modules/search/searchResults'
import { createBoundsResolver } from '../modules/maps/bounds'
import { parseGpx, toGpx } from '../modules/maps/gpx'
import { checkGeolocationSupport, geolocationErrorMessage, defaultTrackName, trackToFeature, trackToGeoJSON } from '../modules/maps/tracking'
import { getTrackRecorder } from '../modules/maps/useTrackRecorder'
import { copyText, downloadText, readFileText } from '../modules/maps/browser'

maplibregl.setWorkerUrl(maplibreWorkerUrl)

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()

const maps = ref([])
const mapsLoading = ref(false)
const mapsError = ref(null)
const mapError = ref(null)
const selectedMap = ref(null)
const selectedMapBounds = ref(null)
// On phones the map list and layer panel together cover the whole map: start
// with the layers folded and fold the map list once a map is shown.
const isPhoneLayout = () =>
  typeof window !== 'undefined' && typeof window.matchMedia === 'function' &&
  window.matchMedia('(max-width: 768px)').matches
const showSelector = ref(true)
const showLayers = ref(!isPhoneLayout())
watch(selectedMap, (map) => {
  if (map && isPhoneLayout()) showSelector.value = false
})
const showInfo = ref(false)
const showTools = ref(false)
// Layers and tools share the right-hand side: opening one closes the other.
watch(showTools, (open) => { if (open) showLayers.value = false })
watch(showLayers, (open) => { if (open) showTools.value = false })

const catalogMaps = ref([])
const mapTitles = computed(() => buildMapTitles(maps.value.map((m) => m.filename), catalogMaps.value, locale.value))
const mapTitle = (filename) => mapTitles.value.get(filename) || filename
const sortedMaps = computed(() => [...maps.value].sort((a, b) =>
  mapTitle(a.filename).localeCompare(mapTitle(b.filename), locale.value)))
const renderMode = ref('unknown')
const layerVisibility = ref(defaultLayerVisibility())

const layerToggles = [
  { group: 'water', labelKey: 'maps.layers.water' },
  { group: 'landuse', labelKey: 'maps.layers.landuse' },
  { group: 'park', labelKey: 'maps.layers.park' },
  { group: 'building', labelKey: 'maps.layers.building' },
  { group: 'road', labelKey: 'maps.layers.road' },
  { group: 'railway', labelKey: 'maps.layers.railway' },
  { group: 'boundary', labelKey: 'maps.layers.boundary' },
  { group: 'labels', labelKey: 'maps.layers.labels' }
]

// Saving POI files is admin-gated server-side (PUT /api/poi is protected);
// hide the save/create/edit affordances for guests. Reactive on auth state.
const authState = useAuthState()
const canEdit = computed(() => !isAdminLocked())
// FlatGeobuf (.fgb) files are shown but cannot be saved back; only GeoJSON can.
const selectedPoiEditable = computed(() => !selectedPoiFile.value || isEditablePoiFile(selectedPoiFile.value))
const canEditPoi = computed(() => canEdit.value && selectedPoiEditable.value)
// Long POI files (large FlatGeobuf datasets) list only their first entries.
const POI_LIST_LIMIT = 500

// Tools state
const activeTool = ref('none') // 'none' | 'measure' | 'poi'

// Location tool
const locating = ref(false)
const locationError = ref(null)

// Measure tool
const measurePoints = ref([])
const measureTotalDistance = computed(() => pathLength(measurePoints.value))

// POI tool
const poiFiles = ref([])
const localPoiFiles = ref([]) // imported but not yet saved file names
const selectedPoiFile = ref('')
const poiData = ref(null)
const poiDirty = ref(false)
const poiSaving = ref(false)
const poiMessage = ref(null)
const showNewPoiFile = ref(false)
const newPoiFileName = ref('')
const pendingPoiCoords = ref(null)
const pendingPoiName = ref('')
const poiNameInput = ref(null)
const gpxInput = ref(null)
let loadedPoiFile = ''

const poiFileOptions = computed(() => {
  const saved = poiFiles.value.map((f) => ({ filename: f.filename, unsaved: false }))
  const known = new Set(saved.map((f) => f.filename))
  const local = localPoiFiles.value.filter((name) => !known.has(name)).map((filename) => ({ filename, unsaved: true }))
  return [...saved, ...local]
})

// Coordinates
const COORD_MODE_KEY = 'fyr.maps.coordMode'
const readCoordMode = () => {
  try { return localStorage.getItem(COORD_MODE_KEY) === 'dms' ? 'dms' : 'decimal' } catch { return 'decimal' }
}
const coordMode = ref(readCoordMode())
const cursorLngLat = ref(null)
const centerLngLat = ref(null)
const coordCopied = ref(false)
const gotoInput = ref('')
const gotoError = ref(null)

const displayCoord = computed(() => {
  if (cursorLngLat.value) return { ...cursorLngLat.value, source: 'cursor' }
  if (centerLngLat.value) return { ...centerLngLat.value, source: 'center' }
  return null
})
const displayCoordText = computed(() => (displayCoord.value
  ? formatCoordinate(displayCoord.value.lat, displayCoord.value.lng, coordMode.value)
  : ''))

// Deep link marker: { lat, lng, zoom, label }
const deepLinkTarget = ref(null)
const markerSummary = computed(() => {
  const t = deepLinkTarget.value
  if (!t) return ''
  const coord = formatCoordinate(t.lat, t.lng, coordMode.value)
  return t.label ? `${t.label} (${coord})` : coord
})

// Place search (names from indexed vector maps + POI files, via /api/search).
const placeInput = ref(null)
const placeQuery = ref('')
const placeState = ref({ status: 'idle', query: '', results: [], error: null })
const placeActive = ref(-1)
// Set when a search result is picked, so the view flies there instead of
// jumping.
let flyToNextTarget = false
const placeSearch = createPlaceSearch({
  request: (q, { signal }) => apiService.search(q, { limit: PLACE_SEARCH_LIMIT, kinds: PLACE_SEARCH_KINDS, signal }),
  mapTitle,
  onState: (state) => {
    placeState.value = state
    placeActive.value = state.results.length ? 0 : -1
  }
})

// Track recording (app-wide recorder so SPA navigation does not stop it)
const recorder = getTrackRecorder()
const trackState = recorder.state
const finishedTrack = recorder.finished
const trackName = ref('')
const trackTargetFile = ref('')
const trackSaving = ref(false)
const trackMessage = ref(null)
let centerOnNextFix = false

let mapInstance = null
let pmtilesProtocol = null
let locationMarker = null
let deepLinkMarker = null
let clickPopup = null
let lastAppliedLinkKey = null
let routeApplyToken = 0
let pointerFrame = null
let copiedTimer = null
let userMovedMap = false
// True once the current map instance fired 'load'; overlay sources can only be added after that.
let mapReady = false
let unmounted = false

const locationState = useLocationState()

// MapLibre's own control tooltips/aria-labels in the UI language.
const mapControlLocale = () => ({
  'NavigationControl.ZoomIn': t('common.zoomIn'),
  'NavigationControl.ZoomOut': t('common.zoomOut'),
  'NavigationControl.ResetBearing': t('maps.controls.resetBearing'),
  'AttributionControl.ToggleAttribution': t('maps.controls.attribution'),
  'ScaleControl.Meters': 'm',
  'ScaleControl.Kilometers': 'km'
})

const isVectorMode = computed(() => renderMode.value === 'vector')
const renderModeLabel = computed(() => {
  if (renderMode.value === 'vector') return t('maps.info.vector')
  if (renderMode.value === 'raster') return t('maps.info.raster')
  return t('maps.info.unknown')
})

const buildMapDataUrl = (filename) => buildMapDataUrlFor(filename, window.location.origin)

const boundsResolver = createBoundsResolver({
  loadPmtilesHeader: (filename) => new PMTiles(buildMapDataUrl(filename)).getHeader(),
  loadMbtilesMetadata: async (filename) => {
    const res = await fetch(mbtilesMetadataUrl(filename))
    if (!res.ok) throw new Error(`metadata ${res.status}`)
    return res.json()
  }
})

const formatBoundsText = (b) => `${formatDecimal(b[1], b[0], 2)} → ${formatDecimal(b[3], b[2], 2)}`

// ── URL / deep links ────────────────────────────────────────────────

const writeQuery = (query) => {
  lastAppliedLinkKey = deepLinkKey(parseMapsQuery(query))
  const current = route.query || {}
  const same = Object.keys(query).length === Object.keys(current).length &&
    Object.entries(query).every(([k, v]) => current[k] === v)
  if (same) return
  router.replace({ query }).catch(() => {})
}

const currentLinkQuery = (map = selectedMap.value) => {
  const t = deepLinkTarget.value
  return buildMapsQuery({
    map: map?.filename,
    lat: t?.lat,
    lng: t?.lng,
    zoom: t ? t.zoom : undefined,
    label: t?.label
  })
}

/**
 * Pick a map for a point: keep `preferred` when it covers the point (or its
 * coverage is unknown), else the most specific map whose bounds contain it,
 * else `preferred`/the first map.
 */
const chooseMapForPoint = async (lng, lat, preferred) => {
  if (preferred) {
    const b = await boundsResolver.getBounds(preferred)
    if (!b || boundsContain(b, lng, lat)) return preferred
  }
  const picked = await boundsResolver.pickMap(maps.value, lng, lat)
  return picked || preferred || maps.value[0] || null
}

const viewDeepLinkTarget = () => {
  const t = deepLinkTarget.value
  if (!mapInstance || !t) return
  if (flyToNextTarget) {
    mapInstance.flyTo({ center: [t.lng, t.lat], zoom: t.zoom, essential: true })
  } else {
    mapInstance.jumpTo({ center: [t.lng, t.lat], zoom: t.zoom })
  }
  flyToNextTarget = false
  updateDeepLinkMarker()
}

const applyRouteQuery = async (query) => {
  const parsed = parseMapsQuery(query)
  const key = deepLinkKey(parsed)
  if (key === lastAppliedLinkKey) return
  lastAppliedLinkKey = key
  const token = ++routeApplyToken

  deepLinkTarget.value = parsed.hasPoint
    ? { lat: parsed.lat, lng: parsed.lng, zoom: parsed.zoom ?? DEFAULT_POINT_ZOOM, label: parsed.label }
    : null
  if (!parsed.hasPoint) updateDeepLinkMarker()

  let target = null
  if (parsed.map) {
    target = maps.value.find((m) => m.filename === parsed.map) || null
    if (!target) mapError.value = t('maps.errors.notAvailable', { name: parsed.map })
  }
  if (!target && parsed.hasPoint) {
    target = await chooseMapForPoint(parsed.lng, parsed.lat, selectedMap.value)
    if (token !== routeApplyToken) return
  }
  if (!target) return

  if (target !== selectedMap.value) {
    flyToNextTarget = false
    selectedMap.value = target // map re-initialises and centres on the deep-link target
  } else {
    viewDeepLinkTarget()
  }
  // Make the view shareable: record the chosen map in the URL.
  writeQuery(currentLinkQuery(target))
}

const selectMap = (map) => {
  selectedMap.value = map
  writeQuery(currentLinkQuery(map))
}

const updateDeepLinkMarker = () => {
  if (deepLinkMarker) {
    deepLinkMarker.remove()
    deepLinkMarker = null
  }
  const t = deepLinkTarget.value
  if (!mapInstance || !t) return
  deepLinkMarker = new maplibregl.Marker({ color: '#e63946' }).setLngLat([t.lng, t.lat])
  if (t.label) {
    // setText: labels come from URLs and must never be interpreted as HTML.
    const popup = new maplibregl.Popup({ offset: 30, closeOnClick: false }).setText(t.label)
    deepLinkMarker.setPopup(popup)
  }
  deepLinkMarker.addTo(mapInstance)
  if (t.label) deepLinkMarker.togglePopup()
}

const clearDeepLinkMarker = () => {
  deepLinkTarget.value = null
  updateDeepLinkMarker()
  writeQuery(currentLinkQuery())
}

// ── Place search ────────────────────────────────────────────────────

const onPlaceInput = () => placeSearch.search(placeQuery.value)

const clearPlaceSearch = () => {
  placeQuery.value = ''
  placeSearch.search('')
  placeInput.value?.focus()
}

const choosePlace = (result) => {
  if (!result?.query) return
  const parsed = parseMapsQuery(result.query)
  if (!parsed.hasPoint) return
  flyToNextTarget = true
  // On phones the expanded tools panel covers the map: get out of the way.
  if (typeof window !== 'undefined' && window.matchMedia?.('(max-width: 768px)').matches) {
    showTools.value = false
  }
  if (deepLinkKey(parsed) === lastAppliedLinkKey) {
    // Same result again (the URL already says so): just fly back to it.
    deepLinkTarget.value = { lat: parsed.lat, lng: parsed.lng, zoom: parsed.zoom ?? DEFAULT_POINT_ZOOM, label: parsed.label }
    viewDeepLinkTarget()
    return
  }
  router.push({ path: '/maps', query: result.query }).catch(() => {})
}

const submitPlaceSearch = () => {
  const state = placeState.value
  if (state.status === 'done' && state.query === normalizeQuery(placeQuery.value) && state.results.length) {
    choosePlace(state.results[Math.max(0, placeActive.value)])
    return
  }
  placeSearch.search(placeQuery.value, { immediate: true })
}

const onPlaceKeydown = (event) => {
  const results = placeState.value.results || []
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    if (!results.length) return
    event.preventDefault()
    placeActive.value = moveSelection(placeActive.value, event.key === 'ArrowDown' ? 1 : -1, results.length)
  } else if (event.key === 'Escape' && placeQuery.value) {
    event.preventDefault()
    placeQuery.value = ''
    placeSearch.search('')
  }
}

const goToCoordinate = async () => {
  gotoError.value = null
  const parsed = parseCoordinate(gotoInput.value)
  if (!parsed) {
    gotoError.value = t('maps.goto.invalid', { example1: '59.33, 18.07', example2: '59°19\'48"N 18°04\'12"E' })
    return
  }
  const zoom = Math.max(mapInstance ? mapInstance.getZoom() : 0, 13)
  deepLinkTarget.value = { lat: parsed.lat, lng: parsed.lng, zoom, label: null }
  const map = await chooseMapForPoint(parsed.lng, parsed.lat, selectedMap.value)
  if (map && map !== selectedMap.value) {
    selectedMap.value = map
  } else {
    if (mapInstance) mapInstance.flyTo({ center: [parsed.lng, parsed.lat], zoom })
    updateDeepLinkMarker()
  }
  writeQuery(currentLinkQuery(map || selectedMap.value))
}

// ── Coordinates readout and click popup ─────────────────────────────

const toggleCoordMode = () => {
  coordMode.value = coordMode.value === 'dms' ? 'decimal' : 'dms'
  try { localStorage.setItem(COORD_MODE_KEY, coordMode.value) } catch { /* ignore */ }
}

const flashCopied = () => {
  coordCopied.value = true
  if (copiedTimer) clearTimeout(copiedTimer)
  copiedTimer = setTimeout(() => { coordCopied.value = false }, 1500)
}

const copyDisplayedCoordinate = async () => {
  if (!displayCoordText.value) return
  if (await copyText(displayCoordText.value)) flashCopied()
}

const shareUrlFor = (lat, lng, label) => {
  const query = buildMapsQuery({
    map: selectedMap.value?.filename,
    lat,
    lng,
    zoom: mapInstance ? mapInstance.getZoom() : undefined,
    label
  })
  return new URL(router.resolve({ path: '/maps', query }).href, window.location.origin).toString()
}

const featureLabel = (feature) => {
  const name = feature?.properties?.name
  const type = feature?.geometry?.type
  if (type === 'LineString' || type === 'MultiLineString') {
    const lines = type === 'LineString' ? [feature.geometry.coordinates] : feature.geometry.coordinates
    const km = (lines || []).reduce((sum, line) => sum + pathLength(line || []), 0)
    return `${name || t('maps.poi.unnamed')} · ${formatDistance(km)}`
  }
  return name || t('maps.poi.unnamed')
}

const featureIcon = (feature) => {
  const type = feature?.geometry?.type || ''
  if (type.includes('LineString')) return 'route'
  if (type.includes('Polygon')) return 'area'
  return 'pin'
}

const buildPopupContent = (lngLat, feature) => {
  const root = document.createElement('div')
  root.className = 'fyr-map-popup'
  if (feature) {
    const title = document.createElement('strong')
    title.textContent = featureLabel(feature)
    root.appendChild(title)
    const desc = feature.properties?.desc || feature.properties?.description
    if (desc) {
      const p = document.createElement('div')
      p.textContent = String(desc)
      root.appendChild(p)
    }
  }
  const dec = document.createElement('div')
  dec.className = 'fyr-map-popup-coord'
  dec.textContent = formatDecimal(lngLat.lat, lngLat.lng)
  const dms = document.createElement('div')
  dms.className = 'fyr-map-popup-coord'
  dms.textContent = formatDms(lngLat.lat, lngLat.lng)
  root.append(dec, dms)

  const actions = document.createElement('div')
  actions.className = 'fyr-map-popup-actions'
  const mkButton = (text, onClick) => {
    const b = document.createElement('button')
    b.type = 'button'
    b.textContent = text
    b.addEventListener('click', async () => {
      const ok = await onClick()
      b.textContent = ok ? `${t('common.copied')} ✓` : t('maps.coord.copyFailed')
      setTimeout(() => { b.textContent = text }, 1500)
    })
    return b
  }
  actions.append(
    mkButton(t('common.copy'), () => copyText(formatCoordinate(lngLat.lat, lngLat.lng, coordMode.value))),
    mkButton(t('maps.coord.copyLink'), () => copyText(shareUrlFor(lngLat.lat, lngLat.lng, feature?.properties?.name)))
  )
  root.appendChild(actions)
  return root
}

const showPointPopup = (e) => {
  if (!mapInstance) return
  const layers = POI_INTERACTIVE_LAYER_IDS.filter((id) => mapInstance.getLayer(id))
  const hits = layers.length ? mapInstance.queryRenderedFeatures(e.point, { layers }) : []
  if (clickPopup) clickPopup.remove()
  clickPopup = new maplibregl.Popup({ offset: 8, maxWidth: '260px' })
    .setLngLat(e.lngLat)
    .setDOMContent(buildPopupContent(e.lngLat, hits[0] || null))
    .addTo(mapInstance)
}

const onPointerMove = (e) => {
  if (pointerFrame) return
  pointerFrame = requestAnimationFrame(() => {
    pointerFrame = null
    cursorLngLat.value = { lng: e.lngLat.lng, lat: e.lngLat.lat }
  })
}

const onPointerOut = () => {
  if (pointerFrame) cancelAnimationFrame(pointerFrame)
  pointerFrame = null
  cursorLngLat.value = null
}

const onMapMove = () => {
  if (!mapInstance) return
  const c = mapInstance.getCenter()
  centerLngLat.value = { lng: c.lng, lat: c.lat }
}

const onMapMoveStart = (e) => {
  if (e?.originalEvent) userMovedMap = true
}

// ── Map helpers ─────────────────────────────────────────────────────

const getInitialView = () => {
  const t = deepLinkTarget.value
  if (t) return { center: [t.lng, t.lat], zoom: t.zoom }
  const location = locationState.location
  if (location) return { center: [location.longitude, location.latitude], zoom: 6 }
  return { center: [13.4, 59.5], zoom: 6 }
}

const updateLocationMarker = (location) => {
  if (locationMarker) {
    locationMarker.remove()
    locationMarker = null
  }

  if (!mapInstance || !location) return

  locationMarker = new maplibregl.Marker({ color: '#7b5cff' })
    .setLngLat([location.longitude, location.latitude])
    .addTo(mapInstance)
}

const setGroupVisibility = (groupName, isVisible) => {
  const ids = layerGroups[groupName] || []
  for (const layerId of ids) {
    if (!mapInstance || !mapInstance.getLayer(layerId)) continue
    mapInstance.setLayoutProperty(layerId, 'visibility', isVisible ? 'visible' : 'none')
  }
}

const toggleLayer = (groupName) => {
  if (!mapInstance || !isVectorMode.value) return
  setGroupVisibility(groupName, layerVisibility.value[groupName])
}

const updateCursor = () => {
  if (!mapInstance) return
  const placing = activeTool.value === 'measure' ||
    (activeTool.value === 'poi' && canEditPoi.value && Boolean(selectedPoiFile.value && poiData.value))
  mapInstance.getCanvas().style.cursor = placing ? 'crosshair' : ''
}

const fitFeatures = (features) => {
  if (!mapInstance) return
  const bounds = new maplibregl.LngLatBounds()
  let any = false
  const visit = (c) => {
    if (!Array.isArray(c)) return
    if (typeof c[0] === 'number' && typeof c[1] === 'number') {
      bounds.extend([c[0], c[1]])
      any = true
      return
    }
    c.forEach(visit)
  }
  for (const f of features || []) visit(f?.geometry?.coordinates)
  if (!any) return
  mapInstance.fitBounds(bounds, { padding: 60, maxZoom: 15, duration: 600 })
}

const zoomToFeature = (feature) => fitFeatures([feature])

// ── Center on user location (issue #43) ────────────────────────────
const centerOnUserLocation = () => {
  if (!mapInstance) return
  const support = checkGeolocationSupport({ isSecureContext: window.isSecureContext, geolocation: navigator.geolocation })
  if (!support.ok) {
    locationError.value = support.message
    return
  }
  locating.value = true
  locationError.value = null
  navigator.geolocation.getCurrentPosition(
    (pos) => {
      locating.value = false
      const { longitude, latitude } = pos.coords
      mapInstance.flyTo({ center: [longitude, latitude], zoom: 14 })
      updateLocationMarker({ longitude, latitude })
    },
    (err) => {
      locating.value = false
      locationError.value = geolocationErrorMessage(err, { isSecureContext: window.isSecureContext })
    },
    { timeout: 10000 }
  )
}

// ── Measure tool (issue #41) ────────────────────────────────────────
const getMeasureGeoJSON = () => buildMeasureGeoJSON(measurePoints.value)

const addMeasureLayers = () => {
  if (!mapInstance || !mapReady || mapInstance.getSource(MEASURE_SOURCE_ID)) return
  mapInstance.addSource(MEASURE_SOURCE_ID, { type: 'geojson', data: getMeasureGeoJSON() })
  for (const layer of buildMeasureLayers()) mapInstance.addLayer(layer)
}

const updateMeasureSource = () => {
  if (!mapInstance) return
  const src = mapInstance.getSource(MEASURE_SOURCE_ID)
  if (src) src.setData(getMeasureGeoJSON())
}

const onMeasureClick = (e) => {
  measurePoints.value = [...measurePoints.value, [e.lngLat.lng, e.lngLat.lat]]
  updateMeasureSource()
}

const clearMeasure = () => {
  measurePoints.value = []
  updateMeasureSource()
}

// ── Track recording ─────────────────────────────────────────────────
const setTrackData = (track) => {
  if (!mapInstance || !mapReady) return
  const data = trackToGeoJSON(track)
  const src = mapInstance.getSource(TRACK_SOURCE_ID)
  if (src) {
    src.setData(data)
    return
  }
  if (!track) return
  mapInstance.addSource(TRACK_SOURCE_ID, { type: 'geojson', data })
  for (const layer of buildTrackLayers()) mapInstance.addLayer(layer)
}

const onTrackFix = (fix) => {
  updateLocationMarker({ longitude: fix.lng, latitude: fix.lat })
  if (centerOnNextFix && mapInstance) {
    centerOnNextFix = false
    mapInstance.easeTo({ center: [fix.lng, fix.lat], zoom: Math.max(mapInstance.getZoom(), 14) })
  }
}

const toggleRecording = () => {
  trackMessage.value = null
  if (trackState.recording) {
    recorder.stop()
    return
  }
  if (finishedTrack.value && !window.confirm(t('maps.track.confirmNew'))) return
  trackName.value = ''
  centerOnNextFix = true
  recorder.start()
}

const discardTrack = () => {
  if (!window.confirm(t('maps.track.confirmDiscard'))) return
  recorder.discard()
  trackName.value = ''
  trackMessage.value = null
}

const currentTrackFeature = () => trackToFeature(recorder.current(), trackName.value.trim())

const downloadTrackGpx = () => {
  const feature = currentTrackFeature()
  if (!feature) return
  const { xml } = toGpx({ type: 'FeatureCollection', features: [feature] }, { name: feature.properties.name })
  downloadText(`${slugifyFilename(feature.properties.name, 'track')}.gpx`, xml, 'application/gpx+xml')
}

/** Read a POI file, or throw: never an empty stand-in that could be saved over it. */
const readPoiData = async (filename) => {
  const data = normalizePoiData(await apiService.readPoi(filename))
  if (!data) throw new Error(t('maps.poi.notReadable'))
  return data
}

const isNotFound = (err) => err?.response?.status === 404

const saveTrack = async () => {
  const feature = currentTrackFeature()
  if (!feature) return
  const target = normalizePoiFilename(trackTargetFile.value || 'tracks.geojson')
  trackSaving.value = true
  trackMessage.value = null
  try {
    if (target === selectedPoiFile.value && poiData.value) {
      poiData.value.features.push(feature)
      poiDirty.value = true
      addPoiLayersToMap()
      if (!(await savePoiFile())) {
        poiData.value.features.pop()
        addPoiLayersToMap()
        throw new Error(poiMessage.value?.text || t('maps.errors.savingFailed'))
      }
    } else {
      let data = emptyGeoJSON()
      try {
        data = await readPoiData(target)
      } catch (err) {
        if (!isNotFound(err)) throw err
      }
      data.features.push(feature)
      await apiService.savePoi(target, data)
      await loadPoiFiles()
      if (!selectedPoiFile.value) {
        selectedPoiFile.value = target
        loadedPoiFile = target
        poiData.value = data
        poiDirty.value = false
        addPoiLayersToMap()
      }
    }
    recorder.discard()
    trackName.value = ''
    trackMessage.value = { type: 'success', text: t('maps.track.saved', { file: target }) }
  } catch (err) {
    console.error('Error saving track:', err)
    trackMessage.value = { type: 'error', text: t('maps.track.saveFailed', { error: err?.response ? apiService.handleError(err) : errorText(err, 'maps.errors.savingFailed') }) }
  } finally {
    trackSaving.value = false
  }
}

// ── POI tool (issue #42) ────────────────────────────────────────────
const addPoiLayersToMap = () => {
  if (!mapInstance || !mapReady) return
  const data = poiData.value || emptyGeoJSON()
  const existing = mapInstance.getSource(POI_SOURCE_ID)
  if (existing) {
    existing.setData(data)
    return
  }
  mapInstance.addSource(POI_SOURCE_ID, { type: 'geojson', data })
  for (const layer of buildPoiLayers()) mapInstance.addLayer(layer)
}

const removePoiLayersFromMap = () => {
  if (!mapInstance) return
  for (const id of poiLayerIds()) {
    if (mapInstance.getLayer(id)) mapInstance.removeLayer(id)
  }
  if (mapInstance.getSource(POI_SOURCE_ID)) mapInstance.removeSource(POI_SOURCE_ID)
}

const loadPoiFiles = async () => {
  try {
    const response = await apiService.getPOIs()
    poiFiles.value = response.data || []
  } catch (err) {
    console.error('Error loading POI file list:', err)
  }
}

const onPoiFileChange = async () => {
  if (poiDirty.value && loadedPoiFile && selectedPoiFile.value !== loadedPoiFile &&
      !window.confirm(t('maps.poi.confirmDiscard', { file: loadedPoiFile }))) {
    selectedPoiFile.value = loadedPoiFile
    return
  }
  poiMessage.value = null
  pendingPoiCoords.value = null
  if (loadedPoiFile && localPoiFiles.value.includes(loadedPoiFile) && loadedPoiFile !== selectedPoiFile.value) {
    // Unsaved imported data is dropped when switching away.
    localPoiFiles.value = localPoiFiles.value.filter((n) => n !== loadedPoiFile)
  }
  if (!selectedPoiFile.value) {
    loadedPoiFile = ''
    poiData.value = null
    poiDirty.value = false
    removePoiLayersFromMap()
    updateCursor()
    return
  }
  const requestedFile = selectedPoiFile.value
  try {
    const data = await readPoiData(requestedFile)
    if (selectedPoiFile.value !== requestedFile) return
    poiData.value = data
  } catch (err) {
    if (selectedPoiFile.value !== requestedFile) return
    console.error('Error loading POI file:', err)
    selectedPoiFile.value = ''
    loadedPoiFile = ''
    poiData.value = null
    poiDirty.value = false
    removePoiLayersFromMap()
    updateCursor()
    poiMessage.value = {
      type: 'error',
      text: t('maps.poi.openFailed', { file: requestedFile, error: err?.isAxiosError ? apiService.handleError(err) : err.message })
    }
    return
  }
  loadedPoiFile = requestedFile
  poiDirty.value = false
  addPoiLayersToMap()
  updateCursor()
}

const createPoiFile = async () => {
  const filename = normalizePoiFilename(newPoiFileName.value)
  if (!filename) return
  if (poiDirty.value && loadedPoiFile && !window.confirm(t('maps.poi.confirmDiscard', { file: loadedPoiFile }))) return
  const newData = emptyGeoJSON()
  try {
    // Ask the server: someone else may have added files since the list loaded.
    const response = await apiService.getPOIs()
    const existing = [...(response.data || []).map((f) => f.filename), ...localPoiFiles.value]
    if (isPoiFilenameTaken(filename, existing)) {
      poiMessage.value = { type: 'error', text: t('maps.poi.fileExists', { file: filename }) }
      return
    }
    await apiService.savePoi(filename, newData)
    await loadPoiFiles()
    selectedPoiFile.value = filename
    loadedPoiFile = filename
    poiData.value = newData
    poiDirty.value = false
    showNewPoiFile.value = false
    newPoiFileName.value = ''
    poiMessage.value = null
    addPoiLayersToMap()
    updateCursor()
  } catch (err) {
    console.error('Error creating POI file:', err)
    poiMessage.value = { type: 'error', text: t('maps.poi.createFailed', { error: apiService.handleError(err) }) }
  }
}

const onPoiClick = (e) => {
  if (!canEditPoi.value || !selectedPoiFile.value || !poiData.value) return
  if (pendingPoiCoords.value) return
  pendingPoiCoords.value = [e.lngLat.lng, e.lngLat.lat]
  pendingPoiName.value = ''
  nextTick(() => { poiNameInput.value?.focus() })
}

const confirmPoi = () => {
  if (!pendingPoiCoords.value || !pendingPoiName.value.trim()) return
  if (!poiData.value) poiData.value = emptyGeoJSON()
  poiData.value.features.push(makePointFeature(pendingPoiCoords.value, pendingPoiName.value.trim()))
  poiDirty.value = true
  addPoiLayersToMap()
  pendingPoiCoords.value = null
  pendingPoiName.value = ''
}

const cancelPoi = () => {
  pendingPoiCoords.value = null
  pendingPoiName.value = ''
}

const removePoi = (index) => {
  if (!poiData.value) return
  poiData.value.features.splice(index, 1)
  poiDirty.value = true
  addPoiLayersToMap()
}

const savePoiFile = async () => {
  if (!selectedPoiFile.value || !poiData.value) return false
  poiSaving.value = true
  try {
    await apiService.savePoi(selectedPoiFile.value, poiData.value)
    poiDirty.value = false
    poiMessage.value = null
    if (localPoiFiles.value.includes(selectedPoiFile.value)) {
      localPoiFiles.value = localPoiFiles.value.filter((n) => n !== selectedPoiFile.value)
      await loadPoiFiles()
    }
    return true
  } catch (err) {
    console.error('Error saving POI file:', err)
    poiMessage.value = { type: 'error', text: t('maps.poi.saveFailed', { error: apiService.handleError(err) }) }
    return false
  } finally {
    poiSaving.value = false
  }
}

// ── GPX import / export ─────────────────────────────────────────────
const openGpxPicker = () => {
  poiMessage.value = null
  gpxInput.value?.click()
}

const describeImport = (counts) => {
  const parts = []
  if (counts.waypoints) parts.push(t('maps.gpx.waypoints', { count: counts.waypoints }, counts.waypoints))
  if (counts.tracks) parts.push(t('maps.gpx.tracks', { count: counts.tracks }, counts.tracks))
  if (counts.routes) parts.push(t('maps.gpx.routes', { count: counts.routes }, counts.routes))
  let text = parts.length ? t('maps.gpx.imported', { items: parts.join(', ') }) : t('maps.gpx.empty')
  if (counts.skippedPoints) text += ` ${t('maps.gpx.skipped', { count: counts.skippedPoints }, counts.skippedPoints)}`
  return text
}

const onGpxFileSelected = async (event) => {
  const input = event.target
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  let result
  try {
    result = parseGpx(await readFileText(file))
  } catch (err) {
    poiMessage.value = { type: 'error', text: t('maps.gpx.importFailed', { file: file.name, error: errorText(err, 'maps.gpx.invalid') }) }
    return
  }
  if (result.features.length === 0) {
    poiMessage.value = { type: 'error', text: describeImport(result.counts) }
    return
  }

  if (!selectedPoiFile.value || !poiData.value || !selectedPoiEditable.value) {
    // Import into a new, not yet saved file named after the GPX (also when
    // a read-only FlatGeobuf file is selected).
    const existing = poiFileOptions.value.map((f) => f.filename)
    const filename = uniquePoiFilename(result.name || file.name, existing)
    localPoiFiles.value = [...localPoiFiles.value, filename]
    selectedPoiFile.value = filename
    loadedPoiFile = filename
    poiData.value = emptyGeoJSON()
  }
  poiData.value.features.push(...result.features)
  poiDirty.value = true
  pendingPoiCoords.value = null
  addPoiLayersToMap()
  updateCursor()
  fitFeatures(result.features)
  const saveHint = canEdit.value ? ` ${t('maps.gpx.saveHint', { button: t('maps.poi.saveChanges') })}` : ''
  poiMessage.value = { type: 'success', text: describeImport(result.counts) + saveHint }
}

const exportBaseName = () => slugifyFilename(selectedPoiFile.value || 'pois', 'pois')

const exportPoiGpx = () => {
  if (!poiData.value) return
  const { xml, exported, skipped } = toGpx(poiData.value, { name: selectedPoiFile.value || 'Fyr POIs' })
  downloadText(`${exportBaseName()}.gpx`, xml, 'application/gpx+xml')
  poiMessage.value = skipped
    ? { type: 'success', text: t('maps.gpx.exportedPartial', { exported, skipped }) }
    : null
}

const exportPoiGeoJson = () => {
  if (!poiData.value) return
  downloadText(`${exportBaseName()}.geojson`, JSON.stringify(poiData.value, null, 2), 'application/geo+json')
}

// ── Tool activation / deactivation ─────────────────────────────────
const onMapClick = (e) => {
  if (activeTool.value === 'measure') {
    onMeasureClick(e)
  } else if (activeTool.value === 'poi' && canEditPoi.value && selectedPoiFile.value && poiData.value) {
    onPoiClick(e)
  } else {
    showPointPopup(e)
  }
}

const activateTool = (tool) => {
  if (tool === 'measure') {
    addMeasureLayers()
  } else if (tool === 'poi') {
    loadPoiFiles()
  }
  updateCursor()
}

const deactivateTool = (tool) => {
  if (tool === 'poi' && pendingPoiCoords.value) cancelPoi()
  updateCursor()
}

const toggleTool = (tool) => {
  if (clickPopup) clickPopup.remove()
  if (activeTool.value === tool) {
    activeTool.value = 'none'
    deactivateTool(tool)
  } else {
    const previous = activeTool.value
    activeTool.value = tool
    deactivateTool(previous)
    activateTool(tool)
  }
}

// Re-attach overlay layers after a map re-initialization
const afterMapLoaded = () => {
  if (activeTool.value === 'measure') addMeasureLayers()
  if (poiData.value) addPoiLayersToMap()
  if (recorder.current()) setTrackData(recorder.current())
  updateCursor()
}

const fitToMapBoundsIfUseful = async (map) => {
  const bounds = await boundsResolver.getBounds(map)
  if (selectedMap.value !== map) return
  selectedMapBounds.value = bounds
  if (!bounds || !mapInstance || deepLinkTarget.value || userMovedMap) return
  const loc = locationState.location
  if (loc && boundsContain(bounds, loc.longitude, loc.latitude)) return
  const [w, s, e, n] = bounds
  // Antimeridian-crossing bounds: MapLibre expects east > west.
  mapInstance.fitBounds([[w, s], [e < w ? e + 360 : e, n]], { padding: 20, duration: 0 })
}

const loadMaps = async () => {
  mapsLoading.value = true
  mapsError.value = null
  try {
    const response = await apiService.getMaps()
    maps.value = response.data || []
  } catch (err) {
    console.error('Error loading maps:', err)
    mapsError.value = apiService.handleError(err)
  } finally {
    mapsLoading.value = false
  }
}

const initializeMap = async () => {
  mapError.value = null
  try {
    cleanupMap()

    const mapContainer = document.getElementById('map')
    if (!mapContainer || !selectedMap.value) {
      return
    }

    const view = getInitialView()
    userMovedMap = false
    selectedMapBounds.value = null
    const map = new maplibregl.Map({
      container: mapContainer,
      style: buildBaseStyle(),
      center: view.center,
      zoom: view.zoom,
      pitch: 0,
      bearing: 0,
      locale: mapControlLocale()
    })
    mapInstance = map

    map.addControl(new maplibregl.NavigationControl(), 'top-right')
    map.addControl(new maplibregl.ScaleControl({ unit: 'metric' }), 'bottom-left')

    map.on('click', onMapClick)
    map.on('mousemove', onPointerMove)
    map.on('mouseout', onPointerOut)
    map.on('move', onMapMove)
    map.on('movestart', onMapMoveStart)
    onMapMove()

    map.on('load', async () => {
      try {
        const currentMap = selectedMap.value
        const mode = await loadMapSource(map, currentMap.filename, { origin: window.location.origin, labelLanguage: locale.value })
        // The user may have switched maps while the archive header was loading.
        if (mapInstance !== map) return

        if (mode) renderMode.value = mode
        if (mode === 'vector') {
          for (const groupName of Object.keys(layerGroups)) {
            setGroupVisibility(groupName, layerVisibility.value[groupName])
          }
        }

        if (!mode) {
          renderMode.value = 'unknown'
          mapError.value = t('maps.errors.render')
          console.warn(`Unable to load map source for ${currentMap.filename}`)
        }

        mapReady = true
        updateLocationMarker(locationState.location)
        updateDeepLinkMarker()
        afterMapLoaded()
        fitToMapBoundsIfUseful(currentMap)
      } catch (error) {
        renderMode.value = 'unknown'
        mapError.value = t('maps.errors.load')
        console.error('Map load error:', error.message)
      }
    })

    map.on('error', (event) => {
      // A tile the archive does not contain (sparse MBTiles extracts, panning
      // past the map's coverage) is normal; MapLibre shows the parent tile.
      if (event?.error?.status === 404) return
      mapError.value = t('maps.errors.renderer')
      console.error('Map error:', event?.error || event)
    })
  } catch (error) {
    renderMode.value = 'unknown'
    mapError.value = t('maps.errors.init')
    console.error('Error initializing map:', error)
  }
}

const cleanupMap = () => {
  mapReady = false
  if (clickPopup) {
    clickPopup.remove()
    clickPopup = null
  }
  if (deepLinkMarker) {
    deepLinkMarker.remove()
    deepLinkMarker = null
  }
  if (mapInstance) {
    mapInstance.off('click', onMapClick)
    mapInstance.off('mousemove', onPointerMove)
    mapInstance.off('mouseout', onPointerOut)
    mapInstance.off('move', onMapMove)
    mapInstance.off('movestart', onMapMoveStart)
    mapInstance.remove()
    mapInstance = null
  }
  cursorLngLat.value = null
}

// Map labels follow the UI language (name:sv, …) and fall back to the local name.
watch(locale, (language) => {
  if (!mapInstance || !mapReady) return
  for (const { id, withRef } of LABEL_LAYERS) {
    if (mapInstance.getLayer(id)) mapInstance.setLayoutProperty(id, 'text-field', labelTextField(language, { withRef }))
  }
})

watch(selectedMap, (newMap) => {
  if (newMap) {
    // Reset per-map tool state when switching maps
    if (activeTool.value === 'measure') {
      measurePoints.value = []
    }
    if (activeTool.value === 'poi') {
      pendingPoiCoords.value = null
      pendingPoiName.value = ''
    }
    setTimeout(initializeMap, 120)
  } else {
    renderMode.value = 'unknown'
    cleanupMap()
  }
})

watch(() => locationState.location, (location) => {
  if (!mapInstance) return
  // Only update the marker; don't auto-pan so the user isn't disrupted while browsing
  updateLocationMarker(location)
}, { deep: true })

watch(() => route.query, (query) => {
  if (mapsLoading.value) return
  applyRouteQuery(query)
})

watch(canEdit, (editable) => {
  if (!editable && pendingPoiCoords.value) cancelPoi()
  updateCursor()
})

watch(finishedTrack, (track) => {
  if (track && !trackName.value) trackName.value = defaultTrackName(new Date(track.startedAt))
  if (track && !trackTargetFile.value) trackTargetFile.value = selectedPoiFile.value || 'tracks.geojson'
}, { immediate: true })

onMounted(async () => {
  if (!pmtilesProtocol) {
    pmtilesProtocol = new Protocol()
    maplibregl.addProtocol('pmtiles', pmtilesProtocol.tile)
  }

  recorder.setListeners({ onChange: setTrackData, onFix: onTrackFix })
  if (!trackState.recording && !finishedTrack.value) recorder.recover()

  // Only used for nicer map names, so a missing catalog is not an error.
  apiService.getCuratedContent()
    .then(({ data }) => { catalogMaps.value = data?.items?.maps || [] })
    .catch(() => {})
  await loadMaps()
  await applyRouteQuery(route.query)
  // The user may have left the page while the list loaded.
  if (!unmounted && !selectedMap.value && !mapError.value && maps.value.length === 1) selectMap(maps.value[0])
})

onBeforeUnmount(() => {
  unmounted = true
  placeSearch.cancel()
  recorder.setListeners({})
  if (copiedTimer) clearTimeout(copiedTimer)
  if (pointerFrame) cancelAnimationFrame(pointerFrame)
  if (locationMarker) {
    locationMarker.remove()
    locationMarker = null
  }
  cleanupMap()
})
</script>

<style scoped>
.maps-page {
  display: flex;
  flex-direction: column;
  gap: 1rem;
  min-height: calc(100vh - 120px);
}

.description {
  color: var(--text-muted);
  margin: 0;
}

.maps-container {
  position: relative;
  width: 100%;
  min-height: 640px;
  height: calc(100vh - 240px);
  border-radius: 10px;
  overflow: hidden;
  background: var(--bg);
  border: 1px solid var(--border);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25);
}

.map-canvas {
  width: 100%;
  height: 100%;
}

.overlay {
  position: absolute;
  z-index: 10;
  background: rgba(35, 35, 35, 0.93);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 18px rgba(0, 0, 0, 0.35);
  backdrop-filter: blur(6px);
  max-height: calc(100% - 1.5rem);
  overflow: visible;
}

.overlay-toggle {
  position: absolute;
  top: 0.6rem;
  width: 32px;
  height: 32px;
  border: none;
  border-radius: 6px;
  background: var(--accent);
  color: var(--on-accent);
  cursor: pointer;
  font-size: 1rem;
  z-index: 11;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}

.overlay-content {
  padding: 0.6rem 0.85rem 0.85rem;
  max-height: calc(100vh - 220px);
  overflow: auto;
}

.overlay.collapsed {
  width: 46px !important;
  height: 46px;
  min-width: 46px;
  min-height: 46px;
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  background: rgba(35, 35, 35, 0.95);
}

.overlay.collapsed .overlay-toggle {
  top: 6px;
  left: 6px;
  right: auto;
}

/* The panel title shares its row with the close button. */
.overlay-content h3 {
  display: flex;
  align-items: center;
  min-height: 32px;
  margin: 0 0 0.6rem 0;
  padding-right: 2.6rem;
  overflow-wrap: anywhere;
  color: var(--text);
  font-size: 0.95rem;
}

.overlay-meta {
  overflow-wrap: anywhere;
  margin: 0.35rem 0;
  font-size: 0.82rem;
  color: var(--text-muted);
  line-height: 1.35;
}

.overlay-selector {
  top: 0.75rem;
  left: 0.75rem;
  width: 300px;
}

.overlay-selector .overlay-toggle {
  right: 0.6rem;
}

.overlay-layers {
  top: 7rem;
  right: 0.75rem;
  width: 250px;
}

.overlay-layers .overlay-toggle {
  right: 0.6rem;
}

.overlay-info {
  bottom: 2.4rem;
  left: 0.75rem;
  width: 300px;
}

.overlay-info .overlay-toggle {
  right: 0.6rem;
}

.overlay-tools {
  bottom: 2.4rem;
  right: 0.75rem;
  width: 260px;
}

.overlay-tools .overlay-toggle {
  right: 0.6rem;
}

/* The tools panel is anchored to the bottom; keep it inside the map container
   (container height is 100vh - 240px, panel sits 2.4rem above its bottom). */
.overlay-tools .overlay-content {
  max-height: max(12rem, calc(100vh - 240px - 3.4rem));
}

/* Tool button styles */
.tool-group {
  margin-bottom: 0.75rem;
}

.tool-group:last-child {
  margin-bottom: 0;
}

.tool-btn {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  width: 100%;
  padding: 0.45rem 0.7rem;
  background: var(--surface);
  border: 1px solid var(--border-strong);
  border-radius: 5px;
  color: var(--text);
  font-size: 0.88rem;
  text-align: left;
  cursor: pointer;
  transition: all 0.18s;
}

.tool-btn:hover:not(:disabled) {
  background: var(--surface-2);
  border-color: var(--accent);
}

.tool-btn.active {
  background: var(--surface-3);
  border-color: var(--accent);
  color: var(--accent-text);
}

.tool-btn.saved {
  color: var(--success);
  border-color: var(--border-strong);
}

.tool-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.tool-btn.loading {
  opacity: 0.7;
  cursor: wait;
}

.tool-btn-secondary {
  padding: 0.35rem 0.55rem;
  background: var(--surface);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  color: var(--text-muted);
  font-size: 0.82rem;
  cursor: pointer;
  transition: all 0.15s;
}

.tool-btn-secondary:hover:not(:disabled) {
  background: var(--surface-2);
  border-color: var(--accent);
  color: var(--text);
}

.tool-btn-secondary:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.tool-btn-icon {
  padding: 0.3rem 0.5rem;
  background: var(--surface);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  color: var(--text-muted);
  font-size: 0.82rem;
  cursor: pointer;
  line-height: 1;
  transition: all 0.15s;
}

.tool-btn-icon:hover {
  background: var(--surface-2);
  border-color: var(--accent);
  color: var(--text);
}

.tool-btn-icon.active {
  background: var(--surface-3);
  border-color: var(--accent);
  color: var(--accent-text);
}

.tool-sub-panel {
  margin-top: 0.5rem;
  padding: 0.55rem 0.6rem;
  background: rgba(0, 0, 0, 0.25);
  border-radius: 5px;
  border: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.tool-hint {
  margin: 0;
  font-size: 0.78rem;
  color: var(--text-muted);
  line-height: 1.35;
}

.tool-dim {
  font-size: 0.8rem;
  color: var(--text-faint);
  font-style: italic;
}

.tool-error {
  margin: 0.3rem 0 0;
  font-size: 0.78rem;
  color: var(--danger);
}

.measure-info {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 0.85rem;
  color: var(--text);
}

.measure-distance {
  font-weight: 600;
  color: var(--accent-text);
}

/* POI tool sub-elements */
.poi-file-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

.poi-select {
  flex: 1;
  background: var(--bg);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  color: var(--text);
  padding: 0.3rem 0.4rem;
  font-size: 0.8rem;
}

.poi-create-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

.poi-name-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

.poi-input {
  flex: 1;
  background: var(--bg);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  color: var(--text);
  padding: 0.3rem 0.5rem;
  font-size: 0.82rem;
}

.poi-input:focus {
  outline: none;
  border-color: var(--accent);
}

.poi-list {
  max-height: 120px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.poi-list-item {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 0.25rem 0.4rem;
  background: rgba(255, 255, 255, 0.04);
  border-radius: 3px;
  font-size: 0.8rem;
  color: var(--text-muted);
}

.poi-list-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.poi-remove-btn {
  background: none;
  border: none;
  color: var(--text-faint);
  cursor: pointer;
  padding: 0 0.2rem;
  font-size: 0.75rem;
  flex-shrink: 0;
}

.poi-remove-btn:hover {
  color: var(--danger);
}

.poi-save-row {
  display: flex;
  justify-content: flex-end;
}

.maps-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.map-item {
  padding: 0.7rem;
  background: var(--bg);
  border: 2px solid var(--border);
  border-radius: 4px;
  cursor: pointer;
  transition: all 0.2s;
  text-align: left;
  display: flex;
  justify-content: space-between;
  align-items: center;
  color: var(--text);
}

.map-item:hover {
  background: var(--surface);
  border-color: var(--accent);
}

.map-item.active {
  background: var(--surface-3);
  border-color: var(--accent);
}

.map-name {
  font-weight: 600;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
}

.map-size {
  font-size: 0.82rem;
  color: var(--text-muted);
  margin-left: 0.6rem;
  white-space: nowrap;
}

.layer-toggles {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.layer-toggle {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.35rem 0.5rem;
  border-radius: 4px;
  color: var(--text);
}

.layer-toggle:hover {
  background: rgba(245, 165, 36, 0.14);
}

.layer-toggle.disabled {
  opacity: 0.5;
}

.layer-toggle input {
  accent-color: var(--accent);
}

.layer-name {
  font-size: 0.9rem;
}

.status-state,
.error-state {
  padding: 0.7rem;
  border-radius: 6px;
  font-size: 0.85rem;
}

.status-state {
  background: rgba(245, 165, 36, 0.18);
  border: 1px solid rgba(245, 165, 36, 0.4);
  color: var(--text);
}

.error-state {
  background: rgba(164, 45, 45, 0.22);
  border: 1px solid rgba(220, 112, 112, 0.5);
  color: var(--danger);
}

.empty-view {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  font-size: 1.1rem;
  background: rgba(15, 15, 15, 0.45);
  z-index: 6;
}

.no-maps {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.75rem;
  max-width: 24rem;
  padding: 1.5rem;
  text-align: center;
  font-size: 1rem;
  line-height: 1.5;
}

.no-maps h3,
.no-maps p {
  margin: 0;
}

.no-maps h3 {
  color: var(--text);
}

.no-maps-action {
  padding: 0.55rem 1.1rem;
  border-radius: 8px;
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
  text-decoration: none;
}

/* Keep the scale bar clear of the info button and the coordinate bar. */
.map-canvas :deep(.maplibregl-ctrl-bottom-left) {
  left: 4rem;
  bottom: 2.6rem;
}

.map-note {
  position: absolute;
  left: 0.8rem;
  bottom: 0.6rem;
  margin: 0;
  z-index: 7;
  color: var(--text-muted);
  background: rgba(18, 18, 18, 0.65);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.45rem 0.6rem;
  font-size: 0.8rem;
}

.map-error-banner {
  position: absolute;
  top: 0.8rem;
  left: 50%;
  transform: translateX(-50%);
  z-index: 12;
  background: rgba(136, 28, 28, 0.9);
  border: 1px solid rgba(248, 150, 150, 0.8);
  color: var(--danger);
  border-radius: 6px;
  padding: 0.4rem 0.7rem;
  font-size: 0.82rem;
}

/* Coordinate readout in the bottom status bar */
.map-note {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-wrap: wrap;
}

.coord-readout,
.coord-mode-btn {
  background: rgba(0, 0, 0, 0.35);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  color: var(--text);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.76rem;
  line-height: 1.2;
  padding: 0 0.4rem;
  cursor: pointer;
  white-space: nowrap;
}

.coord-readout:hover,
.coord-mode-btn:hover {
  border-color: var(--accent);
}

.coord-source {
  opacity: 0.7;
  margin-right: 0.2rem;
}

.coord-copied {
  color: var(--success);
  margin-left: 0.35rem;
  font-family: inherit;
}

.goto-row,
.marker-row,
.tool-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
  flex-wrap: wrap;
}

.goto-row .poi-input {
  min-width: 0;
}

.place-results {
  list-style: none;
  margin: 0.4rem 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  max-height: 14rem;
  overflow-y: auto;
}

.place-result {
  display: flex;
  align-items: flex-start;
  gap: 0.45rem;
  width: 100%;
  min-width: 0;
  padding: 0.35rem 0.45rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 4px;
  color: var(--text);
  text-align: left;
  cursor: pointer;
}

.place-result:hover,
.place-result.active {
  border-color: var(--accent);
  background: var(--surface-3);
}

.place-result-icon {
  flex: none;
  line-height: 1.3;
}

.place-result-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.place-result-title,
.place-result-detail {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.place-result-title {
  font-size: 0.85rem;
}

.place-result-detail {
  font-size: 0.74rem;
  color: var(--text-muted);
}

.place-search .tool-hint {
  margin-top: 0.35rem;
}

.marker-row {
  margin-top: 0.35rem;
  justify-content: space-between;
  flex-wrap: nowrap;
}

.marker-row .tool-hint {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tool-warning {
  margin: 0.3rem 0 0;
  font-size: 0.78rem;
  color: var(--accent-text);
}

.tool-success {
  margin: 0.3rem 0 0;
  font-size: 0.78rem;
  color: var(--success);
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}

button.poi-list-name {
  background: none;
  border: none;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  padding: 0;
  flex: 1;
  min-width: 0;
}

button.poi-list-name:hover {
  color: var(--accent-text);
}

@media (max-width: 1024px) {
  .maps-container {
    min-height: 560px;
    height: calc(100vh - 220px);
  }

  .overlay-selector,
  .overlay-info {
    width: 260px;
  }

  .overlay-layers,
  .overlay-tools {
    width: 230px;
  }
}

@media (max-width: 768px) {
  .maps-container {
    min-height: 500px;
    height: calc(100vh - 190px);
  }

  .overlay {
    max-width: calc(100% - 1rem);
  }

  .overlay-selector,
  .overlay-layers {
    width: auto;
    left: 0.5rem;
    right: 0.5rem;
  }

  .overlay-selector {
    top: 0.5rem;
  }

  .overlay-layers {
    top: 7rem;
  }

  /* On mobile, info and tools sit side-by-side at the bottom (left vs right)
     to avoid the collapsed toggles (46 px tall) overlapping each other.
     When expanded they grow to full width like the other overlays. */
  .overlay-info {
    bottom: 4rem;
    left: 0.5rem;
    width: auto;
  }

  .overlay-info:not(.collapsed) {
    right: 0.5rem;
  }

  .overlay-tools {
    bottom: 4rem;
    right: 0.5rem;
    width: auto;
  }

  .overlay-tools:not(.collapsed) {
    left: 0.5rem;
  }

  .overlay-tools .overlay-content {
    max-height: max(12rem, calc(100vh - 240px - 5.2rem));
  }

  .overlay-content {
    padding: 0.6rem 0.75rem 0.75rem;
  }

  /* The map credits get the bottom row to themselves: next to the coordinate
     bar there is only room for them on wider screens. */
  .map-canvas :deep(.maplibregl-ctrl-bottom-left) {
    bottom: 4.2rem;
  }

  .map-note {
    left: 0.5rem;
    bottom: 2.4rem;
    font-size: 0.76rem;
    padding: 0.2rem 0.45rem;
  }
}
</style>

<style>
/* MapLibre popups are rendered outside this component, so these are global. */
.fyr-map-popup {
  font-size: 0.82rem;
  color: #222;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}

.fyr-map-popup-coord {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.78rem;
}

.fyr-map-popup-actions {
  display: flex;
  gap: 0.35rem;
  margin-top: 0.3rem;
}

.fyr-map-popup-actions button {
  border: 1px solid var(--accent);
  background: #eef0ff;
  color: #2d3f8a;
  border-radius: 4px;
  padding: 0.15rem 0.45rem;
  font-size: 0.78rem;
  cursor: pointer;
}
</style>
