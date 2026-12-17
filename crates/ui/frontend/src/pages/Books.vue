<template>
  <div class="books-page" :class="{ 'reader-focus': readerFocusMode, 'has-book': Boolean(selectedBook) }">
    <div class="books-layout" :class="{ 'library-collapsed': libraryCollapsed }">
      <button
        v-if="libraryCollapsed && !selectedBook"
        type="button"
        class="library-toggle library-expand"
        :aria-label="t('books.expandLibrary')"
        :title="t('books.expandLibrary')"
        @click="toggleLibrary"
      >
        »
      </button>
      <aside v-if="!libraryCollapsed" class="books-library">
        <header class="library-header">
          <div class="library-header-copy">
            <h2>{{ t('nav.books') }}</h2>
            <p>{{ t('books.items', { count: filteredBooks.length }, filteredBooks.length) }}</p>
          </div>
          <button
            type="button"
            class="library-toggle library-collapse"
            :aria-label="t('books.collapseLibrary')"
            :title="t('books.collapseLibrary')"
            @click="toggleLibrary"
          >
            «
          </button>
        </header>

        <div class="library-search">
          <input
            v-model="searchQuery"
            type="text"
            :placeholder="t('books.filterPlaceholder')"
            :aria-label="t('books.filterLabel')"
            class="search-input"
          />
        </div>

        <p v-if="booksLoading" class="status-card status-loading" role="status" aria-live="polite" aria-busy="true">{{ t('books.loading') }}</p>
        <p v-else-if="booksError" class="status-card status-error" role="alert" aria-live="assertive">{{ booksError }}</p>

        <div v-else-if="filteredBooks.length" class="books-list">
          <button
            v-for="book in filteredBooks"
            :key="book.filename"
            type="button"
            class="book-item"
            :class="{ active: selectedBook?.filename === book.filename }"
            :aria-current="selectedBook?.filename === book.filename ? 'true' : undefined"
            @click="selectBook(book)"
          >
            <div class="book-title-row">
              <span class="book-title">{{ book.title || getDisplayName(book.filename) }}</span>
              <span class="book-format">{{ fileExt(book.filename) }}</span>
            </div>
            <span v-if="book.title" class="book-filename">{{ book.filename }}</span>
            <span class="book-size">{{ formatBytes(book.size) }}</span>
          </button>
        </div>

        <div v-else class="library-empty">
          <p>{{ t('books.noBooks') }} <router-link to="/content">{{ t('books.addBooks') }}</router-link></p>
          <p class="library-hint">{{ t('books.supported', { formats: SUPPORTED_FORMATS }) }}</p>
        </div>

        <details class="progress-transfer">
          <summary>{{ t('books.progress.summary') }}</summary>
          <p class="library-hint">{{ t('books.progress.intro') }}</p>
          <div class="progress-transfer-actions">
            <button type="button" class="progress-transfer-btn" @click="exportProgress">{{ t('books.progress.export') }}</button>
            <label class="progress-transfer-btn">
              {{ t('books.progress.import') }}
              <input type="file" accept=".json,application/json" class="progress-file-input" @change="importProgress" />
            </label>
          </div>
          <p v-if="progressTransferStatus" class="library-hint" role="status">{{ progressTransferStatus }}</p>
        </details>
      </aside>

      <section class="reader-stage">
        <p class="visually-hidden" aria-live="polite">{{ liveMessage }}</p>

        <div v-if="selectedBook" class="reader-shell">
          <header class="reader-toolbar" :class="{ 'search-open': bookSearchOpen }">
            <div class="reader-toolbar-row" role="toolbar" :aria-label="t('books.toolbar.tools')">
              <button
                type="button"
                class="icon-button"
                :aria-label="t('books.backToLibrary')"
                :title="t('books.backToLibrary')"
                @click="returnToLibrary()"
              >
                <Icon name="arrowLeft" :size="18" />
              </button>
              <button
                v-if="libraryCollapsed"
                type="button"
                class="icon-button toolbar-library-toggle"
                :aria-label="t('books.expandLibrary')"
                :title="t('books.expandLibrary')"
                @click="toggleLibrary"
              >
                <Icon name="panelLeft" :size="18" />
              </button>

              <div class="reader-title-stack">
                <h3 :title="selectedBookTitle">{{ selectedBookTitle }}</h3>
                <p v-if="readerSubtitle" class="reader-subtitle" :title="readerSubtitle">{{ readerSubtitle }}</p>
              </div>
              <span v-if="showReaderStatusBadge" class="badge" :class="readerStatusClass">{{ compactReaderStatusLabel }}</span>

              <template v-if="isZimSelected">
                <button
                  type="button"
                  class="icon-button"
                  :aria-label="t('books.toolbar.previous')"
                  :title="`${t('books.toolbar.previous')} ([)`"
                  :disabled="!zimCanBack || zimLoading"
                  @click="zimHistoryBack"
                >
                  <Icon name="chevronLeft" :size="18" />
                </button>
                <button
                  type="button"
                  class="icon-button"
                  :aria-label="t('books.toolbar.next')"
                  :title="`${t('books.toolbar.next')} (])`"
                  :disabled="!zimCanForward || zimLoading"
                  @click="zimHistoryForward"
                >
                  <Icon name="chevron" :size="18" />
                </button>
              </template>

              <button
                v-if="showBookSearch"
                type="button"
                class="icon-button search-toggle"
                :class="{ active: bookSearchOpen }"
                :aria-label="t('books.search.inBook')"
                :title="`${t('books.search.inBook')} (/)`"
                :aria-expanded="bookSearchOpen ? 'true' : 'false'"
                aria-controls="reader-book-search"
                @click="toggleBookSearch"
              >
                <Icon name="search" :size="18" />
              </button>
              <button
                v-if="supportsBookmarks"
                type="button"
                class="icon-button"
                :aria-label="t('books.bookmarks.addHere')"
                :title="t('books.bookmarks.addHint')"
                :disabled="!canBookmarkNow"
                @click="addBookmarkHere"
              >
                <Icon name="bookmark" :size="18" />
              </button>
              <button
                ref="readerMenuButtonRef"
                type="button"
                class="icon-button"
                :class="{ active: readerMenuOpen }"
                :aria-label="t('books.menu.open')"
                :title="t('books.menu.open')"
                :aria-expanded="readerMenuOpen ? 'true' : 'false'"
                aria-controls="reader-menu"
                @click="readerMenuOpen = !readerMenuOpen"
              >
                <Icon name="more" :size="18" />
              </button>
            </div>

            <template v-if="readerMenuOpen">
              <div class="reader-menu-backdrop" aria-hidden="true" @click="readerMenuOpen = false"></div>
              <div id="reader-menu" class="reader-menu" role="group" :aria-label="t('books.menu.open')" @keydown.esc.stop="closeReaderMenu">
                <div v-if="supportsDisplayPrefs" class="reader-menu-row" role="group" :aria-label="t('books.toolbar.display')">
                  <span class="reader-menu-label">{{ isPdfSelected ? t('books.toolbar.zoomLevel') : t('books.toolbar.textSize') }}</span>
                  <div class="reader-menu-controls">
                    <button
                      type="button"
                      class="toolbar-button"
                      :aria-label="isPdfSelected ? t('common.zoomOut') : t('books.toolbar.smaller')"
                      :title="`${isPdfSelected ? t('common.zoomOut') : t('books.toolbar.smaller')} (-)`"
                      :disabled="readerPrefs.fontScale <= FONT_SCALE_MIN"
                      @click="changeFontScale(-1)"
                    >
                      {{ isPdfSelected ? '−' : 'A−' }}
                    </button>
                    <span class="toolbar-value">{{ readerPrefs.fontScale }}%</span>
                    <button
                      type="button"
                      class="toolbar-button"
                      :aria-label="isPdfSelected ? t('common.zoomIn') : t('books.toolbar.larger')"
                      :title="`${isPdfSelected ? t('common.zoomIn') : t('books.toolbar.larger')} (+)`"
                      :disabled="readerPrefs.fontScale >= FONT_SCALE_MAX"
                      @click="changeFontScale(1)"
                    >
                      {{ isPdfSelected ? '+' : 'A+' }}
                    </button>
                  </div>
                </div>
                <label v-if="supportsDisplayPrefs" class="reader-menu-row">
                  <span class="reader-menu-label">{{ t('books.toolbar.theme') }}</span>
                  <select v-model="themeModel" class="toolbar-select">
                    <option v-for="theme in READER_THEMES" :key="theme" :value="theme">{{ themeLabel(theme) }}</option>
                  </select>
                </label>
                <button
                  v-if="supportsBookmarks"
                  type="button"
                  class="reader-menu-item"
                  :aria-expanded="bookmarksOpen ? 'true' : 'false'"
                  aria-controls="reader-bookmarks"
                  @click="toggleBookmarksPanel"
                >
                  <Icon name="bookmark" :size="16" />
                  <span>{{ t('books.bookmarks.count', { count: bookmarks.length }) }}</span>
                </button>
                <button
                  type="button"
                  class="reader-menu-item"
                  :aria-pressed="String(readerFocusMode)"
                  :title="readerFocusMode ? t('books.focus.exitHint') : t('books.focus.enterHint')"
                  @click="toggleReaderFocus(); closeReaderMenu()"
                >
                  <Icon :name="readerFocusMode ? 'minimize' : 'maximize'" :size="16" />
                  <span>{{ readerFocusMode ? t('books.focus.exit') : t('books.focus.enter') }}</span>
                </button>
                <p class="reader-menu-info">
                  <span>{{ t('books.menu.details', { format: activeFormat.toUpperCase() || fileExt(selectedBook.filename), size: formatBytes(zimMeta?.size_bytes ?? selectedBook.size) }) }}</span>
                  <span class="reader-menu-filename">{{ selectedBook.filename }}</span>
                </p>
              </div>
            </template>

            <form
              v-if="showBookSearch"
              v-show="bookSearchOpen"
              id="reader-book-search"
              class="reader-toolbar-search"
              role="search"
              @submit.prevent="runBookSearch"
            >
              <input
                ref="bookSearchInputRef"
                v-model="bookSearchQuery"
                type="search"
                class="zim-search-input"
                :placeholder="bookSearchPlaceholder"
                :disabled="!supportsBookSearch"
                :aria-label="t('books.search.inBook')"
                @keydown.esc.stop="closeBookSearch"
              />
              <button
                type="submit"
                class="zim-search-button"
                :disabled="!supportsBookSearch"
              >
                {{ t('common.search') }}
              </button>
            </form>
          </header>

          <div v-if="bookmarksOpen" id="reader-bookmarks" class="bookmarks-panel">
            <p v-if="!bookmarks.length" class="reader-subtle">{{ t('books.bookmarks.empty') }}</p>
            <ul v-else class="bookmark-list">
              <li v-for="bookmark in bookmarks" :key="bookmark.id" class="bookmark-item">
                <button
                  type="button"
                  class="bookmark-jump"
                  :aria-label="t('books.bookmarks.goTo', { title: bookmark.title })"
                  @click="jumpToPosition(bookmark.position)"
                >
                  <span class="bookmark-title">{{ bookmark.title }}</span>
                  <span class="bookmark-date">{{ formatBookmarkDate(bookmark.createdAt) }}</span>
                </button>
                <button
                  type="button"
                  class="bookmark-remove"
                  :aria-label="t('books.bookmarks.removeNamed', { title: bookmark.title })"
                  :title="t('books.bookmarks.remove')"
                  @click="removeBookmark(bookmark)"
                >
                  ✕
                </button>
              </li>
            </ul>
          </div>

          <div v-if="readerNotice" class="status-card status-warning" role="status">{{ readerNotice }}</div>
          <div v-if="readerError" class="status-card status-error" role="alert" aria-live="assertive">{{ readerError }}</div>

          <div v-if="bookSearchLoading || bookSearchResults.length || bookSearchRan" class="zim-search-feedback">
            <p v-if="bookSearchLoading" class="reader-subtle" role="status">{{ bookSearchProgress || t('common.searching') }}</p>

            <div v-else-if="bookSearchResults.length" class="zim-search-results">
              <button
                v-for="(result, index) in bookSearchResults"
                :key="`${index}:${result.path}`"
                type="button"
                class="zim-search-result"
                :class="{ current: isCurrentSearchResult(result.path), detailed: !isZimSelected && result.snippet }"
                :disabled="isCurrentSearchResult(result.path)"
                :title="result.snippet || result.path"
                @click="openSearchResult(result)"
              >
                <span class="result-title">{{ result.title || result.path }}{{ isCurrentSearchResult(result.path) ? ` (${t('books.search.current')})` : '' }}</span>
                <span v-if="!isZimSelected && result.snippet" class="result-snippet">{{ result.snippet }}</span>
              </button>
            </div>
            <p v-else-if="bookSearchRan" class="reader-subtle">{{ t('books.search.noMatches') }}</p>
            <p v-if="bookSearchTruncated && !bookSearchLoading" class="reader-subtle">
              {{ t('books.search.truncated', { count: bookSearchResults.length }) }}
            </p>
          </div>

          <div class="reader-canvas">
            <div
              v-if="isEpubSelected && epubBook"
              id="book-viewer"
              class="reader-surface epub-viewer"
              :style="{ background: themeColors.background }"
            ></div>

            <div
              v-else-if="isMarkdownSelected"
              ref="markdownSurfaceRef"
              class="reader-surface markdown-reader"
              :style="markdownStyle"
              @scroll.passive="onMarkdownScroll"
            >
              <article ref="markdownContentRef" class="markdown-content" v-html="markdownHtml"></article>
            </div>

            <div v-else-if="isPdfSelected" class="reader-surface pdf-reader" :style="{ background: pdfBackdrop }">
              <PdfViewer
                v-if="pdfDoc"
                ref="pdfViewerRef"
                class="pdf-viewer-surface"
                :doc="pdfDoc"
                :theme="readerPrefs.theme"
                :zoom="readerPrefs.fontScale / 100"
                :highlight-query="pdfHighlightQuery"
                :initial-position="pdfInitialPosition"
                :label="selectedBook.title || getDisplayName(selectedBook.filename)"
                @position="onPdfPosition"
                @ready="onPdfReady"
                @error="onPdfViewerError"
              />
              <p v-else-if="readerError" class="pdf-message">
                <i18n-t keypath="books.pdf.fallback" scope="global">
                  <template #link><a :href="selectedPdfUrl" target="_blank" rel="noopener noreferrer" download>{{ t('books.pdf.downloadLink') }}</a></template>
                </i18n-t>
              </p>
              <p v-else class="pdf-message" role="status">{{ t('books.pdf.loading') }}</p>
            </div>

            <div v-else-if="hasExtension(selectedBook.filename, '.zim')" class="zim-reader">
              <div class="reader-surface zim-content">
                <iframe
                  v-if="shouldUseNativeZimAdapter && zimNativeArticle?.content"
                  ref="zimNativeFrameRef"
                  class="zim-native-frame"
                  :srcdoc="zimNativeArticle.content"
                  @load="onZimFrameLoad"
                  scrolling="auto"
                  sandbox="allow-scripts allow-same-origin"
                  :title="t('books.zim.frameTitle')"
                ></iframe>
                <p v-else-if="shouldUseNativeZimAdapter" class="reader-subtle">{{ t('books.zim.noContent') }}</p>
                <p v-else-if="zimAdapter" class="status-card status-error">{{ nativeZimUnavailableMessage }}</p>
              </div>

            </div>

            <div v-else-if="unifiedReaderStatus === 'unsupported format'" class="status-card status-warning">
              <i18n-t keypath="books.noReader" scope="global">
                <template #format>{{ selectedFileExtension }}</template>
                <template #link><a :href="selectedBookUrl" download>{{ t('books.pdf.downloadLink') }}</a></template>
              </i18n-t>
            </div>
            <div v-else-if="unifiedReaderStatus !== 'idle' && !unifiedReaderStatus.startsWith('loading')" class="status-card status-warning">
              {{ t('books.selectFormat') }}
            </div>
          </div>
        </div>

        <div v-else class="reader-empty">
          <p v-if="readerNotice" class="status-card status-warning" role="status">{{ readerNotice }}</p>
          <p>{{ t('books.pickBook') }}</p>
        </div>
      </section>
    </div>
  </div>
