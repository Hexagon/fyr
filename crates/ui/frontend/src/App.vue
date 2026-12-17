<template>
  <div class="app-container">
    <a href="#page-content" class="skip-link">{{ t('app.skipToContent') }}</a>
    <header class="topbar">
      <router-link to="/" class="brand" :aria-label="t('nav.home')">
        <img src="/assets/fyr-icon.svg" alt="" class="brand-icon" />
        <span class="brand-name">Fyr</span>
      </router-link>

      <nav class="topnav" :aria-label="t('app.mainNav')">
        <div v-if="mobileMenuOpen" class="menu-backdrop" aria-hidden="true" @click="mobileMenuOpen = false"></div>
        <div id="primary-navigation" class="nav-sheet" :class="{ open: mobileMenuOpen }">
          <span class="sheet-handle" aria-hidden="true"></span>
          <ul class="nav-list">
            <li v-for="item in navItems" :key="item.to" :class="{ 'menu-only-mobile': item.mobileOnly, 'admin-item': item.admin }">
              <router-link
                :to="item.to"
                class="nav-link"
                :class="{ active: $route.name === item.name, 'icon-only': item.admin }"
                :title="item.admin ? item.label : undefined"
                :aria-current="$route.name === item.name ? 'page' : undefined"
              >
                <Icon :name="item.icon" :size="17" />
                <span>{{ item.label }}</span>
                <span v-if="item.badge" class="nav-badge" :aria-label="t('app.unread', { count: item.badge }, item.badge)">{{ item.badge > 99 ? '99+' : item.badge }}</span>
              </router-link>
            </li>
          </ul>
          <div class="sheet-footer">
            <span class="sheet-version">Fyr {{ appVersion }}</span>
          </div>
        </div>
      </nav>

      <div class="topbar-tools">
        <HeaderSearch />
        <LanguageSwitcher compact class="header-language" />
        <time class="clock" :title="clock.dateText">{{ currentTime }}</time>
        <div v-if="authState.requiresAuth && !authState.readonly" class="auth-chip">
          <template v-if="authState.authenticated">
            <span class="auth-dot on" aria-hidden="true"></span>
            <span class="auth-label">{{ t('app.admin') }}</span>
            <button class="auth-btn" type="button" @click="handleLogout" :title="t('app.logout')" :aria-label="t('app.logout')">
              <Icon name="logout" :size="16" />
            </button>
          </template>
          <template v-else>
            <router-link class="auth-btn auth-login" to="/login" :title="t('app.login')">
              <Icon name="login" :size="16" />
              <span class="auth-label">{{ t('app.login') }}</span>
            </router-link>
          </template>
        </div>
        <div v-else-if="authState.readonly" class="auth-chip" :title="t('app.readonlyEnv', { env: 'FYR_READONLY' })">
          <Icon name="lock" :size="15" />
          <span class="auth-label">{{ t('app.readonly') }}</span>
        </div>
      </div>
    </header>

    <main id="page-content" class="page-content" tabindex="-1">
      <h1 v-if="pageTitle" class="visually-hidden">{{ pageTitle }}</h1>
      <router-view />
    </main>

    <nav class="bottom-nav" :aria-label="t('app.bottomNav')">
      <router-link
        v-for="item in bottomItems"
        :key="item.to"
        :to="item.to"
        class="bottom-item"
        :class="{ active: $route.name === item.name && !mobileMenuOpen }"
        :aria-current="$route.name === item.name ? 'page' : undefined"
      >
        <span class="bottom-icon"><Icon :name="item.icon" :size="21" /></span>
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
        <span class="bottom-icon"><Icon name="grid" :size="21" /></span>
        <span class="bottom-label">{{ t('app.more') }}</span>
      </button>
    </nav>

    <footer class="app-footer">
      <p>Fyr {{ appVersion }}</p>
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
import Icon from './components/Icon.vue'
import { startBoardFeed, useBoardFeed } from './modules/messaging/boardFeed.js'

const route = useRoute()
const { t, locale } = useI18n()
const locationState = useLocationState()
const authState = useAuthState()
const boardFeed = useBoardFeed()
const now = ref(new Date())
let timer = null
const mobileMenuOpen = ref(false)

const clock = computed(() => getLocationClock(now.value, locationState.location, locale.value))
const currentTime = computed(() => clock.value.timeText)

