<template>
  <div class="app-container">
    <a href="#page-content" class="skip-link">{{ t('app.skipToContent') }}</a>
    <nav class="navbar">
      <div class="navbar-left">
        <div class="navbar-brand">
          <img src="/assets/fyr-icon.svg" alt="Fyr" class="brand-icon" />
          <h1>Fyr</h1>
        </div>
        <div class="navbar-context">
          <p class="context-kicker">{{ headerSummary }}</p>
          <h2>{{ pageTitle }}</h2>
        </div>
      </div>
      <div class="navbar-center">
        <div v-if="mobileMenuOpen" class="menu-backdrop" aria-hidden="true" @click="mobileMenuOpen = false"></div>
        <ul id="primary-navigation" class="navbar-menu" :class="{ 'mobile-open': mobileMenuOpen }">
          <li><router-link to="/" :class="{ active: $route.name === 'Home' }" :aria-current="$route.name === 'Home' ? 'page' : undefined">{{ t('nav.home') }}</router-link></li>
          <li><router-link to="/maps" :class="{ active: $route.name === 'Maps' }" :aria-current="$route.name === 'Maps' ? 'page' : undefined">{{ t('nav.maps') }}</router-link></li>
          <li><router-link to="/books" :class="{ active: $route.name === 'Books' }" :aria-current="$route.name === 'Books' ? 'page' : undefined">{{ t('nav.books') }}</router-link></li>
          <li v-if="showAdminNav"><router-link to="/content" :class="{ active: $route.name === 'ContentManager' }" :aria-current="$route.name === 'ContentManager' ? 'page' : undefined">{{ t('nav.content') }}</router-link></li>
          <li v-if="boardFeed.enabled"><router-link to="/messages" :class="{ active: $route.name === 'Messages' }" :aria-current="$route.name === 'Messages' ? 'page' : undefined">{{ t('nav.messages') }}<span v-if="boardFeed.unread" class="nav-badge" :aria-label="t('app.unread', { count: boardFeed.unread }, boardFeed.unread)">{{ boardFeed.unread > 99 ? '99+' : boardFeed.unread }}</span></router-link></li>
          <li><router-link to="/assistant" :class="{ active: $route.name === 'Assistant' }" :aria-current="$route.name === 'Assistant' ? 'page' : undefined">{{ t('nav.assistant') }}</router-link></li>
          <li><router-link to="/tools" :class="{ active: $route.name === 'Tools' }" :aria-current="$route.name === 'Tools' ? 'page' : undefined">{{ t('nav.tools') }}</router-link></li>
          <li v-if="showAdminNav"><router-link to="/settings" :class="{ active: $route.name === 'Settings' }" :aria-current="$route.name === 'Settings' ? 'page' : undefined">{{ t('nav.settings') }}</router-link></li>
          <li class="menu-only-mobile"><router-link to="/search" :class="{ active: $route.name === 'Search' }" :aria-current="$route.name === 'Search' ? 'page' : undefined">{{ t('common.search') }}</router-link></li>
        </ul>
      </div>
      <div class="navbar-right">
        <HeaderSearch />
        <LanguageSwitcher compact class="header-language" />
        <div class="clock-panel">
          <span class="clock-time">{{ currentTime }}</span>
          <span class="clock-day">{{ currentWeekday }}</span>
          <span class="clock-date">{{ currentDate }}</span>
        </div>
        <div v-if="authState.requiresAuth && !authState.readonly" class="auth-badge">
          <template v-if="authState.authenticated">
            <span class="auth-label auth-on">{{ t('app.admin') }}</span>
            <button class="auth-btn" @click="handleLogout" :title="t('app.logout')">{{ t('app.logout') }}</button>
          </template>
          <template v-else>
            <span class="auth-label auth-off">{{ t('app.readonly') }}</span>
            <router-link class="auth-btn" to="/login">{{ t('app.login') }}</router-link>
          </template>
        </div>
        <div v-else-if="authState.readonly" class="auth-badge">
          <span class="auth-label auth-off" :title="t('app.readonlyEnv', { env: 'FYR_READONLY' })">{{ t('app.readonly') }}</span>
        </div>
      </div>
    </nav>

    <main id="page-content" class="page-content" tabindex="-1">
      <router-view />
    </main>

    <nav class="bottom-nav" :aria-label="t('app.bottomNav')">
      <router-link
        v-for="item in bottomItems"
        :key="item.to"
        :to="item.to"
        class="bottom-item"
        :class="{ active: $route.name === item.name }"
        :aria-current="$route.name === item.name ? 'page' : undefined"
      >
        <span class="bottom-icon" aria-hidden="true">{{ item.icon }}</span>
        <span class="bottom-label">{{ item.label }}</span>
        <span v-if="item.badge" class="bottom-badge" :aria-label="t('app.unread', { count: item.badge }, item.badge)">{{ item.badge > 99 ? '99+' : item.badge }}</span>
      </router-link>
      <button
        type="button"
        class="bottom-item"
        :class="{ active: mobileMenuOpen || moreActive }"
        :aria-expanded="String(mobileMenuOpen)"
        aria-controls="primary-navigation"
        @click="mobileMenuOpen = !mobileMenuOpen"
      >
        <span class="bottom-icon" aria-hidden="true">☰</span>
        <span class="bottom-label">{{ t('app.more') }}</span>
      </button>
    </nav>

    <footer class="app-footer">
      <p>Fyr v0.9.0</p>
    </footer>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { loadAppSettings } from './services/settings'