</template>

<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { errorText, formatBytes } from '../i18n/index.js'
import { useUnifiedReader } from '../modules/reader/useUnifiedReader'
import PdfViewer from '../modules/reader/PdfViewer.vue'
import { searchPdfText } from '../modules/reader/pdfSearch'
import { describePdfError } from '../modules/reader/usePdfReader'
import { createArticleHistory } from '../modules/reader/articleHistory'
import { findBlockForLine, headingLabelFor, topVisibleLine } from '../modules/reader/markdownPosition'
import { shortcutForEvent } from '../modules/reader/shortcuts'
import { progressStore } from '../modules/library/progress'
import { datedFilename, readFileText, saveText } from '../services/fileTransfer'
import { BOOKS_ROUTE_PATH, buildReaderQuery, parseReaderQuery, readerStateEquals } from '../modules/library/deepLink'
import {
  FONT_SCALE_MAX,
  FONT_SCALE_MIN,
  FONT_SCALE_STEP,
  READER_THEME_COLORS,
  READER_THEMES,
  loadReaderPrefs,
  saveReaderPrefs
} from '../modules/library/readerPrefs'
import { apiService } from '../services/api'
import Icon from '../components/Icon.vue'

const SUPPORTED_FORMATS = '.epub, .pdf, .mobi, .md, .zim'
// Below this width the library and the reader are shown one at a time and
// the in-book search field starts folded behind its toolbar button.
const WIDE_LAYOUT_QUERY = '(min-width: 1081px)'
const isWideLayout = () =>
  typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia(WIDE_LAYOUT_QUERY).matches

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()

