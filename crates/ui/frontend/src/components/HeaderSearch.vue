<template>
  <form v-if="!onSearchPage" class="header-search" role="search" @submit.prevent="go">
    <label for="header-search-input" class="visually-hidden">{{ t('headerSearch.label') }}</label>
    <Icon name="search" :size="16" class="header-search-icon" />
    <input
      id="header-search-input"
      ref="inputEl"
      v-model="text"
      type="search"
      class="header-search-input"
      :placeholder="t('headerSearch.placeholder')"
      autocomplete="off"
      spellcheck="false"
      :maxlength="MAX_QUERY_LENGTH"
      aria-keyshortcuts="/"
      :title="t('headerSearch.title')"
      @keydown.esc="onEscape"
    />
    <kbd class="header-search-key" aria-hidden="true">/</kbd>
  </form>
</template>

<script setup>
// Compact search box for the app header. Submitting navigates to
// /search?q=…, where the full results page runs the query. Pressing "/"
// anywhere (outside text fields) focuses it, or the page's own box when
// already on /search.
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import Icon from './Icon.vue'
import { MAX_QUERY_LENGTH, normalizeQuery } from '../modules/search/searchResults.js'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const inputEl = ref(null)
const text = ref('')

const onSearchPage = computed(() => route.name === 'Search')

const go = () => {
  const q = normalizeQuery(text.value)
  router.push({ name: 'Search', query: q ? { q } : {} }).catch(() => {})
  text.value = ''
  inputEl.value?.blur()
}

const onEscape = () => {
  text.value = ''
  inputEl.value?.blur()
}

const isEditableTarget = (target) => {
  if (!target || !(target instanceof Element)) return false
  if (target.isContentEditable) return true
  return Boolean(target.closest('input, textarea, select, [contenteditable=""], [contenteditable="true"]'))
}

const onGlobalKeydown = (event) => {
  if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey) return
  if (event.defaultPrevented || isEditableTarget(event.target)) return
  const target = onSearchPage.value
    ? document.getElementById('global-search-input')
    : inputEl.value
  if (!target) return
  event.preventDefault()
  target.focus()
  if (typeof target.select === 'function') target.select()
}

onMounted(() => window.addEventListener('keydown', onGlobalKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', onGlobalKeydown))
</script>

<style scoped>
.header-search {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}

.header-search-icon {
  position: absolute;
  left: 0.7rem;
  color: var(--text-faint);
  pointer-events: none;
}

.header-search-input {
  width: 13rem;
  max-width: 100%;
  height: 2.2rem;
  padding: 0 2.1rem 0 2.1rem;
  border-radius: var(--radius-pill);
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  font-size: 0.88rem;
  transition: width 0.2s ease, border-color 0.15s ease, box-shadow 0.15s ease;
}

.header-search-input::placeholder {
  color: var(--text-faint);
}

.header-search-input:hover {
  border-color: var(--border-strong);
}

.header-search-input:focus {
  width: 17rem;
  outline: none;
  border-color: var(--accent-line);
  box-shadow: var(--ring);
}

.header-search-key {
  position: absolute;
  right: 0.6rem;
  font-family: var(--font-mono);
  font-size: 0.68rem;
  color: var(--text-faint);
  border: 1px solid var(--border-strong);
  border-radius: 5px;
  padding: 0 0.3rem;
  pointer-events: none;
}

.header-search-input:focus + .header-search-key {
  display: none;
}

@media (max-width: 768px) {
  .header-search {
    width: 100%;
  }

  .header-search-input,
  .header-search-input:focus {
    width: 100%;
    font-size: 16px; /* no iOS zoom on focus */
  }

  .header-search-key {
    display: none;
  }
}
</style>