// Show the Content Manager nav link only when not locked out.
// isAdminLocked() returns true until auth status is confirmed, so the link
// is hidden during the brief initial load rather than flickering in.
const showAdminNav = computed(() => !isAdminLocked())

/* global __FYR_VERSION__ */
const appVersion = typeof __FYR_VERSION__ === 'string' ? __FYR_VERSION__ : ''

// Full menu: the desktop top bar and the phone "More" sheet.
const navItems = computed(() => [
  { to: '/', name: 'Home', icon: 'home', label: t('nav.home') },
  { to: '/maps', name: 'Maps', icon: 'map', label: t('nav.maps') },
  { to: '/books', name: 'Books', icon: 'book', label: t('nav.books') },
  boardFeed.enabled && { to: '/messages', name: 'Messages', icon: 'message', label: t('nav.messages'), badge: boardFeed.unread },
  { to: '/assistant', name: 'Assistant', icon: 'bot', label: t('nav.assistant') },
  { to: '/tools', name: 'Tools', icon: 'wrench', label: t('nav.tools') },
  // Admin tools: icon-only in the desktop bar (label as tooltip), full tiles in the phone sheet.
  showAdminNav.value && { to: '/content', name: 'ContentManager', icon: 'folder', label: t('nav.content'), admin: true },
  showAdminNav.value && { to: '/settings', name: 'Settings', icon: 'sliders', label: t('nav.settings'), admin: true },
  { to: '/search', name: 'Search', icon: 'search', label: t('common.search'), mobileOnly: true }
].filter(Boolean))

// Phone bottom bar: the four destinations used most in the field. Everything
// else is in the "More" sheet.
const bottomItems = computed(() => [
  { to: '/', name: 'Home', icon: 'home', label: t('nav.home') },
  { to: '/maps', name: 'Maps', icon: 'map', label: t('nav.maps') },
  { to: '/books', name: 'Books', icon: 'book', label: t('nav.books') },
  boardFeed.enabled
    ? { to: '/messages', name: 'Messages', icon: 'message', label: t('nav.messages'), badge: boardFeed.unread }
    : { to: '/search', name: 'Search', icon: 'search', label: t('common.search') }
])
// Each route names itself: a screen-reader heading for the page and the
// browser tab / task switcher title ("Bibliotek · Fyr").
const pageTitle = computed(() => (route.meta.titleKey ? t(route.meta.titleKey) : ''))
watch(pageTitle, (title) => {
  document.title = title ? `${title} · Fyr` : t('app.documentTitle')
}, { immediate: true })

const moreActive = computed(() => !bottomItems.value.some((item) => item.name === route.name))

const onKeydown = (event) => {
  if (event.key === 'Escape' && mobileMenuOpen.value) mobileMenuOpen.value = false
}

const handleLogout = async () => {
  await logout()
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
  }, 5000)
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
.app-container {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
  min-height: 100dvh;
  background: var(--bg);
  color: var(--text);
}

.skip-link {
  position: absolute;
  left: -9999px;
  top: 0;
  z-index: 1000;
  background: var(--accent);
  color: var(--on-accent);
  padding: 0.5rem 0.75rem;
  border-radius: 0 0 var(--radius-sm) var(--radius-sm);
  font-weight: 600;
}

.skip-link:focus {
  left: 0.75rem;
}

/* ---------- Top bar ---------- */
.topbar {
  position: sticky;
  top: 0;
  z-index: 800;
  display: flex;
  align-items: center;
  gap: 1rem;
  height: 3.5rem;
  padding: 0 1.25rem;
  border-bottom: 1px solid var(--border);
}

/* The frosted background lives on a pseudo-element: a backdrop-filter on
   .topbar itself would make it the containing block for position: fixed
   descendants, trapping the phone "More" sheet and its backdrop inside the
   header instead of the viewport. */
.topbar::before {
  content: '';
  position: absolute;
  inset: 0;
  z-index: -1;
  background: rgba(13, 16, 21, 0.78);
  -webkit-backdrop-filter: blur(16px) saturate(150%);
  backdrop-filter: blur(16px) saturate(150%);
  pointer-events: none;
}

.brand {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  color: var(--text);
  text-decoration: none;
  flex: none;
}

.brand-icon {
  width: 1.6rem;
  height: 1.6rem;
  border-radius: 7px;
}