const books = ref([])
const booksLoading = ref(false)
const booksLoaded = ref(false)
const booksError = ref(null)
const selectedBook = ref(null)
const libraryCollapsed = ref(false)
const readerFocusMode = ref(false)
const searchQuery = ref('')

const bookSearchQuery = ref('')
const bookSearchLoading = ref(false)
const bookSearchResults = ref([])
const bookSearchRan = ref(false)
/** Query of the last search actually run (mirrored to `?q=`). */
const lastSearchRun = ref('')
const bookSearchInputRef = ref(null)
const bookSearchProgress = ref('')
const bookSearchTruncated = ref(false)

const pdfViewerRef = ref(null)
/** Where the PDF viewer starts: { page, offset } from a deep link or saved progress. */
const pdfInitialPosition = ref(null)
/** Page shown in the PDF viewer (mirrored to `?page=`); 0 until it is ready. */
const currentPdfPage = ref(0)
/** Query whose matches are highlighted on the PDF pages. */
const pdfHighlightQuery = ref('')
// Filename of the book the mounted PDF viewer belongs to (set when it is
// ready). Position events from a viewer of another book are ignored.
let pdfOwner = null

const zimNativeFrameRef = ref(null)
const zimLoading = ref(false)
const zimCanBack = ref(false)
const zimCanForward = ref(false)
/** Path (+ #hash) of the ZIM article currently shown (mirrored to `?path=`). */
const currentZimEntry = ref('')

const markdownSurfaceRef = ref(null)
const markdownContentRef = ref(null)
const readerNotice = ref('')
const liveMessage = ref('')
const readerPrefs = ref(loadReaderPrefs())
const bookmarks = ref([])
const bookmarksOpen = ref(false)
const readerMenuOpen = ref(false)
const readerMenuButtonRef = ref(null)
const bookSearchOpen = ref(isWideLayout())

const zimHistory = createArticleHistory(100)

let zimLoadSeq = 0
let bookSearchSeq = 0
let pendingSave = null
let pendingSaveTimer = null
let markdownRestoring = false
let markdownScrollTimer = null
let liveMessageTimer = null
// Signatures of queries we pushed with router.replace, so the route watcher
// can tell our own URL syncs apart from external navigation.
const ownQuerySignatures = new Set()

const {
  activeFormat,
  status: unifiedReaderStatus,
  error: readerError,
  epubBook,
  epubPosition,
  epubGoTo,
  epubApplyPrefs,
  markdownHtml,
  zimMeta,
  zimAdapter,
  zimNativeArticle,
  zimPendingHash,
  zimStartPathFailed,
  pdfUrl,
  pdfDoc,
  pdfPageCount,
  pdfGetPageText,
  hasExtension,
  decodePathDeep,
  selectBook: selectWithUnifiedReader,
  loadNativeZimArticle,
  dispose: disposeUnifiedReader
} = useUnifiedReader()

const isEpubSelected = computed(() => activeFormat.value === 'epub' && epubBook.value)
const isMarkdownSelected = computed(() => activeFormat.value === 'md')
const isPdfSelected = computed(() => activeFormat.value === 'pdf')
const isZimSelected = computed(() => activeFormat.value === 'zim')

const filteredBooks = computed(() => {
  const query = searchQuery.value.toLowerCase().trim()
  if (!query) return books.value

  return books.value.filter((book) => {
    const nameMatch = getDisplayName(book.filename).toLowerCase().includes(query)
    const titleMatch = book.title ? book.title.toLowerCase().includes(query) : false
    return nameMatch || titleMatch
  })
})

// Files without a built-in reader (MOBI) are offered as a download instead.
const selectedBookUrl = computed(() => (selectedBook.value?.filename
  ? `/docs/books/${encodeURIComponent(selectedBook.value.filename)}`
  : ''))
const selectedFileExtension = computed(() => {
  const match = /\.([a-z0-9]+)$/i.exec(selectedBook.value?.filename || '')
  return match ? match[1].toUpperCase() : ''
})

const selectedPdfUrl = computed(() => {
  if (pdfUrl.value) return pdfUrl.value
  if (!hasExtension(selectedBook.value?.filename, '.pdf')) return ''
  return `/docs/books/${encodeURIComponent(selectedBook.value.filename)}`
})

const isPdfReady = computed(() => isPdfSelected.value && Boolean(pdfDoc.value))

const shouldUseNativeZimAdapter = computed(() => {
  return activeFormat.value === 'zim' && zimAdapter.value?.supports_native_render === true
})

const supportsBookSearch = computed(() => {
  if (isZimSelected.value) return shouldUseNativeZimAdapter.value
  return Boolean(isEpubSelected.value) || isMarkdownSelected.value || isPdfReady.value
})

const bookSearchPlaceholder = computed(() => {
  if (isZimSelected.value) {
    return shouldUseNativeZimAdapter.value ? t('books.search.zimPlaceholder') : t('books.search.zimUnavailable')
  }
  return t('books.search.inBook')
})

/** ZIM archives always show the search (it explains when native search is unavailable). */
const showBookSearch = computed(() => isZimSelected.value || supportsBookSearch.value)

const selectedBookTitle = computed(() => {
  const book = selectedBook.value
  return book ? book.title || getDisplayName(book.filename) : ''
})

/** Second toolbar line: the open ZIM article, otherwise the file name. */
const readerSubtitle = computed(() => {
  const article = isZimSelected.value ? zimNativeArticle.value?.title : ''
  if (article && article !== selectedBookTitle.value) return article
  return selectedBook.value?.filename || ''
})

const supportsDisplayPrefs = computed(
  () => Boolean(isEpubSelected.value) || isMarkdownSelected.value || isPdfSelected.value
)

const supportsBookmarks = computed(() => {
  if (isZimSelected.value) return shouldUseNativeZimAdapter.value
  return Boolean(isEpubSelected.value) || isMarkdownSelected.value || isPdfSelected.value
})

const canBookmarkNow = computed(() => {
  if (!supportsBookmarks.value) return false
  if (isEpubSelected.value) return Boolean(epubPosition.value?.cfi)
  if (isZimSelected.value) return Boolean(currentZimEntry.value)
  if (isPdfSelected.value) return isPdfReady.value && currentPdfPage.value > 0
  return Boolean(markdownHtml.value)
})

const themeColors = computed(() => READER_THEME_COLORS[readerPrefs.value.theme] || READER_THEME_COLORS.light)

// Backdrop between PDF pages, a shade darker than the page itself.
const pdfBackdrop = computed(() => ({ light: '#dfe3e7', sepia: '#e2d6b9', dark: '#0d1013' })[readerPrefs.value.theme] || '#dfe3e7')

const markdownStyle = computed(() => ({
  '--reader-bg': themeColors.value.background,
  '--reader-text': themeColors.value.text,
  '--reader-link': themeColors.value.link,
  '--reader-code': themeColors.value.code,
  '--reader-border': themeColors.value.border,
  fontSize: `${readerPrefs.value.fontScale}%`
}))

const themeModel = computed({
  get: () => readerPrefs.value.theme,
  set: (theme) => updatePrefs({ theme })
})

const themeLabel = (theme) => (['light', 'sepia', 'dark'].includes(theme) ? t(`books.theme.${theme}`) : theme)

const readerStatusClass = computed(() => {
  if (readerError.value) return 'badge-error'
  if (unifiedReaderStatus.value.startsWith('loading')) return 'badge-loading'
  if (unifiedReaderStatus.value.startsWith('opened')) return 'badge-ready'
  if (unifiedReaderStatus.value === 'unsupported format') return 'badge-warning'
  return 'badge-idle'
})

const readerStatusLabel = computed(() => {
  if (unifiedReaderStatus.value === 'idle') return 'idle'
  return unifiedReaderStatus.value
})

const compactReaderStatusLabel = computed(() => {
  const label = readerStatusLabel.value
  if (!label || label === 'idle') return ''
  if (label.startsWith('opened ')) return ''
  if (label.startsWith('loading ')) return t('books.status.loading')
  if (label === 'unsupported format') return t('books.status.unsupported')
  if (label === 'failed') return t('books.status.failed')
  return label
})