import { useLocationState } from './services/location'
import { getLocationClock } from './services/locationClock'
import { loadAuthStatus, logout, useAuthState, isAdminLocked } from './services/auth'
import HeaderSearch from './components/HeaderSearch.vue'
import LanguageSwitcher from './components/LanguageSwitcher.vue'
import { startBoardFeed, useBoardFeed } from './modules/messaging/boardFeed.js'

const route = useRoute()
const { t, locale } = useI18n()
const locationState = useLocationState()
const authState = useAuthState()
const boardFeed = useBoardFeed()
const now = ref(new Date())
let timer = null
const mobileMenuOpen = ref(false)

const pageTitle = computed(() => (route.meta?.titleKey ? t(route.meta.titleKey) : 'Fyr'))
const pageSubtitle = computed(() => (route.meta?.subtitleKey ? t(route.meta.subtitleKey) : t('app.tagline')))
const pageHeaderLabel = computed(() => (route.meta?.headerLabelKey ? t(route.meta.headerLabelKey) : pageSubtitle.value))
const clock = computed(() => getLocationClock(now.value, locationState.location, locale.value))
const currentTime = computed(() => clock.value.timeText)
const currentWeekday = computed(() => formatClockDatePart('weekday', clock.value.dateText))
const currentDate = computed(() => formatClockDatePart('date', clock.value.dateText))
const headerSummary = computed(() => `${pageHeaderLabel.value}`)

// Show the Content Manager nav link only when not locked out.
// isAdminLocked() returns true until auth status is confirmed, so the link
// is hidden during the brief initial load rather than flickering in.
const showAdminNav = computed(() => !isAdminLocked())

// Phone bottom bar: the four destinations used most in the field. Everything
// else (and these too) is in the "More" sheet, which is the desktop menu.
const bottomItems = computed(() => {
  const items = [
    { to: '/', name: 'Home', icon: '🏠', label: t('nav.home') },
    { to: '/maps', name: 'Maps', icon: '🗺️', label: t('nav.maps') },
    { to: '/books', name: 'Books', icon: '📚', label: t('nav.books') }
  ]
  items.push(boardFeed.enabled
    ? { to: '/messages', name: 'Messages', icon: '💬', label: t('nav.messages'), badge: boardFeed.unread }
    : { to: '/search', name: 'Search', icon: '🔎', label: t('common.search') })
  return items
})
const moreActive = computed(() => !bottomItems.value.some((item) => item.name === route.name))

const onKeydown = (event) => {
  if (event.key === 'Escape' && mobileMenuOpen.value) mobileMenuOpen.value = false
}

const handleLogout = async () => {
  await logout()
}

const formatClockDatePart = (kind, fullText) => {
  const parts = String(fullText || '').split(',').map(part => part.trim()).filter(Boolean)

  if (!parts.length) {
    return ''
  }

  if (parts.length === 1) {
    return kind === 'weekday' ? parts[0] : ''
  }

  return kind === 'weekday' ? parts[0] : parts.slice(1).join(', ')
}

onMounted(async () => {
  await Promise.all([
    loadAppSettings().catch(() => {}),
    loadAuthStatus().catch(() => {})
  ])
  startBoardFeed()
  window.addEventListener('keydown', onKeydown)
  timer = window.setInterval(() => {
    now.value = new Date()
  }, 1000)
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  if (timer) {
    window.clearInterval(timer)
  }
})

