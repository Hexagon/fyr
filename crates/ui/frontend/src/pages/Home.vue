<template>
  <div class="home-page">
    <AlertBanner />

    <section class="today-card" :aria-label="t('home.today')">
      <div class="today-main">
        <p class="today-time">{{ clock.timeText }}</p>
        <p class="today-date">{{ clock.dateText }}</p>
      </div>
      <dl class="today-facts">
        <div>
          <dt>{{ t('home.location') }}</dt>
          <dd>
            <template v-if="locationState.location">{{ locationLabel }}</template>
            <router-link v-else-if="!adminLocked" to="/settings" class="inline-link">{{ t('home.setLocation') }}</router-link>
            <template v-else>{{ t('home.noSavedLocation') }}</template>
          </dd>
        </div>
        <div v-if="clock.sunriseText || clock.sunsetText">
          <dt>{{ t('home.sun') }}</dt>
          <dd>{{ sunSummary }}</dd>
        </div>
        <div v-if="clock.daylightLeftMinutes !== null && clock.daylightLeftMinutes !== undefined">
          <dt>{{ t('home.daylight') }}</dt>
          <dd :class="{ 'daylight-low': clock.daylightLeftMinutes > 0 && clock.daylightLeftMinutes <= 60 }">{{ daylightText }}</dd>
        </div>
      </dl>
    </section>

    <nav class="quick-grid" :aria-label="t('home.quickAccess')">
      <router-link v-for="tile in tiles" :key="tile.to" :to="tile.to" class="quick-tile">
        <span class="quick-icon" aria-hidden="true">{{ tile.icon }}</span>
        <span class="quick-label">{{ tile.label }}</span>
        <span class="quick-status" :class="{ muted: tile.empty }">{{ tile.status }}</span>
      </router-link>
    </nav>

    <section v-if="continueReading.length" class="panel continue-section" aria-labelledby="continue-reading-heading">
      <h3 id="continue-reading-heading">📖 {{ t('home.continueReading') }}</h3>
      <ul class="continue-list">
        <li v-for="item in continueReading" :key="item.filename">
          <router-link
            :to="item.href"
            class="continue-card"
            :aria-label="t('home.resumeBook', { title: item.title })"
          >
            <span class="continue-title-row">
              <span class="continue-title">{{ item.title }}</span>
              <span class="continue-format">{{ item.format }}</span>
            </span>
            <span v-if="item.positionLabel" class="continue-position">{{ item.positionLabel }}</span>
            <span class="continue-meta">
              {{ formatRelativeTime(item.lastOpened) }}<template v-if="item.bookmarkCount"> · {{ t('home.bookmarkCount', { count: item.bookmarkCount }, item.bookmarkCount) }}</template>
            </span>
          </router-link>
        </li>
      </ul>
    </section>

    <section v-if="status && !adminLocked && !checklistComplete" class="panel checklist" aria-labelledby="readiness-heading">
      <div class="checklist-header">
        <div>
          <h3 id="readiness-heading">🧭 {{ t('home.readiness.title') }}</h3>
          <p class="small">{{ t('home.readiness.intro') }}</p>
        </div>
        <p class="checklist-progress" :aria-label="t('home.readiness.progress', { done: checklistDone, total: checklist.length })">
          <span class="progress-count">{{ checklistDone }}/{{ checklist.length }}</span>
          <span class="progress-bar" aria-hidden="true"><span :style="{ width: `${(checklistDone / checklist.length) * 100}%` }"></span></span>
        </p>
      </div>
      <ul class="checklist-items">
        <li v-for="item in checklist" :key="item.id" class="checklist-item" :class="{ done: item.done }">
          <span class="check-mark" aria-hidden="true">{{ item.done ? '✓' : '' }}</span>
          <div class="check-copy">
            <p class="check-title">
              {{ t(`home.readiness.${item.id}.title`) }}
              <span v-if="item.optional" class="check-tag">{{ t('home.readiness.optional') }}</span>
              <span class="visually-hidden">— {{ item.done ? t('home.readiness.done') : t('home.readiness.todo') }}</span>
            </p>
            <p v-if="!item.done" class="small">{{ t(`home.readiness.${item.id}.hint`) }}</p>
          </div>
          <router-link v-if="!item.done" :to="item.to" class="check-action">{{ t(`home.readiness.${item.id}.action`) }}</router-link>
        </li>
      </ul>
    </section>

    <section v-if="status && adminLocked && libraryEmpty" class="panel empty-note">
      <p>{{ t('home.emptyGuest') }}</p>
    </section>

    <section v-if="storage && !adminLocked" class="panel storage-section" aria-labelledby="storage-heading">
      <div class="storage-header">
        <h3 id="storage-heading">💾 {{ t('home.storageUsage') }}</h3>
        <router-link to="/content" class="inline-link">{{ t('home.manageContent') }} &rarr;</router-link>
      </div>
      <p class="storage-summary">
        {{ storageSummary }}
      </p>
      <div
        v-if="usedFraction !== null"
        class="storage-bar"
        :class="{ low: lowDisk }"
        role="meter"
        :aria-valuenow="Math.round(usedFraction * 100)"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-label="t('home.diskUsed')"
      >
        <span :style="{ width: `${Math.max(usedFraction * 100, 1)}%` }"></span>
      </div>
      <p v-if="lowDisk" class="storage-warning" role="status">⚠️ {{ t('home.lowDisk') }}</p>
      <details class="storage-details">
        <summary>{{ t('home.details') }}</summary>
        <dl class="details-list">
          <div><dt>{{ t('home.dataDirectory') }}</dt><dd><code>{{ storage.data_dir }}</code></dd></div>
          <div v-for="cat in categoryRows" :key="cat.key"><dt>{{ cat.label }}</dt><dd>{{ cat.summary }}</dd></div>
          <div v-if="status?.tls?.fingerprint_sha256">
            <dt>{{ t('home.tlsCertificate', { mode: status.tls.mode }) }}</dt>
            <dd><code class="fingerprint">{{ status.tls.fingerprint_sha256 }}</code></dd>
          </div>
          <div v-if="status"><dt>{{ t('home.server') }}</dt><dd>{{ t('home.serverRunning', { version: status.version }) }}</dd></div>
        </dl>
      </details>
    </section>

    <div v-if="loading" class="loading" role="status" aria-live="polite" aria-busy="true">
      <span class="spinner" aria-hidden="true"></span>
      <p>{{ t('home.loading') }}</p>
    </div>
    <div v-if="error" class="error-message" role="alert" aria-live="assertive">
      <p>⚠️ {{ error }}</p>
      <p class="small">{{ t('home.errorHint') }}</p>
    </div>
  </div>