const showReaderStatusBadge = computed(() => compactReaderStatusLabel.value.length > 0)

const nativeZimUnavailableMessage = computed(() => {
  if (activeFormat.value !== 'zim') return ''
  return t('books.zim.unavailable')
})

const toggleLibrary = () => {
  libraryCollapsed.value = !libraryCollapsed.value
}

const setReaderFocus = (enabled) => {
  readerFocusMode.value = enabled
  if (enabled) {
    libraryCollapsed.value = true
  }
}

const toggleReaderFocus = () => {
  setReaderFocus(!readerFocusMode.value)
}

const closeReaderMenu = ({ restoreFocus = true } = {}) => {
  if (!readerMenuOpen.value) return
  readerMenuOpen.value = false
  if (restoreFocus) nextTick(() => readerMenuButtonRef.value?.focus())
}

const toggleBookmarksPanel = () => {
  bookmarksOpen.value = !bookmarksOpen.value
  closeReaderMenu({ restoreFocus: false })
}

const openBookSearch = async () => {
  bookSearchOpen.value = true
  await nextTick()
  bookSearchInputRef.value?.focus()
}

/** Fold the search away; on narrow screens this also clears the results. */
const closeBookSearch = () => {
  if (isWideLayout()) {
    bookSearchInputRef.value?.blur()
    return
  }
  bookSearchOpen.value = false
  if (bookSearchQuery.value || bookSearchRan.value || lastSearchRun.value) {
    bookSearchQuery.value = ''
    clearBookSearch()
    syncUrl()
  }
}

const toggleBookSearch = () => {
  if (bookSearchOpen.value) closeBookSearch()
  else openBookSearch()
}

// ---------------------------------------------------------------------------
// Announcements (screen readers) and small helpers
// ---------------------------------------------------------------------------

const announce = (message) => {
  liveMessage.value = message
  if (liveMessageTimer) clearTimeout(liveMessageTimer)
  liveMessageTimer = setTimeout(() => {
    liveMessage.value = ''
    liveMessageTimer = null
  }, 4000)
}

const formatBookmarkDate = (timestamp) => {
  if (!timestamp) return ''
  try {
    return new Date(timestamp).toLocaleString(locale.value)
  } catch {
    return ''
  }
}

// ---------------------------------------------------------------------------
// URL <-> reader state
// ---------------------------------------------------------------------------

const querySignature = (query) => JSON.stringify(buildReaderQuery(query))

const currentReaderState = () => ({
  file: selectedBook.value?.filename || null,
  path: isZimSelected.value ? currentZimEntry.value || null : null,
  page: isPdfSelected.value ? currentPdfPage.value || pdfInitialPosition.value?.page || null : null,
  q: lastSearchRun.value || null
})

const replaceQuery = (state) => {
  if (route.path !== BOOKS_ROUTE_PATH) return
  if (readerStateEquals(route.query, state)) return
  const query = buildReaderQuery(state)
  if (ownQuerySignatures.size > 20) ownQuerySignatures.clear()
  ownQuerySignatures.add(querySignature(query))
  router.replace({ path: BOOKS_ROUTE_PATH, query }).catch(() => {})
}

const syncUrl = () => replaceQuery(currentReaderState())

const applyRouteQuery = async (query) => {
  const parsed = parseReaderQuery(query)

  if (!parsed.file) {
    if (selectedBook.value) returnToLibrary({ updateUrl: false })
    return
  }

  const book = books.value.find((item) => item.filename === parsed.file)
  if (!book) {
    if (selectedBook.value) returnToLibrary({ updateUrl: false })
    readerNotice.value = t('books.notices.notInLibrary', { file: parsed.file })
    replaceQuery({})
    return
  }

  if (selectedBook.value?.filename === book.filename) {
    if (parsed.path && isZimSelected.value && parsed.path !== currentZimEntry.value) {
      await loadZimArticle(parsed.path)
    }
    if (parsed.page && isPdfReady.value && parsed.page !== currentPdfPage.value) {
      pdfViewerRef.value?.goTo(parsed.page, 0)
    }
    if (parsed.q && parsed.q !== lastSearchRun.value) {
      bookSearchQuery.value = parsed.q
      bookSearchOpen.value = true
      await runBookSearch()
    } else if (!parsed.q && lastSearchRun.value) {
      clearBookSearch()
    }
    return
  }

  await selectBook(book, { path: parsed.path, page: parsed.page, q: parsed.q })
}

watch(
  () => route.query,
  (query) => {
    if (route.path !== BOOKS_ROUTE_PATH || !booksLoaded.value) return
    const signature = querySignature(query)
    if (ownQuerySignatures.has(signature)) {
      // Our own sync landed; older pending signatures are obsolete.
      ownQuerySignatures.clear()
      return
    }
    if (readerStateEquals(query, currentReaderState())) return
    applyRouteQuery(query)
  }
)

// ---------------------------------------------------------------------------
// Reading position persistence
// ---------------------------------------------------------------------------

const flushPendingSave = () => {
  if (pendingSaveTimer) {
    clearTimeout(pendingSaveTimer)
    pendingSaveTimer = null
  }
  if (pendingSave) {
    progressStore.savePosition(pendingSave.filename, pendingSave.position)
    pendingSave = null
  }
}

const schedulePositionSave = (filename, position, delay = 800) => {
  if (!filename || !position) return
  if (pendingSave && pendingSave.filename !== filename) flushPendingSave()
  pendingSave = { filename, position }
  if (pendingSaveTimer) clearTimeout(pendingSaveTimer)
  pendingSaveTimer = setTimeout(flushPendingSave, delay)
}

// The Markdown pane scrolls inside its .reader-surface, so positions are
// measured relative to that element rather than the window.
const currentMarkdownPosition = () => {
  const container = markdownContentRef.value
  const surface = markdownSurfaceRef.value
  if (!container || !surface) return null
  const line = topVisibleLine(container, surface.getBoundingClientRect().top) || 1
  const block = findBlockForLine(container, line)
  const heading = headingLabelFor(container, block)
  return { type: 'md', line, label: heading || t('books.position.line', { line }) }
}

const pdfPositionOf = (position) =>
  position ? { type: 'pdf', page: position.page, offset: position.offset, label: t('books.position.page', { page: position.page }) } : null

const currentPdfPosition = () => {
  if (!isPdfReady.value || !pdfOwner || pdfOwner !== selectedBook.value?.filename) return null
  return pdfPositionOf(pdfViewerRef.value?.currentPosition())
}

/** Queue the PDF viewer's exact position (it reports scrolls with a delay). */
const capturePdfPosition = () => {
  const position = currentPdfPosition()
  if (position) schedulePositionSave(pdfOwner, position)
}

const onPdfPosition = (position) => {
  const book = selectedBook.value
  if (!book || !isPdfSelected.value || pdfOwner !== book.filename) return
  const saved = pdfPositionOf(position)
  if (!saved) return
  schedulePositionSave(book.filename, saved)
  if (currentPdfPage.value !== saved.page) {
    currentPdfPage.value = saved.page
    syncUrl()
  }
}

const onPdfReady = () => {
  const book = selectedBook.value
  if (!book || !isPdfSelected.value) return
  pdfOwner = book.filename
  currentPdfPage.value = pdfViewerRef.value?.currentPosition()?.page || 1
  if (!lastSearchRun.value) pdfViewerRef.value?.focus()
  syncUrl()
}

const onPdfViewerError = (error) => {
  readerError.value = describePdfError(error)
}

const currentPosition = () => {
  if (isEpubSelected.value) return epubPosition.value
  if (isPdfSelected.value) return currentPdfPosition()
  if (isZimSelected.value && currentZimEntry.value) {
    return { type: 'zim', path: currentZimEntry.value, label: zimNativeArticle.value?.title || currentZimEntry.value }
  }
  if (isMarkdownSelected.value) return currentMarkdownPosition()
  return null
}

const scrollToMarkdownLine = (line, { highlight = false } = {}) => {
  const surface = markdownSurfaceRef.value
  const block = findBlockForLine(markdownContentRef.value, line)
  if (!surface || !block) return false
  const offset = block.getBoundingClientRect().top - surface.getBoundingClientRect().top
  surface.scrollTop = Math.max(0, surface.scrollTop + offset - 12)
  if (highlight) {
    block.classList.add('md-block-target')
    setTimeout(() => block.classList.remove('md-block-target'), 1600)
  }
  return true
}