watch(() => route.fullPath, () => {
  mobileMenuOpen.value = false
})
</script>

<style scoped>
:root {
  --bg-primary: #1a1a1a;
  --bg-secondary: #2a2a2a;
  --text-primary: #e0e0e0;
  --text-secondary: #b0b0b0;
  --navbar-gradient-1: #2a2a3e;
  --navbar-gradient-2: #1a1a2e;
  --card-bg: #262626;
  --border-color: #3a3a3a;
}

.app-container {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
  background: var(--bg-primary);
  color: var(--text-primary);
}

.skip-link {
  position: absolute;
  left: -9999px;
  top: 0;
  z-index: 1000;
  background: #111827;
  color: #fff;
  padding: 0.5rem 0.75rem;
  border-radius: 0 0 0.35rem 0.35rem;
}

.skip-link:focus {
  left: 0.75rem;
}

.navbar {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 1.25rem;
  background: linear-gradient(135deg, var(--navbar-gradient-1) 0%, var(--navbar-gradient-2) 100%);
  color: white;
  padding: 1rem 2rem;
  box-shadow: 0 2px 8px rgba(0,0,0,0.3);
}

.navbar-left {
  display: flex;
  align-items: center;
  gap: 1.25rem;
  flex-wrap: wrap;
  min-width: 0;
}

.navbar-center {
  flex: 1;
  display: flex;
  justify-content: center;
  min-width: 0;
}

.navbar-right {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 0.75rem;
  min-width: 0;
}

.auth-badge {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.3rem 0.6rem;
  border-radius: 0.5rem;
  background: rgba(255, 255, 255, 0.07);
  border: 1px solid rgba(255, 255, 255, 0.1);
  font-size: 0.78rem;
  white-space: nowrap;
}

.auth-label {
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  font-size: 0.72rem;
}

.auth-on {
  color: #86efac;
}

.auth-off {
  color: #fca5a5;
}

.auth-btn {
  background: rgba(255, 255, 255, 0.15);
  border: none;
  border-radius: 0.3rem;
  color: white;
  cursor: pointer;
  font-size: 0.78rem;
  padding: 0.2rem 0.55rem;
  text-decoration: none;
  transition: background 0.2s;
}

.auth-btn:hover {
  background: rgba(255, 255, 255, 0.28);
}

.navbar-brand h1 {
  font-size: 1.5rem;
  margin: 0;
}