.brand-name {
  font-size: 1.1rem;
  font-weight: 700;
  letter-spacing: -0.02em;
}

.topnav {
  flex: 1;
  min-width: 0;
}

.nav-list {
  display: flex;
  align-items: center;
  gap: 0.15rem;
  list-style: none;
}

.nav-link {
  position: relative;
  display: flex;
  align-items: center;
  gap: 0.45rem;
  height: 2.2rem;
  padding: 0 0.7rem;
  border-radius: var(--radius-sm);
  color: var(--text-muted);
  font-size: 0.9rem;
  font-weight: 500;
  text-decoration: none;
  white-space: nowrap;
  transition: color 0.15s ease, background 0.15s ease;
}

.nav-link:hover {
  color: var(--text);
  background: var(--surface-2);
}

.nav-link.active {
  color: var(--text);
  background: var(--surface-3);
}

.nav-link.active .icon {
  color: var(--accent);
}

.admin-item:first-of-type,
li:not(.admin-item) + .admin-item {
  margin-left: auto;
}

.nav-link.icon-only {
  width: 2.2rem;
  padding: 0;
  justify-content: center;
}

.nav-link.icon-only span {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}

.nav-badge {
  min-width: 1.1rem;
  padding: 0 0.3rem;
  border-radius: var(--radius-pill);
  background: var(--accent);
  color: var(--on-accent);
  font-size: 0.68rem;
  font-weight: 700;
  line-height: 1.1rem;
  text-align: center;
}

.topbar-tools {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex: none;
}

.clock {
  padding: 0 0.4rem;
  color: var(--text-muted);
  font-size: 0.9rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.auth-chip {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  height: 2.1rem;
  padding: 0 0.35rem 0 0.6rem;
  border-radius: var(--radius-pill);
  background: var(--surface-2);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-size: 0.78rem;
  white-space: nowrap;
}

.auth-dot {
  width: 0.45rem;
  height: 0.45rem;
  border-radius: 50%;
  background: var(--success);
  box-shadow: 0 0 0 3px var(--success-soft);
}

.auth-label {
  font-weight: 600;
}

.auth-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.35rem;
  height: 1.6rem;
  min-width: 1.6rem;
  padding: 0 0.35rem;
  border: none;
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  text-decoration: none;
}

.auth-btn:hover {
  color: var(--text);
  background: var(--surface-3);
}

.auth-login {
  padding-right: 0.5rem;
}

.menu-only-mobile,
.bottom-nav,
.menu-backdrop,
.sheet-handle,
.sheet-footer {
  display: none;
}

/* ---------- Content ---------- */
.page-content {
  flex: 1;
  width: 100%;
  max-width: 100%;
  padding: 1.25rem 1.5rem 2rem;
  background: var(--bg);
}

.app-footer {
  padding: 0.9rem 1rem;
  text-align: center;
  font-size: 0.78rem;
  color: var(--text-faint);
  border-top: 1px solid var(--border);
}

@media (max-width: 1440px) {
  .clock {
    display: none;
  }
}

@media (max-width: 1280px) {
  .nav-link {
    padding: 0 0.55rem;
  }
}

/* Tablets: icon-only nav keeps everything on one row. */
@media (max-width: 1100px) and (min-width: 769px) {
  .nav-link span:not(.nav-badge) {
    display: none;
  }

  .nav-link {
    width: 2.4rem;
    justify-content: center;
    padding: 0;
  }

  .nav-badge {
    position: absolute;
    top: 0.1rem;
    right: 0.1rem;
  }
}