const onMarkdownScroll = () => {
  if (!isMarkdownSelected.value || markdownRestoring || !selectedBook.value) return
  if (markdownScrollTimer) return
  markdownScrollTimer = setTimeout(() => {
    markdownScrollTimer = null
    if (!isMarkdownSelected.value || markdownRestoring || !selectedBook.value) return
    const position = currentMarkdownPosition()
    if (position) schedulePositionSave(selectedBook.value.filename, position)
  }, 300)
}

const onPageHide = () => {
  capturePdfPosition()
  flushPendingSave()
}
const onVisibilityChange = () => {
  if (document.visibilityState === 'hidden') {
    capturePdfPosition()
    flushPendingSave()
  }
}

// ---------------------------------------------------------------------------
// Display preferences
// ---------------------------------------------------------------------------

const updatePrefs = async (patch) => {
  // Keep the Markdown reading position stable across font-size changes.
  const anchor = isMarkdownSelected.value ? currentMarkdownPosition() : null
  readerPrefs.value = saveReaderPrefs({ ...readerPrefs.value, ...patch })
  epubApplyPrefs(readerPrefs.value)
  if (anchor && anchor.line > 1) {
    await nextTick()
    scrollToMarkdownLine(anchor.line)
  }
}

const changeFontScale = (direction) => {
  updatePrefs({ fontScale: readerPrefs.value.fontScale + direction * FONT_SCALE_STEP })
}

// ---------------------------------------------------------------------------
// Bookmarks
// ---------------------------------------------------------------------------

const refreshBookmarks = () => {
  bookmarks.value = selectedBook.value ? progressStore.getBookmarks(selectedBook.value.filename) : []
}

// Export/import of reading progress + bookmarks (client-side only).
const progressTransferStatus = ref('')

const exportProgress = () => {
  const data = progressStore.exportData()
  saveText(JSON.stringify(data, null, 2), datedFilename('reading-progress'))
  progressTransferStatus.value = t('books.progress.exported', { count: data.books.length }, data.books.length)
}

const importProgress = async (event) => {
  const input = event.target
  const file = input.files?.[0]
  if (!file) return
  try {
    const raw = JSON.parse(await readFileText(file))
    const result = progressStore.importData(raw)
    refreshBookmarks()
    progressTransferStatus.value =
      t('books.progress.imported', { added: result.booksAdded, updated: result.booksUpdated, bookmarks: result.bookmarksAdded })
  } catch (err) {
    progressTransferStatus.value = err instanceof SyntaxError
      ? t('books.progress.invalidJson')
      : t('books.progress.importFailed', { error: errorText(err, 'books.progress.unknownError') })
  } finally {
    input.value = ''
  }
}

const addBookmarkHere = () => {
  if (!selectedBook.value || !canBookmarkNow.value) return
  const position = currentPosition()
  if (!position) return
  const before = bookmarks.value.length
  const title = position.label || (position.type === 'epub' ? t('books.position.epub') : t('books.bookmark'))
  const saved = progressStore.addBookmark(selectedBook.value.filename, { title, position })
  refreshBookmarks()
  if (!saved) {
    announce(t('books.bookmarks.saveFailed'))
  } else if (bookmarks.value.length === before) {
    announce(t('books.bookmarks.already', { title: saved.title }))
  } else {
    announce(t('books.bookmarks.added', { title: saved.title }))
  }
}

const removeBookmark = (bookmark) => {
  if (!selectedBook.value) return
  progressStore.removeBookmark(selectedBook.value.filename, bookmark.id)
  refreshBookmarks()
  announce(t('books.bookmarks.removed', { title: bookmark.title }))
}

const jumpToPosition = async (position) => {
  if (!position || !selectedBook.value) return
  try {
    if (position.type === 'epub' && isEpubSelected.value) {
      await epubGoTo(position.cfi)
    } else if (position.type === 'zim' && isZimSelected.value) {
      await loadZimArticle(position.path)
    } else if (position.type === 'md' && isMarkdownSelected.value) {
      scrollToMarkdownLine(position.line || 1, { highlight: true })
    } else if (position.type === 'pdf' && isPdfReady.value) {
      pdfViewerRef.value?.goTo(position.page, position.offset || 0)
    }
  } catch (error) {
    readerError.value = apiService.handleError(error)
  }
}

// ---------------------------------------------------------------------------
// ZIM article loading + in-reader history
// ---------------------------------------------------------------------------

const zimEntryOf = (article) => {
  const path = String(article?.path || '').replace(/^\/+/, '')
  if (!path) return ''
  return `${path}${article?.requested_hash || ''}`
}

const updateZimHistoryFlags = () => {
  zimCanBack.value = zimHistory.canBack()
  zimCanForward.value = zimHistory.canForward()
}

const onZimArticleShown = (article, { viaHistory = false } = {}) => {
  const entry = zimEntryOf(article)
  if (!entry || !selectedBook.value) return
  currentZimEntry.value = entry
  if (!viaHistory) zimHistory.visit(entry)
  updateZimHistoryFlags()
  progressStore.savePosition(selectedBook.value.filename, {
    type: 'zim',
    path: entry,
    label: article?.title || entry
  })
  syncUrl()
}

/** Load a ZIM article for the open book. Resolves to the article or null. */
const loadZimArticle = async (path, { viaHistory = false } = {}) => {
  const book = selectedBook.value
  if (!book || !path) return null
  const seq = ++zimLoadSeq
  zimLoading.value = true
  try {
    const article = await loadNativeZimArticle(book.filename, path, apiService)
    if (!article || selectedBook.value !== book) return null
    readerError.value = null
    onZimArticleShown(article, { viaHistory })
    return article
  } catch (error) {
    if (selectedBook.value === book) readerError.value = apiService.handleError(error)
    return null
  } finally {
    if (seq === zimLoadSeq) zimLoading.value = false
  }
}

const zimHistoryStep = async (direction) => {
  if (zimLoading.value) return
  const previousIndex = zimHistory.index
  const target = direction < 0 ? zimHistory.back() : zimHistory.forward()
  if (!target) return
  updateZimHistoryFlags()
  const article = await loadZimArticle(target, { viaHistory: true })
  if (!article) {
    zimHistory.restore(previousIndex)
    updateZimHistoryFlags()
  }
}

const zimHistoryBack = () => zimHistoryStep(-1)
const zimHistoryForward = () => zimHistoryStep(1)

const normalizePathKey = (value) => {
  return decodePathDeep(String(value || ''))
    .trim()
    .replace(/^\/+/, '')
    .toLowerCase()
}


const currentZimArticleBase = () => {
  const currentPath = String(zimNativeArticle.value?.path || '').trim()
  const normalized = `/${currentPath.replace(/^\/+/, '')}`
  const safe = normalized === '/' ? '/' : normalized
  return new URL(safe, window.location.origin)
}

const resolveNativeArticlePath = (rawHref) => {
  const href = String(rawHref || '').trim()
  if (!href || href.startsWith('#')) {
    return null
  }

  const lowerHref = href.toLowerCase()
  if (
    lowerHref.startsWith('mailto:') ||
    lowerHref.startsWith('javascript:') ||
    lowerHref.startsWith('data:') ||
    lowerHref.startsWith('vbscript:')
  ) {
    return null
  }

  if (!href.startsWith('/') && !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(href)) {
    const hashIdx = href.indexOf('#')
    const searchIdx = href.indexOf('?')
    const firstFragment = hashIdx >= 0 && (searchIdx < 0 || hashIdx < searchIdx) ? hashIdx : searchIdx
    const pathPart = firstFragment >= 0 ? href.slice(0, firstFragment) : href
    const fragmentPart = firstFragment >= 0 ? href.slice(firstFragment) : ''
    const normalizedPath = decodePathDeep(pathPart).replace(/^\/+/, '')
    if (!normalizedPath) return null
    return `${normalizedPath}${fragmentPart}`
  }

  let resolved
  try {
    resolved = new URL(href, currentZimArticleBase())
  } catch {
    return null
  }

  if (resolved.origin !== window.location.origin) {
    return null
  }

  const normalizedPath = decodePathDeep(resolved.pathname).replace(/^\/+/, '')
  if (!normalizedPath) {
    return null
  }

  return `${normalizedPath}${resolved.search}${resolved.hash}`
}

const onZimFrameLoad = () => {
  const frame = zimNativeFrameRef.value
  const doc = frame?.contentDocument
  if (!doc) {
    return
  }

  // Scroll to hash fragment if one is pending
  const hash = zimPendingHash?.value
  if (hash) {
    try {
      const targetId = decodeURIComponent(hash.slice(1))
      const target = doc.getElementById(targetId) || doc.querySelector(`[name="${CSS.escape(targetId)}"]`)
      if (target) {
        target.scrollIntoView()
      }
    } catch {
      // ignore scroll errors
    }
    zimPendingHash.value = null
  }
}