.navbar-brand {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.navbar-context {
  display: none;
  flex-direction: column;
  gap: 0.15rem;
  min-width: 0;
}

.context-kicker {
  margin: 0;
  font-size: 0.72rem;
  letter-spacing: 0.12em;
  text-transform: uppercase;
  color: rgba(255, 255, 255, 0.64);
}

.navbar-context h2 {
  margin: 0;
  font-size: 1.05rem;
  font-weight: 600;
  line-height: 1.2;
}

.brand-icon {
  width: 1.5rem;
  height: 1.5rem;
}

.navbar-menu {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  list-style: none;
  gap: 0.25rem;
  margin: 0;
  padding: 0;
  min-width: 0;
}

.menu-only-mobile,
.bottom-nav,
.menu-backdrop {
  display: none;
}

.clock-panel {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 0.15rem;
  min-width: 8rem;
  padding: 0.4rem 0.7rem;
  border-radius: 0.6rem;
  background: rgba(255, 255, 255, 0.08);
  border: 1px solid rgba(255, 255, 255, 0.08);
  max-width: 100%;
}

.clock-time {
  font-size: 1rem;
  font-weight: 700;
}

.clock-day,
.clock-date {
  font-size: 0.75rem;
  color: rgba(255, 255, 255, 0.78);
}

.navbar-menu a {
  color: white;
  text-decoration: none;
  font-weight: 500;
  padding: 0.5rem 1rem;
  border-radius: 4px;
  transition: background 0.3s;
  white-space: nowrap;
}

.nav-badge {
  display: inline-block;
  margin-left: 0.35rem;
  min-width: 1.1rem;
  padding: 0 0.35rem;
  border-radius: 999px;
  background: #e05d5d;
  color: #fff;
  font-size: 0.72rem;
  font-weight: 700;
  line-height: 1.1rem;
  text-align: center;
}

.navbar-menu a:hover {
  background: rgba(255,255,255,0.15);
}

.navbar-menu a.active {
  background: rgba(255,255,255,0.25);
  border-bottom: 2px solid white;
}

.page-content {
  flex: 1;
  padding: 1.25rem 1.5rem 2rem;
  max-width: 100%;
  width: 100%;
  background: var(--bg-primary);
}

.app-footer {
  background: var(--bg-secondary);
  border-top: 1px solid var(--border-color);
  padding: 1rem;
  text-align: center;
  font-size: 0.9rem;
  color: var(--text-secondary);
}

.app-footer a {
  color: #667eea;
  text-decoration: none;
}

.app-footer a:hover {
  text-decoration: underline;
}

@media (max-width: 1440px) {
  .clock-panel {
    min-width: 0;
  }

  .clock-day,
  .clock-date {
    display: none;
  }

  .navbar-menu a {
    padding: 0.45rem 0.65rem;
    font-size: 0.95rem;
  }
}

@media (max-width: 1100px) {
  .navbar {
    padding: 0.75rem 1rem;
    gap: 0.75rem;
  }

  .navbar-menu a {
    padding: 0.45rem 0.65rem;
  }

  .clock-day {
    display: none;
  }
}

/* Phones: compact top bar (brand, page title, search) and a bottom tab bar
   within thumb reach. The full menu becomes the "More" sheet. */
@media (max-width: 768px) {
  .navbar {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.5rem 0.75rem;
    padding: 0.6rem 0.85rem;
    align-items: center;
  }

  .navbar-left {
    flex-wrap: nowrap;
    gap: 0.75rem;
  }

  .navbar-context {
    display: flex;
  }

  .context-kicker {
    display: none;
  }

  .navbar-context h2 {
    font-size: 1rem;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .navbar-brand h1 {
    font-size: 1.2rem;
  }

  .navbar-right {
    grid-column: 1 / -1;
    gap: 0.5rem;
  }

  .navbar-right > :first-child {
    flex: 1;
    min-width: 0;
  }

  .clock-panel {
    display: none;
  }

  .auth-badge {
    padding: 0.25rem 0.45rem;
  }

  .navbar-center {
    display: contents;
  }

  .menu-backdrop {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 900;
    background: rgba(0, 0, 0, 0.5);
  }

  .navbar-menu {
    display: none;
  }

  .navbar-menu.mobile-open {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.5rem;
    position: fixed;
    left: 0;
    right: 0;
    bottom: calc(3.75rem + env(safe-area-inset-bottom, 0px));
    z-index: 901;
    padding: 1rem;
    background: #23263a;
    border-top: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px 14px 0 0;
    box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.4);
  }

  .menu-only-mobile {
    display: list-item;
  }

  .navbar-menu.mobile-open a {
    display: flex;
    align-items: center;
    min-height: 3rem;
    padding: 0.5rem 0.85rem;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.06);
  }

  .navbar-menu.mobile-open a.active {
    border-bottom: none;
    background: rgba(102, 126, 234, 0.35);
  }

  .bottom-nav {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 950;
    height: calc(3.75rem + env(safe-area-inset-bottom, 0px));
    padding-bottom: env(safe-area-inset-bottom, 0px);
    background: #1f2133;
    border-top: 1px solid rgba(255, 255, 255, 0.1);
  }

  .bottom-item {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.15rem;
    min-width: 0;
    background: none;
    border: none;
    color: #a9adc6;
    font: inherit;
    text-decoration: none;
    cursor: pointer;
  }

  .bottom-item.active {
    color: #fff;
  }

  .bottom-item.active .bottom-icon {
    background: rgba(102, 126, 234, 0.4);
  }

  .bottom-icon {
    font-size: 1.2rem;
    line-height: 1;
    padding: 0.2rem 0.9rem;
    border-radius: 999px;
  }

  .bottom-label {
    font-size: 0.7rem;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bottom-badge {
    position: absolute;
    top: 0.3rem;
    left: 55%;
    min-width: 1rem;
    padding: 0 0.3rem;
    border-radius: 999px;
    background: #e05d5d;
    color: #fff;
    font-size: 0.65rem;
    font-weight: 700;
    line-height: 1rem;
  }

  .page-content {
    padding: 0.85rem 0.75rem 1.25rem;
  }

  .app-footer {
    padding-bottom: calc(4.75rem + env(safe-area-inset-bottom, 0px));
  }
}
</style>