/* ---------- Phones ---------- */
@media (max-width: 768px) {
  .topbar {
    gap: 0.6rem;
    height: 3.25rem;
    padding: 0 0.75rem;
    padding-top: env(safe-area-inset-top, 0px);
    padding-left: max(0.75rem, env(safe-area-inset-left, 0px));
    padding-right: max(0.75rem, env(safe-area-inset-right, 0px));
    height: calc(3.25rem + env(safe-area-inset-top, 0px));
  }

  .brand-name {
    display: none;
  }

  .topnav {
    flex: none;
    order: 3;
  }

  .topbar-tools {
    flex: 1;
    min-width: 0;
  }

  .topbar-tools > :first-child {
    flex: 1;
    min-width: 0;
  }

  .clock,
  .auth-label {
    display: none;
  }

  .auth-chip {
    padding: 0 0.25rem;
  }

  .menu-backdrop {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 900;
    background: rgba(0, 0, 0, 0.55);
    -webkit-backdrop-filter: blur(2px);
    backdrop-filter: blur(2px);
  }

  .nav-sheet {
    display: none;
  }

  .nav-sheet.open {
    display: block;
    position: fixed;
    left: 0;
    right: 0;
    bottom: calc(4rem + env(safe-area-inset-bottom, 0px));
    z-index: 901;
    padding: 0.5rem 0.9rem 0.75rem;
    background: var(--surface);
    border: 1px solid var(--border);
    border-bottom: none;
    border-radius: 20px 20px 0 0;
    box-shadow: 0 -16px 40px rgba(0, 0, 0, 0.5);
    animation: sheet-in 0.18s ease-out;
  }

  .sheet-handle {
    display: block;
    width: 2.5rem;
    height: 0.25rem;
    margin: 0.1rem auto 0.75rem;
    border-radius: var(--radius-pill);
    background: var(--border-strong);
  }

  .nav-list {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.5rem;
  }

  .menu-only-mobile {
    display: list-item;
  }

  .nav-sheet.open .nav-link {
    flex-direction: column;
    justify-content: center;
    gap: 0.35rem;
    height: 4.5rem;
    padding: 0.5rem;
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text);
    font-size: 0.8rem;
    text-align: center;
    white-space: normal;
  }

  .nav-sheet.open .nav-link.icon-only {
    width: auto;
  }

  .nav-sheet.open .nav-link.icon-only span {
    position: static;
    width: auto;
    height: auto;
    overflow: visible;
    clip: auto;
  }

  .admin-item:first-of-type,
  li:not(.admin-item) + .admin-item {
    margin-left: 0;
  }

  .nav-sheet.open .nav-link .icon {
    width: 22px;
    height: 22px;
    color: var(--text-muted);
  }

  .nav-sheet.open .nav-link.active {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent-line);
  }

  .nav-sheet.open .nav-link.active .icon {
    color: var(--accent);
  }

  .nav-sheet.open .nav-badge {
    position: absolute;
    top: 0.45rem;
    right: 0.45rem;
  }

  .sheet-footer {
    display: block;
    margin-top: 0.7rem;
    text-align: center;
    font-size: 0.72rem;
    color: var(--text-faint);
  }

  .bottom-nav {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 950;
    height: calc(4rem + env(safe-area-inset-bottom, 0px));
    padding: 0.35rem 0.25rem env(safe-area-inset-bottom, 0px);
    background: rgba(17, 20, 27, 0.88);
    -webkit-backdrop-filter: blur(18px) saturate(150%);
    backdrop-filter: blur(18px) saturate(150%);
    border-top: 1px solid var(--border);
  }

  .bottom-item {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    gap: 0.2rem;
    min-width: 0;
    padding-top: 0.15rem;
    background: none;
    border: none;
    color: var(--text-faint);
    font: inherit;
    text-decoration: none;
    cursor: pointer;
  }

  .bottom-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 3.5rem;
    height: 1.9rem;
    border-radius: var(--radius-pill);
    transition: background 0.15s ease, color 0.15s ease;
  }

  .bottom-item.active {
    color: var(--text);
  }

  .bottom-item.active .bottom-icon {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .bottom-label {
    font-size: 0.68rem;
    font-weight: 600;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bottom-badge {
    position: absolute;
    top: 0;
    left: calc(50% + 0.45rem);
    min-width: 1.05rem;
    padding: 0 0.3rem;
    border-radius: var(--radius-pill);
    background: var(--accent);
    color: var(--on-accent);
    font-size: 0.64rem;
    font-weight: 700;
    line-height: 1.05rem;
    text-align: center;
    box-shadow: 0 0 0 2px var(--bg);
  }

  .page-content {
    padding: 0.85rem 0.75rem 1.25rem;
    padding-left: max(0.75rem, env(safe-area-inset-left, 0px));
    padding-right: max(0.75rem, env(safe-area-inset-right, 0px));
  }

  .app-footer {
    display: none;
  }

  .app-container {
    padding-bottom: calc(4rem + env(safe-area-inset-bottom, 0px));
  }
}

@keyframes sheet-in {
  from {
    transform: translateY(12px);
    opacity: 0;
  }
}
</style>