const handleZimMessage = async (event) => {
  if (event.origin !== window.location.origin) return

  if (event.data?.type !== 'zim-navigate') return

  // Only the currently mounted article frame may navigate (not a frame of a
  // book the user just switched away from).
  const frameWindow = zimNativeFrameRef.value?.contentWindow
  if (!frameWindow || event.source !== frameWindow) return

  if (!selectedBook.value?.filename) return

  const articlePath = resolveNativeArticlePath(event.data.href)
  if (!articlePath) return

  await loadZimArticle(articlePath)
}

// ---------------------------------------------------------------------------
// In-book search (native ZIM search, unified library search for EPUB/MD)
// ---------------------------------------------------------------------------

const isCurrentSearchResult = (path) => {
  if (!isZimSelected.value) return false
  const current = normalizePathKey(zimNativeArticle.value?.path)
  if (!current) return false
  return normalizePathKey(path) === current
}

const clearBookSearch = () => {
  bookSearchSeq += 1
  bookSearchResults.value = []
  bookSearchRan.value = false
  bookSearchLoading.value = false
  bookSearchProgress.value = ''
  bookSearchTruncated.value = false
  lastSearchRun.value = ''
  pdfHighlightQuery.value = ''
}

/** Client-side search over the PDF's text (the server does not read PDFs). */
const searchOpenPdf = async (book, q, seq) => {
  const isCancelled = () => seq !== bookSearchSeq || selectedBook.value !== book
  const outcome = await searchPdfText({
    pageCount: pdfPageCount.value,
    getPageText: pdfGetPageText,
    query: q,
    isCancelled,
    onProgress: (page, total) => {
      if (!isCancelled() && total > 20) bookSearchProgress.value = t('books.search.progress', { page, total })
    }
  })
  if (!outcome || isCancelled()) return null
  return outcome
}

const runBookSearch = async () => {
  const book = selectedBook.value
  if (!book || !supportsBookSearch.value) {
    return
  }

  const q = String(bookSearchQuery.value || '').trim()
  if (!q) {
    clearBookSearch()
    syncUrl()
    return
  }

  const seq = ++bookSearchSeq
  readerError.value = null
  bookSearchLoading.value = true
  bookSearchRan.value = false
  bookSearchProgress.value = ''
  bookSearchTruncated.value = false
  lastSearchRun.value = q
  syncUrl()

  try {
    if (isPdfSelected.value) {
      const outcome = await searchOpenPdf(book, q, seq)
      if (!outcome) return
      bookSearchResults.value = outcome.results
      bookSearchTruncated.value = outcome.truncated
      bookSearchRan.value = true
      pdfHighlightQuery.value = q
      return
    }
    const response = isZimSelected.value
      ? await apiService.getZimNativeSearch(book.filename, q, 24)
      : await apiService.getLibraryBookSearch(book.filename, q, 24)
    if (seq !== bookSearchSeq || selectedBook.value !== book) return
    if (typeof response === 'string') {
      throw new Error(t('books.search.htmlResponse'))
    }
    bookSearchResults.value = Array.isArray(response?.results) ? response.results : []
    bookSearchRan.value = true
  } catch (error) {
    if (seq !== bookSearchSeq || selectedBook.value !== book) return
    readerError.value = apiService.handleError(error)
    bookSearchResults.value = []
    bookSearchRan.value = true
  } finally {
    if (seq === bookSearchSeq) bookSearchLoading.value = false
  }
}

const openSearchResult = async (result) => {
  const resultPath = result?.path
  if (!selectedBook.value || !resultPath) return

  if (isZimSelected.value) {
    if (isCurrentSearchResult(resultPath)) return
    await loadZimArticle(resultPath)
    return
  }

  if (isPdfSelected.value) {
    if (Number.isFinite(result.page)) pdfViewerRef.value?.showMatch(result.page, result.occurrence || 0)
    return
  }

  if (isMarkdownSelected.value) {
    // Markdown hits are reported as "#<line>".
    const line = Number.parseInt(String(resultPath).replace(/^#/, ''), 10)
    if (Number.isFinite(line)) scrollToMarkdownLine(line, { highlight: true })
    return
  }

  if (isEpubSelected.value) {
    try {
      await epubGoTo(resultPath)
    } catch (error) {
      readerError.value = apiService.handleError(error)
    }
  }
}

// ---------------------------------------------------------------------------
// Keyboard: Esc leaves focus mode; reader shortcuts never fire while typing
// (see modules/reader/shortcuts.js)
// ---------------------------------------------------------------------------

const handleReaderKeyboard = (event) => {
  if (event.key === 'Escape' && readerMenuOpen.value) {
    closeReaderMenu()
    return
  }
  if (event.key === 'Escape' && readerFocusMode.value) {
    setReaderFocus(false)
    return
  }

  if (!selectedBook.value) return
  const action = shortcutForEvent(event)
  if (!action) return

  let handled = false
  if (action === 'history-back' && isZimSelected.value) {
    zimHistoryBack()
    handled = true
  } else if (action === 'history-forward' && isZimSelected.value) {
    zimHistoryForward()
    handled = true
  } else if (action === 'bookmark' && canBookmarkNow.value) {
    addBookmarkHere()
    handled = true
  } else if (action === 'focus-search' && supportsBookSearch.value) {
    openBookSearch()
    handled = true
  } else if (action === 'font-larger' && supportsDisplayPrefs.value) {
    changeFontScale(1)
    handled = true
  } else if (action === 'font-smaller' && supportsDisplayPrefs.value) {
    changeFontScale(-1)
    handled = true
  }

  if (handled) event.preventDefault()
}

// ---------------------------------------------------------------------------
// Book selection
// ---------------------------------------------------------------------------

const fileExt = (filename) => {
  const clean = String(filename || '')
  const idx = clean.lastIndexOf('.')
  return idx >= 0 ? clean.slice(idx + 1).toUpperCase() : 'FILE'
}

const getDisplayName = (filename) => String(filename || '').replace(/\.[^/.]+$/, '')

const resetReaderUi = () => {
  zimHistory.reset()
  updateZimHistoryFlags()
  currentZimEntry.value = ''
  zimLoadSeq += 1
  zimLoading.value = false
  bookSearchQuery.value = ''
  clearBookSearch()
  bookmarksOpen.value = false
  readerMenuOpen.value = false
  bookSearchOpen.value = isWideLayout()
  pdfOwner = null
  currentPdfPage.value = 0
  pdfInitialPosition.value = null
  if (markdownScrollTimer) {
    clearTimeout(markdownScrollTimer)
    markdownScrollTimer = null
  }
}

/**
 * Open `book`. `options.path` (ZIM article) and `options.q` (in-book search)
 * come from deep links; otherwise the remembered position is restored.
 */
const selectBook = async (book, options = {}) => {
  capturePdfPosition()
  flushPendingSave()
  resetReaderUi()
  readerNotice.value = ''
  libraryCollapsed.value = true
  selectedBook.value = book
  refreshBookmarks()
  progressStore.touchBook(book.filename, {
    title: book.title || getDisplayName(book.filename),
    format: fileExt(book.filename).toLowerCase()
  })
  bookSearchQuery.value = options.q || ''
  if (options.q) bookSearchOpen.value = true
  // Deep-link opens already have the right URL; plain clicks record the file now
  // so a reload during loading reopens the same book.
  const saved = progressStore.getPosition(book.filename)
  const deepLinkPath = options.path || null
  const deepLinkPage = options.page || null
  if (deepLinkPage) {
    // Keep the saved spot within the page when the link points at that page.
    const offset = saved?.type === 'pdf' && saved.page === deepLinkPage ? saved.offset || 0 : 0
    pdfInitialPosition.value = { page: deepLinkPage, offset }
  } else if (saved?.type === 'pdf') {
    pdfInitialPosition.value = { page: saved.page, offset: saved.offset || 0 }
  }
  if (!options.path && !options.q && !deepLinkPage) syncUrl()
  markdownRestoring = true

  await nextTick()
  if (selectedBook.value !== book) return

  const isCurrent = await selectWithUnifiedReader(book, apiService, {
    zimPath: deepLinkPath || (saved?.type === 'zim' ? saved.path : null),
    epubCfi: saved?.type === 'epub' ? saved.cfi : null,
    prefs: readerPrefs.value,
    onEpubRelocated: (position) => schedulePositionSave(book.filename, position)
  })
  if (!isCurrent || selectedBook.value !== book) return

  if (isZimSelected.value) {
    if (zimNativeArticle.value) onZimArticleShown(zimNativeArticle.value)
    if (zimStartPathFailed.value) {
      readerNotice.value = deepLinkPath
        ? t('books.notices.articleMissing', { path: deepLinkPath })
        : t('books.notices.lastArticleMissing')
    }
  }

  if (isMarkdownSelected.value) {
    await nextTick()
    if (selectedBook.value !== book) return
    if (saved?.type === 'md' && saved.line > 1) scrollToMarkdownLine(saved.line)
  }
  markdownRestoring = false

  if (options.q && supportsBookSearch.value) {
    await runBookSearch()
    if (selectedBook.value !== book) return
  }
  syncUrl()
}

const returnToLibrary = ({ updateUrl = true } = {}) => {
  capturePdfPosition()
  flushPendingSave()
  resetReaderUi()
  disposeUnifiedReader()
  readerFocusMode.value = false
  libraryCollapsed.value = false
  selectedBook.value = null
  bookmarks.value = []
  markdownRestoring = false
  if (updateUrl) replaceQuery({})
}

const loadBooks = async () => {
  booksLoading.value = true
  booksError.value = null
  try {
    const response = await apiService.getBooks()
    books.value = response.data || []
  } catch (err) {
    booksError.value = apiService.handleError(err)
  } finally {
    booksLoading.value = false
  }
}

onMounted(async () => {
  window.addEventListener('message', handleZimMessage)
  window.addEventListener('keydown', handleReaderKeyboard)
  window.addEventListener('pagehide', onPageHide)
  document.addEventListener('visibilitychange', onVisibilityChange)
  await loadBooks()
  booksLoaded.value = true
  if (route.path === BOOKS_ROUTE_PATH) await applyRouteQuery(route.query)
})

onBeforeUnmount(() => {
  capturePdfPosition()
  flushPendingSave()
  window.removeEventListener('message', handleZimMessage)
  window.removeEventListener('keydown', handleReaderKeyboard)
  window.removeEventListener('pagehide', onPageHide)
  document.removeEventListener('visibilitychange', onVisibilityChange)
  if (markdownScrollTimer) clearTimeout(markdownScrollTimer)
  if (liveMessageTimer) clearTimeout(liveMessageTimer)
  disposeUnifiedReader()
})
</script>

<style scoped>
.books-page {
  --panel: var(--surface);
  --panel-soft: var(--surface-2);
  --panel-ink: var(--bg);
  --line: var(--border);
  --muted: var(--text-muted);

  flex: 1;
  min-height: 0;
  overflow: hidden;
}

:global(.app-container:has(.books-page)) {
  height: 100dvh;
  min-height: 0;
  overflow: hidden;
}

:global(.app-container:has(.books-page) .navbar),
:global(.app-container:has(.books-page) .app-footer) {
  flex-shrink: 0;
}

:global(.page-content:has(.books-page)) {
  min-height: 0;
  display: flex;
  overflow: hidden;
  padding: 0.65rem 0.9rem 0.8rem;
}

:global(.app-container:has(.books-page) .app-footer) {
  display: none;
}

.books-layout {
  display: grid;
  grid-template-columns: minmax(270px, 320px) 1fr;
  gap: 1rem;
  height: 100%;
  min-height: 0;
  position: relative;
}

.books-layout.library-collapsed {
  grid-template-columns: 1fr;
  grid-template-rows: minmax(0, 1fr);
}

.books-library,
.reader-stage {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 12px;
  box-shadow: 0 12px 36px rgba(0, 0, 0, 0.18);
  min-height: 0;
}

.books-library {
  padding: 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  overflow: hidden;
}



.library-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 0.6rem;
}

.library-header-copy {
  min-width: 0;
}

.library-header h2 {
  margin: 0;
  color: var(--text);
  font-size: 1.15rem;
}

.library-header p {
  margin: 0.2rem 0 0;
  color: var(--muted);
  font-size: 0.82rem;
}

.library-toggle {
  width: 2.2rem;
  height: 2.2rem;
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  background: linear-gradient(180deg, var(--bg) 0%, var(--surface-sunken) 100%);
  color: var(--text);
  cursor: pointer;
  font-size: 1rem;
  font-weight: 700;
  line-height: 1;
  transition: transform 0.15s ease, border-color 0.15s ease, background 0.15s ease;
}

.library-expand {
  position: absolute;
  top: 1rem;
  left: 1rem;
  z-index: 10;
  flex-shrink: 0;
}

.library-toggle:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
  transform: translateY(-1px);
}