</template>

<script setup>
import { computed, ref, onBeforeUnmount, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { apiService } from '../services/api'
import { useLocationState } from '../services/location'
import { getLocationClock } from '../services/locationClock'
import { isAdminLocked } from '../services/auth'
import { progressStore } from '../modules/library/progress'
import { formatRelativeTime, selectContinueReading } from '../modules/library/continueReading'
import { useBoardFeed } from '../modules/messaging/boardFeed.js'
import AlertBanner from '../modules/messaging/AlertBanner.vue'
import { buildReadinessChecklist } from '../services/readiness.js'

const { t, locale } = useI18n()
const status = ref(null)
const storage = ref(null)
const loading = ref(true)
const error = ref(null)
const locationState = useLocationState()
const boardFeed = useBoardFeed()
const now = ref(new Date())
let timer = null

const adminLocked = computed(() => isAdminLocked())

const clock = computed(() => getLocationClock(now.value, locationState.location, locale.value))
const locationLabel = computed(() => {
  const loc = locationState.location
  if (!loc) return t('home.noSavedLocation')
  return loc.label?.trim() || `${loc.latitude.toFixed(3)}, ${loc.longitude.toFixed(3)}`
})
const sunSummary = computed(() => {
  const parts = []
  if (clock.value.sunriseText) parts.push(`↑ ${clock.value.sunriseText}`)
  if (clock.value.sunsetText) parts.push(`↓ ${clock.value.sunsetText}`)
  return parts.join('  ')
})
const daylightText = computed(() => {
  const minutes = clock.value.daylightLeftMinutes
  if (!minutes) return t('home.sunDown')
  const hours = Math.floor(minutes / 60)
  const mins = minutes % 60
  return hours
    ? t('home.daylightLeftHours', { hours, minutes: mins })
    : t('home.daylightLeftMinutes', { minutes: mins })
})

const count = (key) => status.value?.content_count?.[key] || 0

const tiles = computed(() => {
  const list = [
    {
      to: '/maps', icon: '🗺️', label: t('nav.maps'),
      empty: !count('maps'),
      status: count('maps') ? t('home.tiles.maps', { count: count('maps') }, count('maps')) : t('home.tiles.noMaps')
    },
    {
      to: '/books', icon: '📚', label: t('nav.books'),
      empty: !count('books'),
      status: count('books') ? t('home.tiles.books', { count: count('books') }, count('books')) : t('home.tiles.noBooks')
    },
    { to: '/search', icon: '🔎', label: t('common.search'), status: t('home.tiles.search') }
  ]
  if (boardFeed.enabled) {
    list.push({
      to: '/messages', icon: '💬', label: t('nav.messages'),
      status: boardFeed.unread ? t('app.unread', { count: boardFeed.unread }, boardFeed.unread) : t('home.tiles.messages')
    })
  }
  list.push(
    {
      to: '/assistant', icon: '🤖', label: t('nav.assistant'),
      empty: !count('models'),
      status: count('models') ? t('home.tiles.models', { count: count('models') }, count('models')) : t('home.tiles.noModels')
    },
    { to: '/tools', icon: '🧰', label: t('nav.tools'), status: t('home.tiles.tools') }
  )
  return list
})

const libraryEmpty = computed(() => !count('maps') && !count('books'))

const checklist = computed(() => buildReadinessChecklist(status.value?.content_count, Boolean(locationState.location)))
const checklistDone = computed(() => checklist.value.filter((item) => item.done).length)
const checklistComplete = computed(() => checklistDone.value === checklist.value.length)

const usedFraction = computed(() => {
  const cap = storage.value?.capacity_bytes
  const free = storage.value?.free_bytes
  if (!cap || free === null || free === undefined) return null
  return Math.min(1, Math.max(0, (cap - free) / cap))
})
// Warn when the disk holding DATA_DIR is nearly full: downloads would fail.
const lowDisk = computed(() => {
  const free = storage.value?.free_bytes
  const cap = storage.value?.capacity_bytes
  if (free === null || free === undefined || !cap) return false
  return free < 2 * 1024 ** 3 || free / cap < 0.05
})
const storageSummary = computed(() => {
  const s = storage.value
  if (!s) return ''
  return s.capacity_human && s.free_human
    ? t('home.storageLine', { used: s.total_human, free: s.free_human, capacity: s.capacity_human })
    : t('home.storageLineShort', { used: s.total_human })
})
const categoryRows = computed(() => ['maps', 'books', 'poi', 'models', 'misc'].map((key) => {
  const info = storage.value?.by_category?.[key]
  const files = typeof info?.files === 'number' ? info.files : 0
  return {
    key,
    label: t(`home.${key}`),
    summary: info ? `${t('common.fileCount', { count: files }, files)} · ${info.human}` : t('home.storagePending')
  }
}))

// Continue reading: recent books from this browser's progress store, limited
// to files still present in the library listing.
const continueReading = ref([])

const loadContinueReading = async () => {
  const recent = progressStore.listRecent(30)
  if (!recent.length) return
  try {
    const response = await apiService.getBooks()
    continueReading.value = selectContinueReading(recent, response.data || [], 6)
  } catch {
    continueReading.value = []
  }
}

onMounted(async () => {
  timer = window.setInterval(() => { now.value = new Date() }, 15_000)
  loadContinueReading()
  try {
    const response = await apiService.getStatus()
    status.value = response.data

    const storageResponse = await apiService.getStorage()
    storage.value = storageResponse.data
  } catch (err) {
    error.value = apiService.handleError(err)
  } finally {
    loading.value = false
  }
})

onBeforeUnmount(() => {
  if (timer) window.clearInterval(timer)
})
</script>

<style scoped>
.home-page {
  display: flex;
  flex-direction: column;
  gap: 1.25rem;
  max-width: 1100px;
  margin: 0 auto;
  width: 100%;
}

.panel {
  background: #2a2a2a;
  padding: 1rem 1.1rem;
  border-radius: 10px;
  box-shadow: 0 2px 8px rgba(0,0,0,0.3);
}

.panel h3 {
  color: #e0e0e0;
  margin: 0 0 0.35rem;
  font-size: 1rem;
}

.small {
  font-size: 0.85rem;
  color: #a0a0a0;
  margin: 0.2rem 0 0;
  line-height: 1.4;
}

.inline-link {
  color: #8db2ff;
  text-decoration: none;
  font-size: 0.88rem;
}

.inline-link:hover,
.inline-link:focus-visible {
  text-decoration: underline;
}

/* Today */
.today-card {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem 2rem;
  padding: 1rem 1.25rem;
  border-radius: 12px;
  background: linear-gradient(135deg, #2b2f45 0%, #23263a 100%);
  border: 1px solid rgba(255, 255, 255, 0.06);
}

.today-time {
  margin: 0;
  font-size: 2.4rem;
  font-weight: 700;
  line-height: 1;
  letter-spacing: -0.02em;
  color: #fff;
  font-variant-numeric: tabular-nums;
}

.today-date {
  margin: 0.35rem 0 0;
  color: #c3c8e0;
  font-size: 0.95rem;
  text-transform: capitalize;
}

.today-facts {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(9rem, auto));
  gap: 0.5rem 1.75rem;
  margin: 0;
}

.today-facts dt {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: #9aa0bd;
}

.today-facts dd {
  margin: 0.15rem 0 0;
  color: #f0f0f0;
  font-size: 0.98rem;
  font-variant-numeric: tabular-nums;
}

.daylight-low {
  color: #ffb86b !important;
}

/* Quick access */
.quick-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.75rem;
}

