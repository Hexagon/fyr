<template>
  <div class="home-page">
    <AlertBanner />

    <section class="today" :aria-label="t('home.today')">
      <div class="today-main">
        <p class="today-time">{{ clock.timeText }}</p>
        <p class="today-date">{{ clock.dateText }}</p>
      </div>
      <dl class="today-facts">
        <div class="fact">
          <dt><Icon name="pin" :size="14" />{{ t('home.location') }}</dt>
          <dd>
            <template v-if="locationState.location">{{ locationLabel }}</template>
            <router-link v-else-if="!adminLocked" to="/settings" class="inline-link">{{ t('home.setLocation') }}</router-link>
            <template v-else>{{ t('home.noSavedLocation') }}</template>
          </dd>
        </div>
        <div v-if="clock.sunriseText || clock.sunsetText" class="fact">
          <dt><Icon name="sunrise" :size="14" />{{ t('home.sun') }}</dt>
          <dd class="sun-times">
            <span v-if="clock.sunriseText"><Icon name="sunrise" :size="15" class="sun-up" />{{ clock.sunriseText }}</span>
            <span v-if="clock.sunsetText"><Icon name="sunset" :size="15" class="sun-down" />{{ clock.sunsetText }}</span>
          </dd>
        </div>
        <div v-if="clock.daylightLeftMinutes !== null && clock.daylightLeftMinutes !== undefined" class="fact">
          <dt><Icon name="sunset" :size="14" />{{ t('home.daylight') }}</dt>
          <dd :class="{ 'daylight-low': clock.daylightLeftMinutes > 0 && clock.daylightLeftMinutes <= 60 }">{{ daylightText }}</dd>
        </div>
      </dl>
    </section>

    <nav class="quick-grid" :aria-label="t('home.quickAccess')">
      <router-link v-for="tile in tiles" :key="tile.to" :to="tile.to" class="quick-tile" :class="{ empty: tile.empty }">
        <span class="quick-icon"><Icon :name="tile.icon" :size="20" /></span>
        <span class="quick-text">
          <span class="quick-label">{{ tile.label }}</span>
          <span class="quick-status">{{ tile.status }}</span>
        </span>
        <Icon name="chevron" :size="16" class="quick-chevron" />
      </router-link>
    </nav>

    <section v-if="continueReading.length" class="card" aria-labelledby="continue-reading-heading">
      <h3 id="continue-reading-heading" class="card-title"><Icon name="book" :size="17" />{{ t('home.continueReading') }}</h3>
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

    <section v-if="status && !adminLocked && !checklistComplete" class="card checklist" aria-labelledby="readiness-heading">
      <div class="card-head">
        <div>
          <h3 id="readiness-heading" class="card-title"><Icon name="shield" :size="17" class="accent-icon" />{{ t('home.readiness.title') }}</h3>
          <p class="card-sub">{{ t('home.readiness.intro') }}</p>
        </div>
        <p class="progress" :aria-label="t('home.readiness.progress', { done: checklistDone, total: checklist.length })">
          <span class="progress-ring" :style="{ '--p': checklistDone / checklist.length }" aria-hidden="true"></span>
          <span class="progress-count">{{ checklistDone }}/{{ checklist.length }}</span>
        </p>
      </div>
      <ul class="checklist-items">
        <li v-for="item in checklist" :key="item.id" class="check-item" :class="{ done: item.done }">
          <span class="check-mark" aria-hidden="true"><Icon v-if="item.done" name="check" :size="13" :stroke="3" /></span>
          <div class="check-copy">
            <p class="check-title">
              {{ t(`home.readiness.${item.id}.title`) }}
              <span v-if="item.optional" class="check-tag">{{ t('home.readiness.optional') }}</span>
              <span class="visually-hidden">— {{ item.done ? t('home.readiness.done') : t('home.readiness.todo') }}</span>
            </p>
            <p v-if="!item.done" class="check-hint">{{ t(`home.readiness.${item.id}.hint`) }}</p>
          </div>
          <router-link v-if="!item.done" :to="item.to" class="check-action">
            {{ t(`home.readiness.${item.id}.action`) }}
          </router-link>
        </li>
      </ul>
    </section>

    <section v-if="status && adminLocked && libraryEmpty" class="card empty-note">
      <p>{{ t('home.emptyGuest') }}</p>
    </section>

    <section v-if="storage && !adminLocked" class="card storage" aria-labelledby="storage-heading">
      <div class="card-head">
        <h3 id="storage-heading" class="card-title"><Icon name="drive" :size="17" />{{ t('home.storageUsage') }}</h3>
        <router-link to="/content" class="inline-link">{{ t('home.manageContent') }} &rarr;</router-link>
      </div>
      <p class="storage-summary">{{ storageSummary }}</p>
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
        <span class="bar-fyr" :style="{ width: `${Math.max(fyrFraction * 100, 1)}%` }"></span>
        <span class="bar-other" :style="{ width: `${Math.max(usedFraction - fyrFraction, 0) * 100}%` }"></span>
      </div>
      <p v-if="usedFraction !== null" class="storage-legend" aria-hidden="true">
        <span><i class="swatch swatch-fyr"></i>Fyr</span>
        <span><i class="swatch swatch-other"></i>{{ t('home.storageOther') }}</span>
      </p>
      <p v-if="lowDisk" class="storage-warning" role="status"><Icon name="alert" :size="15" />{{ t('home.lowDisk') }}</p>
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

    <div v-if="loading" class="state" role="status" aria-live="polite" aria-busy="true">
      <span class="spinner" aria-hidden="true"></span>
      <p>{{ t('home.loading') }}</p>
    </div>
    <div v-if="error" class="state error" role="alert" aria-live="assertive">
      <p>{{ error }}</p>
      <p class="card-sub">{{ t('home.errorHint') }}</p>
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
import Icon from '../components/Icon.vue'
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
      to: '/maps', icon: 'map', label: t('nav.maps'),
      empty: !count('maps'),
      status: count('maps') ? t('home.tiles.maps', { count: count('maps') }, count('maps')) : t('home.tiles.noMaps')
    },
    {
      to: '/books', icon: 'book', label: t('nav.books'),
      empty: !count('books'),
      status: count('books') ? t('home.tiles.books', { count: count('books') }, count('books')) : t('home.tiles.noBooks')
    },
    { to: '/search', icon: 'search', label: t('common.search'), status: t('home.tiles.search') }
  ]
  if (boardFeed.enabled) {
    list.push({
      to: '/messages', icon: 'message', label: t('nav.messages'),
      status: boardFeed.unread ? t('app.unread', { count: boardFeed.unread }, boardFeed.unread) : t('home.tiles.messages')
    })
  }
  list.push(
    {
      to: '/assistant', icon: 'bot', label: t('nav.assistant'),
      empty: !count('models'),
      status: count('models') ? t('home.tiles.models', { count: count('models') }, count('models')) : t('home.tiles.noModels')
    },
    { to: '/tools', icon: 'wrench', label: t('nav.tools'), status: t('home.tiles.tools') }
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
// Fyr's own share of the disk, drawn separately so "110 KB used" next to a
// mostly full bar does not read as a contradiction.
const fyrFraction = computed(() => {
  const cap = storage.value?.capacity_bytes
  if (!cap || usedFraction.value === null) return 0
  return Math.min(usedFraction.value, (storage.value?.total_bytes || 0) / cap)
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
  gap: 1rem;
  max-width: 1040px;
  margin: 0 auto;
  width: 100%;
}

.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  padding: 1rem 1.1rem;
}

.card-head {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: 0.75rem;
  flex-wrap: wrap;
}

.card-title {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0;
  font-size: 0.98rem;
  font-weight: 650;
  color: var(--text);
}

.card-title .icon {
  color: var(--text-muted);
}

.card-title .accent-icon {
  color: var(--accent);
}

.card-sub {
  margin: 0.3rem 0 0;
  color: var(--text-muted);
  font-size: 0.86rem;
  line-height: 1.45;
}

.inline-link {
  color: var(--accent-text);
  text-decoration: none;
  font-size: 0.86rem;
  font-weight: 500;
}

.inline-link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

/* ---------- Today ---------- */
.today {
  position: relative;
  overflow: hidden;
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 1rem 2rem;
  padding: 1.25rem 1.35rem;
  border-radius: var(--radius-lg);
  border: 1px solid var(--border);
  background:
    radial-gradient(90% 120% at 100% 0%, rgba(245, 165, 36, 0.09) 0%, rgba(245, 165, 36, 0) 60%),
    var(--surface);
}

.today-time {
  margin: 0;
  font-size: clamp(2.4rem, 7vw, 3.2rem);
  font-weight: 700;
  line-height: 1;
  letter-spacing: -0.04em;
  color: var(--text);
  font-variant-numeric: tabular-nums;
}

.today-date {
  margin: 0.45rem 0 0;
  color: var(--text-muted);
  font-size: 0.92rem;
}

.today-date::first-letter {
  text-transform: uppercase;
}

.today-facts {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
  margin: 0;
}

.fact {
  min-width: 8.5rem;
  padding: 0.55rem 0.8rem;
  border-radius: var(--radius);
  background: rgba(255, 255, 255, 0.035);
  border: 1px solid rgba(255, 255, 255, 0.06);
}

.fact dt {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.7rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--text-faint);
}