.library-toggle:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.library-search {
  margin-top: 0.2rem;
}

.search-input,
.zim-search-input {
  width: 100%;
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: 8px;
  color: var(--text);
  padding: 0.6rem 0.75rem;
}

.search-input:focus,
.zim-search-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgba(31, 146, 136, 0.2);
}

.library-hint,
.reader-subtle {
  margin: 0;
  color: var(--muted);
  font-size: 0.8rem;
}

.progress-transfer {
  margin-top: auto;
  padding-top: 0.5rem;
  border-top: 1px solid var(--line);
  display: grid;
  gap: 0.4rem;
  font-size: 0.85rem;
}

.progress-transfer summary {
  cursor: pointer;
  color: var(--muted);
}

.progress-transfer-actions {
  display: flex;
  gap: 0.5rem;
  margin: 0.4rem 0;
}

.progress-transfer-btn {
  position: relative;
  border: 1px solid rgba(255, 255, 255, 0.15);
  border-radius: 8px;
  background: transparent;
  color: inherit;
  padding: 0.35rem 0.75rem;
  cursor: pointer;
  font: inherit;
}

.progress-file-input {
  position: absolute;
  width: 1px;
  height: 1px;
  opacity: 0;
  overflow: hidden;
}

.books-list {
  display: flex;
  flex-direction: column;
  gap: 0.55rem;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

.book-item {
  border: 1px solid var(--line);
  background: var(--panel-soft);
  border-radius: 10px;
  padding: 0.65rem 0.7rem;
  color: var(--text);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.2s ease, transform 0.2s ease;
}

.book-item:hover {
  border-color: var(--accent);
  transform: translateY(-1px);
}

.book-item.active {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.book-title-row {
  display: flex;
  align-items: center;
  gap: 0.4rem;
}

.book-title {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-weight: 600;
}

.book-format {
  background: rgba(245, 165, 36, 0.2);
  border: 1px solid rgba(245, 165, 36, 0.5);
  color: var(--accent);
  border-radius: 999px;
  padding: 0.05rem 0.4rem;
  font-size: 0.68rem;
}

.book-filename,
.book-size {
  display: block;
  color: var(--muted);
  font-size: 0.75rem;
}

.reader-stage {
  padding: 0.55rem;
  display: flex;
  overflow: hidden;
}

.reader-shell {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}













.badge {
  border-radius: 999px;
  border: 1px solid var(--line);
  font-size: 0.7rem;
  padding: 0.12rem 0.45rem;
  color: var(--text);
  background: var(--bg);
}


.badge-idle { background: var(--surface); }
.badge-loading { background: var(--surface-2); border-color: var(--border-strong); }
.badge-ready { background: var(--accent-soft); border-color: var(--accent); }
.badge-error { background: var(--danger-soft); border-color: var(--danger); }
.badge-warning { background: var(--accent-soft); border-color: var(--accent-line); }

.reader-toolbar-search {
  display: grid;
  grid-template-columns: 1fr auto;
  gap: 0.5rem;
}

.status-card {
  border-radius: 10px;
  padding: 0.42rem 0.58rem;
  font-size: 0.8rem;
  margin: 0;
}

.status-loading {
  background: rgba(59, 92, 126, 0.3);
  border: 1px solid var(--border-strong);
  color: var(--text);
}

.status-error {
  background: rgba(162, 51, 47, 0.25);
  border: 1px solid var(--danger);
  color: var(--danger);
}

.status-warning {
  background: rgba(132, 92, 24, 0.25);
  border: 1px solid var(--accent-line);
  color: var(--accent-text);
}

.reader-canvas {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  display: flex;
}



.reader-canvas > * {
  min-width: 0;
}

.reader-surface {
  width: 100%;
  height: 100%;
  min-height: 0;
  border-radius: 10px;
  border: 1px solid #ccd4db;
  background: #ffffff;
  overflow: auto;
}

.epub-viewer {
  overflow: hidden;
}

.markdown-reader {
  background: var(--reader-bg, #ffffff);
}

.markdown-content {
  max-width: 920px;
  margin: 0 auto;
  padding: 1.5rem;
  color: var(--reader-text, #111111);
  line-height: 1.6;
}

.markdown-content :deep(a) {
  color: var(--reader-link, #1a5fb4);
}

.markdown-content :deep(pre) {
  background: var(--reader-code, #f4f6f8);
  border: 1px solid var(--reader-border, #dbe1e6);
  border-radius: 6px;
  padding: 0.85rem;
  overflow-x: auto;
}

.markdown-content :deep(code) {
  background: var(--reader-code, #eef1f4);
  border-radius: 4px;
  padding: 0.1rem 0.25rem;
}

.markdown-content :deep(.md-block) {
  transition: background-color 0.4s ease;
  border-radius: 4px;
}

.markdown-content :deep(.md-block-target) {
  background-color: rgba(245, 165, 36, 0.22);
}

.pdf-reader {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.pdf-viewer-surface {
  flex: 1;
  min-height: 0;
  width: 100%;
}

.pdf-message {
  margin: auto;
  padding: 1.5rem;
  text-align: center;
  color: #4b5563;
}

.pdf-message a {
  color: #1a5fb4;
}

.zim-reader {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  flex: 1;
  width: 100%;
  height: 100%;
  min-height: 0;
}

.zim-search-feedback {
  min-height: 0;
}

.zim-search-button {
  border: 1px solid var(--accent);
  background: var(--accent-soft);
  color: var(--accent);
  border-radius: 8px;
  padding: 0.45rem 0.75rem;
  cursor: pointer;
}

.zim-search-button:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.zim-search-results {
  display: flex;
  flex-wrap: wrap;
  gap: 0.45rem;
  margin-top: 0.55rem;
}

.zim-search-result {
  border: 1px solid var(--border-strong);
  background: var(--surface-2);
  color: var(--text);
  border-radius: 999px;
  padding: 0.35rem 0.6rem;
  font-size: 0.78rem;
  cursor: pointer;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.zim-search-result.current,
.zim-search-result:disabled {
  background: var(--surface-3);
  border-color: var(--border-strong);
  color: var(--text-muted);
  cursor: default;
}

.zim-content {
  border-color: var(--line);
  flex: 1;
  min-height: 0;
  display: flex;
  overflow: hidden;
  background: var(--bg);
}

.zim-native-frame {
  width: 100%;
  flex: 1;
  height: 100%;
  border: none;
  display: block;
  background: #ffffff;
}




.toolbar-button,
.toolbar-select {
  border: 1px solid var(--border-strong);
  background: var(--bg);
  color: var(--text);
  border-radius: 8px;
  padding: 0.22rem 0.55rem;
  font-size: 0.76rem;
  cursor: pointer;
}

.toolbar-button:hover:not(:disabled) {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.toolbar-button:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.toolbar-button:focus-visible,
.toolbar-select:focus-visible,
.bookmark-jump:focus-visible,
.bookmark-remove:focus-visible,
.zim-search-result:focus-visible,
.book-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.toolbar-value {
  color: var(--muted);
  font-size: 0.74rem;
  min-width: 2.8rem;
  text-align: center;
}

.bookmarks-panel {
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 0.5rem 0.6rem;
  background: var(--bg);
  flex-shrink: 0;
}

.bookmark-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  max-height: 200px;
  overflow-y: auto;
}

.bookmark-item {
  display: flex;
  gap: 0.3rem;
}

.bookmark-jump {
  flex: 1;
  min-width: 0;
  display: flex;
  justify-content: space-between;
  gap: 0.6rem;
  text-align: left;
  border: 1px solid var(--line);
  background: var(--panel-soft);
  color: var(--text);
  border-radius: 8px;
  padding: 0.35rem 0.55rem;
  cursor: pointer;
}

.bookmark-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bookmark-date {
  color: var(--muted);
  font-size: 0.72rem;
  white-space: nowrap;
}

.bookmark-remove {
  border: 1px solid var(--line);
  background: var(--surface);
  color: var(--danger);
  border-radius: 8px;
  padding: 0 0.6rem;
  cursor: pointer;
}

.zim-search-feedback {
  flex-shrink: 0;
  max-height: 30%;
  overflow-y: auto;
}

.zim-search-result .result-title {
  overflow: hidden;
  text-overflow: ellipsis;
}

.zim-search-result.detailed {
  border-radius: 8px;
  white-space: normal;
  display: flex;
  flex-direction: column;
  text-align: left;
  width: 100%;
}

.result-snippet {
  color: var(--text-muted);
  font-size: 0.72rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 100%;
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

.reader-empty {
  height: 100%;
  width: 100%;
  display: grid;
  place-content: center;
  color: var(--muted);
  text-align: center;
}

.library-empty {
  color: var(--muted);
  font-style: italic;
}

.library-empty a,
.reader-subtle a {
  color: var(--accent);
}

.reader-toolbar {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
  padding: 0.1rem 0 0.2rem;
}

.reader-toolbar-row {
  display: flex;
  align-items: center;
  gap: 0.3rem;
  min-width: 0;
}

.reader-title-stack {
  min-width: 0;
  flex: 1;
  padding: 0 0.3rem;
}

.reader-title-stack h3 {
  margin: 0;
  color: var(--text);
  font-size: 0.98rem;
  line-height: 1.25;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.reader-subtitle {
  margin: 0.08rem 0 0;
  color: var(--muted);
  font-size: 0.72rem;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.icon-button {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 2.25rem;
  height: 2.25rem;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: var(--text);
  cursor: pointer;
}

.icon-button:hover:not(:disabled),
.icon-button.active {
  border-color: var(--border-strong);
  background: var(--surface-2);
}

.icon-button.active {
  color: var(--accent);
}

.icon-button:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.icon-button:focus-visible,
.reader-menu-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.reader-menu-backdrop {
  position: fixed;
  inset: 0;
  z-index: 40;
}

.reader-menu {
  position: absolute;
  top: calc(100% + 0.25rem);
  right: 0;
  z-index: 41;
  width: min(19rem, calc(100vw - 1rem));
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.45rem;
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: 0 16px 40px rgba(0, 0, 0, 0.45);
}

.reader-menu-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  padding: 0.3rem 0.4rem;
  color: var(--text);
  font-size: 0.85rem;
}

.reader-menu-label {
  color: var(--muted);
  font-size: 0.8rem;
}

.reader-menu-controls {
  display: flex;
  align-items: center;
  gap: 0.25rem;
}

.reader-menu-item {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  width: 100%;
  padding: 0.55rem 0.5rem;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 0.88rem;
  text-align: left;
  cursor: pointer;
}

.reader-menu-item:hover {
  background: var(--surface-2);
}

.reader-menu-info {
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
  margin: 0.2rem 0 0;
  padding: 0.45rem 0.5rem 0.15rem;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 0.75rem;
}

.reader-menu-filename {
  overflow-wrap: anywhere;
}

.library-empty p {
  margin: 0 0 0.4rem;
}

/* Library and reader side by side: the stage is the second column. */
.toolbar-library-toggle {
  display: inline-flex;
}

/* Wide layout: the search box is always shown, so its toggle is not needed. */
@media (min-width: 1081px) {
  .search-toggle {
    display: none;
  }
}

/* Focus mode hides the app chrome (top bar, bottom navigation) as well. */
:global(.app-container:has(.books-page.reader-focus) .topbar),
:global(.app-container:has(.books-page.reader-focus) .bottom-nav) {
  display: none;
}

:global(.app-container:has(.books-page.reader-focus) .page-content) {
  padding: 0.35rem;
}

@media (max-width: 1080px) {
  /* One pane at a time: the library, or the open book. */
  .books-layout,
  .books-layout.library-collapsed {
    grid-template-columns: 1fr;
    grid-template-rows: minmax(0, 1fr);
  }

  .books-page.has-book .books-library,
  .books-page:not(.has-book) .reader-stage,
  .library-collapse,
  .library-expand,
  .toolbar-library-toggle {
    display: none;
  }
}

@media (max-width: 640px) {
  :global(.page-content:has(.books-page)) {
    padding: 0.45rem 0.55rem 0.55rem;
  }

  /* The open book runs edge to edge: no card around the reader. */
  :global(.page-content:has(.books-page.has-book)) {
    padding: 0;
  }

  .books-library {
    border-radius: 10px;
  }

  .reader-stage {
    border: none;
    border-radius: 0;
    box-shadow: none;
    padding: 0;
  }

  .reader-shell {
    gap: 0;
  }

  .reader-toolbar {
    padding: 0.35rem 0.45rem;
    border-bottom: 1px solid var(--line);
  }

  .reader-toolbar-row {
    gap: 0.15rem;
  }

  .reader-subtitle {
    display: none;
  }

  .reader-surface {
    border: none;
    border-radius: 0;
  }

  .bookmarks-panel,
  .zim-search-feedback,
  .reader-shell > .status-card {
    margin: 0.4rem 0.45rem 0;
  }

  .reader-menu {
    right: 0.45rem;
  }
}
</style>