.quick-tile {
  display: grid;
  grid-template-columns: auto 1fr;
  grid-template-rows: auto auto;
  column-gap: 0.7rem;
  align-items: center;
  padding: 0.9rem 1rem;
  min-height: 4.25rem;
  align-content: center;
  background: #2a2a2a;
  border: 1px solid #353535;
  border-radius: 10px;
  color: #e8e8e8;
  text-decoration: none;
  transition: border-color 0.15s ease, background 0.15s ease;
}

.quick-tile:hover,
.quick-tile:focus-visible {
  border-color: #667eea;
  background: #30314a;
}

.quick-tile:focus-visible {
  outline: 2px solid #8db2ff;
  outline-offset: 2px;
}

.quick-icon {
  grid-row: span 2;
  font-size: 1.6rem;
  line-height: 1;
}

.quick-label {
  font-weight: 600;
  font-size: 1rem;
}

.quick-status {
  font-size: 0.8rem;
  line-height: 1.3;
  color: #8db2ff;
}

.quick-status.muted {
  color: #8a8a8a;
}

/* Continue reading */
.continue-section {
  border-left: 4px solid #40c0b5;
}

.continue-section h3 {
  margin-bottom: 0.75rem;
}

.continue-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 0.75rem;
}

.continue-card {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  height: 100%;
  background: #1a1a1a;
  border: 1px solid #3a3a3a;
  border-radius: 6px;
  padding: 0.7rem 0.8rem;
  color: #e0e0e0;
  text-decoration: none;
  transition: border-color 0.2s ease;
}