.fact dd {
  margin: 0.2rem 0 0;
  color: var(--text);
  font-size: 0.95rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.sun-times {
  display: flex;
  gap: 0.75rem;
}

.sun-times span {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
}

.sun-up {
  color: var(--accent);
}

.sun-down {
  color: var(--text-muted);
}

.daylight-low {
  color: var(--accent-text) !important;
}

/* ---------- Quick tiles ---------- */
.quick-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.6rem;
}

.quick-tile {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  min-height: 3.9rem;
  padding: 0.7rem 0.8rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  color: var(--text);
  text-decoration: none;
  transition: border-color 0.15s ease, background 0.15s ease, transform 0.15s ease;
}

.quick-tile:hover {
  background: var(--surface-2);
  border-color: var(--border-strong);
}

.quick-tile:active {
  transform: scale(0.985);
}

.quick-icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 2.4rem;
  height: 2.4rem;
  border-radius: 10px;
  background: var(--accent-soft);
  color: var(--accent);
}

.quick-tile.empty .quick-icon {
  background: var(--surface-3);
  color: var(--text-muted);
}

.quick-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
}

.quick-label {
  font-weight: 600;
  font-size: 0.95rem;
}

.quick-status {
  font-size: 0.78rem;
  line-height: 1.3;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.quick-tile.empty .quick-status {
  color: var(--text-faint);
}

.quick-chevron {
  color: var(--text-faint);
  transition: transform 0.15s ease, color 0.15s ease;
}

.quick-tile:hover .quick-chevron {
  color: var(--text-muted);
  transform: translateX(2px);
}

/* ---------- Continue reading ---------- */
.continue-list {
  list-style: none;
  margin: 0.75rem 0 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 0.6rem;
}

.continue-card {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  height: 100%;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 0.7rem 0.8rem;
  color: var(--text);
  text-decoration: none;
  transition: border-color 0.15s ease;
}

.continue-card:hover {
  border-color: var(--accent-line);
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
  background: var(--surface-3);
  color: var(--text-muted);
  border-radius: var(--radius-pill);
  padding: 0.05rem 0.45rem;
  font-size: 0.66rem;
  font-weight: 700;
  letter-spacing: 0.04em;
}

.continue-position {
  color: var(--text-muted);
  font-size: 0.8rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.continue-meta {
  color: var(--text-faint);
  font-size: 0.75rem;
}

/* ---------- Readiness checklist ---------- */
.progress {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin: 0;
}

.progress-ring {
  --p: 0;
  width: 1.6rem;
  height: 1.6rem;
  border-radius: 50%;
  background: conic-gradient(var(--accent) calc(var(--p) * 360deg), var(--surface-3) 0);
  -webkit-mask: radial-gradient(circle, transparent 54%, #000 56%);
  mask: radial-gradient(circle, transparent 54%, #000 56%);
}

.progress-count {
  font-weight: 700;
  font-size: 0.9rem;
  color: var(--text);
  font-variant-numeric: tabular-nums;
}

.checklist-items {
  list-style: none;
  margin: 0.85rem 0 0;
  padding: 0;
  display: grid;
  gap: 0.15rem;
}

.check-item {
  display: grid;
  grid-template-columns: auto 1fr auto;
  align-items: center;
  gap: 0.8rem;
  padding: 0.65rem 0.25rem;
  border-top: 1px solid var(--border);
}

.check-item:first-child {
  border-top: none;
}

.check-mark {
  display: grid;
  place-items: center;
  width: 1.35rem;
  height: 1.35rem;
  border-radius: 50%;
  border: 1.5px dashed var(--border-strong);
  color: var(--on-accent);
}

.check-item.done .check-mark {
  border: none;
  background: var(--success);
  color: #06281a;
}

.check-item.done .check-title {
  color: var(--text-muted);
  font-weight: 500;
}

.check-copy {
  min-width: 0;
}

.check-title {
  margin: 0;
  font-weight: 600;
  font-size: 0.93rem;
  color: var(--text);
}

.check-hint {
  margin: 0.15rem 0 0;
  font-size: 0.82rem;
  color: var(--text-muted);
  line-height: 1.4;
}

.check-tag {
  margin-left: 0.35rem;
  padding: 0.05rem 0.45rem;
  border-radius: var(--radius-pill);
  background: var(--surface-3);
  color: var(--text-muted);
  font-size: 0.66rem;
  font-weight: 600;
  vertical-align: 0.1em;
}

.check-action {
  display: inline-flex;
  align-items: center;
  height: 2rem;
  padding: 0 0.85rem;
  border-radius: var(--radius-pill);
  background: var(--accent);
  color: var(--on-accent);
  text-decoration: none;
  font-size: 0.82rem;
  font-weight: 650;
  white-space: nowrap;
  transition: background 0.15s ease;
}

.check-action:hover {
  background: var(--accent-strong);
}

.empty-note p {
  margin: 0;
  color: var(--text-muted);
}

/* ---------- Storage ---------- */
.storage-summary {
  margin: 0.5rem 0 0.6rem;
  color: var(--text);
  font-size: 0.9rem;
  font-variant-numeric: tabular-nums;
}

.storage-bar {
  display: flex;
  height: 0.4rem;
  border-radius: var(--radius-pill);
  background: var(--surface-3);
  overflow: hidden;
}

.storage-bar span {
  display: block;
  height: 100%;
}

.storage-bar .bar-fyr,
.swatch-fyr {
  background: var(--accent);
}

.storage-bar .bar-other,
.swatch-other {
  background: var(--text-faint);
}

.storage-bar.low .bar-other,
.storage-bar.low ~ .storage-legend .swatch-other {
  background: var(--danger);
}

.storage-legend {
  display: flex;
  gap: 1rem;
  margin-top: 0.45rem;
  font-size: 0.78rem;
  color: var(--text-muted);
}

.storage-legend span {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
}

.swatch {
  width: 0.6rem;
  height: 0.6rem;
  border-radius: 2px;
}

.storage-warning {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  margin: 0.55rem 0 0;
  color: var(--danger);
  font-size: 0.85rem;
}

.storage-details {
  margin-top: 0.7rem;
  font-size: 0.84rem;
  color: var(--text-muted);
}

.storage-details summary {
  cursor: pointer;
  width: fit-content;
  color: var(--text-muted);
}

.storage-details summary:hover {
  color: var(--text);
}

.details-list {
  display: grid;
  gap: 0.35rem;
  margin: 0.6rem 0 0;
}

.details-list div {
  display: flex;
  justify-content: space-between;
  gap: 1rem;
  padding-top: 0.35rem;
  border-top: 1px solid var(--border);
}

.details-list dt {
  color: var(--text-faint);
}

.details-list dd {
  margin: 0;
  color: var(--text);
  text-align: right;
  min-width: 0;
  overflow-wrap: anywhere;
}

.details-list code {
  font-size: 0.8rem;
  background: var(--surface-sunken);
  padding: 0.1rem 0.35rem;
  border-radius: 5px;
  color: var(--text);
}

/* ---------- States ---------- */
.state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.6rem;
  padding: 2rem;
  text-align: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  color: var(--text-muted);
}

.state.error {
  color: var(--danger);
  background: var(--danger-soft);
  border-color: rgba(244, 112, 112, 0.3);
}

.spinner {
  width: 1.3rem;
  height: 1.3rem;
  border: 2px solid var(--surface-3);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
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

@media (max-width: 860px) {
  .quick-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .quick-chevron {
    display: none;
  }
}

@media (max-width: 600px) {
  .home-page {
    gap: 0.75rem;
  }

  .today {
    padding: 1rem;
    gap: 0.85rem;
  }

  .today-facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr));
    gap: 0.45rem;
    width: 100%;
  }

  .fact {
    min-width: 0;
    padding: 0.5rem 0.6rem;
  }

  .fact dd {
    font-size: 0.88rem;
  }

  .sun-times {
    flex-direction: column;
    gap: 0.1rem;
  }

  .quick-tile {
    gap: 0.6rem;
    padding: 0.6rem;
    min-height: 3.5rem;
  }

  .quick-icon {
    width: 2.1rem;
    height: 2.1rem;
    border-radius: 9px;
  }

  .card {
    padding: 0.9rem;
  }

  .check-item {
    grid-template-columns: auto 1fr;
    row-gap: 0.45rem;
  }

  .check-action {
    grid-column: 2;
    justify-self: start;
  }
}
</style>