.continue-card:hover,
.continue-card:focus-visible {
  border-color: #40c0b5;
}

.continue-card:focus-visible {
  outline: 2px solid #40c0b5;
  outline-offset: 2px;
}

.continue-title-row {
  display: flex;
  gap: 0.4rem;
  align-items: center;
}

.continue-title {
  flex: 1;
  min-width: 0;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.continue-format {
  background: rgba(64, 192, 181, 0.2);
  border: 1px solid rgba(64, 192, 181, 0.5);
  color: #b9fff6;
  border-radius: 999px;
  padding: 0.05rem 0.4rem;
  font-size: 0.68rem;
}

.continue-position {
  color: #b0b0b0;
  font-size: 0.8rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.continue-meta {
  color: #808080;
  font-size: 0.75rem;
}

/* Readiness checklist */
.checklist {
  border-left: 4px solid #e0a84d;
}

.checklist-header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: flex-start;
  gap: 0.75rem;
  margin-bottom: 0.75rem;
}

.checklist-progress {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  margin: 0;
}

.progress-count {
  font-weight: 700;
  color: #f2c77b;
  font-variant-numeric: tabular-nums;
}

.progress-bar {
  display: block;
  width: 7rem;
  height: 0.45rem;
  border-radius: 999px;
  background: #1a1a1a;
  overflow: hidden;
}

.progress-bar span {
  display: block;
  height: 100%;
  background: #e0a84d;
  border-radius: 999px;
}

.checklist-items {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 0.5rem;
}

.checklist-item {
  display: grid;
  grid-template-columns: auto 1fr auto;
  align-items: center;
  gap: 0.75rem;
  padding: 0.65rem 0.75rem;
  border-radius: 8px;
  background: #1f1f1f;
  border: 1px solid #333;
}

.checklist-item.done {
  opacity: 0.7;
}

.check-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 1.5rem;
  height: 1.5rem;
  border-radius: 50%;
  border: 2px solid #5a5a5a;
  font-weight: 700;
  font-size: 0.85rem;
}

.checklist-item.done .check-mark {
  border-color: #4caf7a;
  background: #2d5a3d;
  color: #a8f0c4;
}

.check-copy {
  min-width: 0;
}

.check-title {
  margin: 0;
  font-weight: 600;
  color: #e8e8e8;
}

.check-tag {
  margin-left: 0.35rem;
  padding: 0.05rem 0.4rem;
  border-radius: 999px;
  border: 1px solid #555;
  color: #aaa;
  font-size: 0.68rem;
  font-weight: 500;
  vertical-align: middle;
}

.check-action {
  white-space: nowrap;
  padding: 0.45rem 0.8rem;
  border-radius: 6px;
  background: #667eea;
  color: #fff;
  text-decoration: none;
  font-size: 0.85rem;
  font-weight: 600;
}

.check-action:hover,
.check-action:focus-visible {
  background: #7b90f0;
}

.empty-note p {
  margin: 0;
  color: #c0c0c0;
}

/* Storage */
.storage-section {
  border-left: 4px solid #667eea;
}

.storage-header {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 0.75rem;
  flex-wrap: wrap;
}

.storage-summary {
  margin: 0.25rem 0 0.6rem;
  color: #d0d0d0;
  font-size: 0.92rem;
}

.storage-bar {
  height: 0.55rem;
  border-radius: 999px;
  background: #1a1a1a;
  overflow: hidden;
}

.storage-bar span {
  display: block;
  height: 100%;
  background: #667eea;
}

.storage-bar.low span {
  background: #e05d5d;
}

.storage-warning {
  margin: 0.5rem 0 0;
  color: #ff8a8a;
  font-size: 0.85rem;
}

.storage-details {
  margin-top: 0.75rem;
  font-size: 0.85rem;
  color: #a5a5a5;
}

.storage-details summary {
  cursor: pointer;
  color: #9a9a9a;
}

.details-list {
  display: grid;
  gap: 0.4rem;
  margin: 0.6rem 0 0;
}

.details-list div {
  display: flex;
  justify-content: space-between;
  gap: 1rem;
  padding-top: 0.4rem;
  border-top: 1px solid rgba(255, 255, 255, 0.06);
}

.details-list dt {
  color: #8d8d8d;
}

.details-list dd {
  margin: 0;
  color: #d0d0d0;
  text-align: right;
  min-width: 0;
  overflow-wrap: anywhere;
}

.details-list code {
  background: #1a1a1a;
  padding: 0.1rem 0.3rem;
  border-radius: 3px;
  color: #90ee90;
}

.fingerprint {
  word-break: break-all;
}

/* States */
.loading, .error-message {
  padding: 2rem;
  text-align: center;
  background: #2a2a2a;
  border-radius: 8px;
  color: #b0b0b0;
}

.spinner {
  display: inline-block;
  width: 1.3rem;
  height: 1.3rem;
  border: 2px solid rgba(255, 255, 255, 0.25);
  border-top-color: #8db2ff;
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

.error-message {
  background: #3d2a2a;
  color: #ff6b6b;
  border-left: 4px solid #ff6b6b;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}

@media (max-width: 600px) {
  .quick-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.6rem;
  }

  .quick-tile {
    padding: 0.75rem;
  }

  .today-time {
    font-size: 2rem;
  }

  .checklist-item {
    grid-template-columns: auto 1fr;
  }

  .check-action {
    grid-column: 2;
    justify-self: start;
  }
}
</style>
