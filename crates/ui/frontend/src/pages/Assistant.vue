<template>
  <div class="assistant-page">
    <div class="assistant-layout">
      <aside class="model-sidebar" :class="{ collapsed: sidebarCollapsed, narrow: isNarrow }">
        <div class="sidebar-header">
          <div class="sidebar-title">
            <h3>{{ t('assistant.library') }}</h3>
            <span v-if="isNarrow && sidebarCollapsed && selectedModel" class="sidebar-current" :class="{ loaded: hasLoadedModel }" :title="selectedModel.filename">{{ selectedModel.filename }}</span>
          </div>
          <button
            class="icon-btn"
            :aria-label="sidebarCollapsed ? t('assistant.expandLibrary') : t('assistant.collapseLibrary')"
            :title="sidebarCollapsed ? t('common.expandPanel') : t('common.collapsePanel')"
            :aria-expanded="String(!sidebarCollapsed)"
            @click="toggleSidebar"
          >
            <template v-if="isNarrow">{{ sidebarCollapsed ? '▾' : '▴' }}</template>
            <template v-else>{{ sidebarCollapsed ? '»' : '«' }}</template>
          </button>
        </div>

        <div v-if="!sidebarCollapsed" class="sidebar-content">
          <router-link
            v-if="!adminLocked"
            class="btn btn-primary import-link"
            :to="{ name: 'ContentManager', query: { category: 'models' } }"
          >
            {{ t('assistant.openContentManager') }}
          </router-link>
          <router-link
            v-else-if="authState.requiresAuth && !authState.readonly"
            class="btn btn-secondary import-link"
            to="/login"
          >
            {{ t('assistant.loginToManage') }}
          </router-link>
          <p class="hint-text">{{ t('assistant.uploadHint') }}</p>

          <div class="model-list">
            <button
              v-for="model in models"
              :key="model.filename"
              class="model-item"
              :class="{ active: selectedModel?.filename === model.filename }"
              @click="selectModel(model)"
            >
              <span class="model-name">{{ model.filename }}</span>
              <span class="model-meta">{{ formatBytes(model.size_bytes || model.size || 0) }}</span>
            </button>
            <p v-if="!models.length" class="empty-state">{{ t('assistant.noModels') }}</p>
          </div>
        </div>
      </aside>

      <section class="chat-panel">
        <template v-if="hasLoadedModel">
          <div v-if="!(isNarrow && sidebarCollapsed)" class="status-row">
            <p class="status-model loaded">
              {{ modelStatusText }}
            </p>
          </div>

          <div ref="chatHistoryRef" class="chat-history">
            <div v-for="message in messages" :key="message.id" class="bubble" :class="[message.role, { streaming: message.streaming }]">
              <div
                v-if="message.role === 'assistant'"
                class="bubble-content markdown-content"
              >
                <details v-if="shouldShowThinkingBlock(message)" class="think-block" :open="message.isThinking || message.waitingForFirstToken">
                  <summary class="think-summary">{{ message.isThinking || message.waitingForFirstToken ? t('assistant.thinkingActive') : t('assistant.thinking') }}</summary>
                  <div class="think-content">{{ message.thinkText || (message.waitingForModel ? t('assistant.waitingForModel') : t('assistant.preparing')) }}<span v-if="message.isThinking || message.waitingForFirstToken" class="think-cursor">▌</span></div>
                </details>
                <div v-html="renderAssistantMarkdown(message)" @click="onMarkdownClick"></div>
                <p v-if="message.lengthLimited" class="bubble-note">{{ t('assistant.lengthLimited') }}</p>
                <p v-if="message.error" class="bubble-error">{{ message.error }}</p>
                <div v-if="!message.streaming && message.text?.trim()" class="bubble-actions">
                  <button type="button" class="bubble-action" @click="copyAnswer(message)">
                    {{ copiedMessageId === message.id ? t('common.copied') : t('common.copy') }}
                  </button>
                </div>
                <div v-if="Array.isArray(message.sources)" class="sources-row">
                  <span class="sources-label">{{ t('assistant.sources') }}</span>
                  <template v-if="message.sources.length">
                    <template v-for="source in message.sources" :key="source.n">
                      <router-link
                        v-if="source.link"
                        class="source-chip"
                        :to="source.link"
                        :title="`${source.title} — ${source.source}`"
                      >
                        <span class="source-num">[{{ source.n }}]</span><span class="source-title">{{ source.title }}</span>
                        <span class="source-file">{{ source.source }}</span>
                      </router-link>
                      <span v-else class="source-chip" :title="`${source.title} — ${source.source}`">
                        <span class="source-num">[{{ source.n }}]</span><span class="source-title">{{ source.title }}</span>
                        <span class="source-file">{{ source.source }}</span>
                      </span>
                    </template>
                  </template>
                  <span v-else class="sources-empty">{{ t('assistant.noSources') }}</span>
                </div>
              </div>
              <div v-else class="bubble-content plain-content">{{ message.text }}</div>
            </div>
            <p v-if="!messages.length" class="empty-state">{{ t('assistant.startHint') }}</p>
          </div>

          <div class="controls">
            <textarea
              v-model="prompt"
              class="prompt-input"
              rows="4"
              :placeholder="t('assistant.promptPlaceholder')"
              aria-keyshortcuts="Control+Enter Meta+Enter"
              @keydown.enter="onPromptKeydown"
            ></textarea>

            <div class="preset-row">
              <span class="preset-label">{{ t('assistant.mode') }}</span>
              <div class="preset-group">
                <button
                  v-for="p in presets"
                  :key="p.id"
                  class="preset-btn"
                  :class="{ active: selectedPreset === p.id }"
                  :title="t(`assistant.presets.${p.id}.description`)"
                  @click="selectedPreset = p.id"
                >{{ t(`assistant.presets.${p.id}.label`) }}</button>
              </div>
              <label
                class="library-toggle"
                :title="t('assistant.useLibraryHint')"
              >
                <input v-model="useLibrary" type="checkbox" :disabled="streaming" />
                {{ t('assistant.useLibrary') }}
              </label>
            </div>

            <div class="action-row">
              <template v-if="!streaming">
                <button class="btn btn-primary" :title="t('assistant.sendShortcut')" @click="sendPrompt" :disabled="!canSend">{{ t('assistant.send') }}</button>
              </template>
              <template v-else>
                <button class="btn btn-danger" @click="stopGeneration">{{ t('assistant.stop') }}</button>
              </template>
              <button class="btn btn-secondary" @click="restartConversation" :disabled="!messages.length && !prompt.trim()">{{ t('assistant.restart') }}</button>
              <button class="btn btn-secondary" @click="regenerate" :disabled="!messages.length">{{ t('assistant.regenerate') }}</button>
            </div>
          </div>
        </template>

        <div v-else class="assistant-gate">
          <div class="assistant-gate-card">
            <h3>{{ assistantEmptyTitle }}</h3>
            <p class="assistant-gate-body">{{ assistantEmptyBody }}</p>
            <p v-if="assistantGateNote" class="assistant-gate-note">{{ assistantGateNote }}</p>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>

<script setup>
import { computed, ref, onMounted, onBeforeUnmount, nextTick, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { formatBytes } from '../i18n/index.js'
import { apiService } from '../services/api'
import { useAuthState, isAdminLocked } from '../services/auth'
import { dropUnknownCitations, linkCitations, normalizeSources, withoutCitations } from '../services/citations'
import { copyText } from '../services/clipboard.js'
import { marked } from 'marked'
import DOMPurify from 'dompurify'

const { t } = useI18n()
const authState = useAuthState()
const adminLocked = computed(() => isAdminLocked())
const router = useRouter()

const STORAGE_KEY_MODEL = 'fyr_assistant_default_model'
const STORAGE_KEY_HISTORY = 'fyr_assistant_history'
const STORAGE_KEY_USE_LIBRARY = 'fyr_assistant_use_library'
const STORAGE_KEY_PRESET = 'fyr_assistant_preset'
// The server fits history into the model's context itself (oldest turns are
// dropped first), so send a generous tail and let it budget.
const MAX_HISTORY_MESSAGES = 40
const LIBRARY_SOURCES_LIMIT = 4

const readPref = (key) => {
  try { return localStorage.getItem(key) } catch { return null }
}

const writePref = (key, value) => {
  try { localStorage.setItem(key, value) } catch { /* ignore storage failures */ }
}

const presets = [
  // Labels and descriptions: assistant.presets.<id>.label / .description
  { id: 'precise', temperature: 0.1, maxTokens: 512 },
  { id: 'balanced', temperature: 0.2, maxTokens: 512 },
  { id: 'creative', temperature: 0.7, maxTokens: 1024 }
]

const sidebarCollapsed = ref(false)
// Phones/tablets stack the library above the chat; there it folds into a
// one-line bar once a model is chosen so the chat is not pushed off screen.
const NARROW_QUERY = '(max-width: 1024px)'
const narrowMedia = typeof window !== 'undefined' && window.matchMedia ? window.matchMedia(NARROW_QUERY) : null
const isNarrow = ref(!!narrowMedia?.matches)
const onNarrowChange = (event) => { isNarrow.value = event.matches }
const models = ref([])
const selectedModel = ref(null)
const modelHealth = ref(null)
const messages = ref([])
const prompt = ref('')
const selectedPreset = ref(presets.some(p => p.id === readPref(STORAGE_KEY_PRESET)) ? readPref(STORAGE_KEY_PRESET) : 'balanced')
const useLibrary = ref(readPref(STORAGE_KEY_USE_LIBRARY) === 'true')
const loadingModel = ref(false)
const streaming = ref(false)
const chatHistoryRef = ref(null)
const activeAssistantMessage = ref(null)
const copiedMessageId = ref(null)
let copiedTimer = null

// Copy the answer as Markdown (without the thinking block).
const copyAnswer = async (message) => {
  if (!(await copyText(dropUnknownCitations(message.text, message.sources)))) return
  copiedMessageId.value = message.id
  clearTimeout(copiedTimer)
  copiedTimer = setTimeout(() => { copiedMessageId.value = null }, 1500)
}
let eventSource = null
let modelLoadSequence = 0

const currentPreset = computed(() => presets.find(p => p.id === selectedPreset.value) ?? presets[1])

const canSend = computed(() => {
  return !!selectedModel.value && !!modelHealth.value?.loaded && prompt.value.trim().length > 0 && !streaming.value && !loadingModel.value
})

const hasLoadedModel = computed(() => !!selectedModel.value && !!modelHealth.value?.loaded && !loadingModel.value)

const modelStatusText = computed(() => {
  if (!selectedModel.value) return t('assistant.status.none')
  if (loadingModel.value) return t('assistant.status.loading', { name: selectedModel.value.filename })
  if (!modelHealth.value) return t('assistant.status.selected', { name: selectedModel.value.filename })
  if (modelHealth.value.error) return t('assistant.status.health', { error: modelHealth.value.error })
  if (modelHealth.value.loaded) return t('assistant.status.loaded', { name: selectedModel.value.filename })
  return t('assistant.status.selected', { name: selectedModel.value.filename })
})

const assistantEmptyTitle = computed(() => {
  if (loadingModel.value) return t('assistant.gate.loadingTitle')
  if (!selectedModel.value && !models.value.length) return t('assistant.gate.noModelsTitle')
  if (!selectedModel.value) return t('assistant.gate.selectTitle')
  if (modelHealth.value?.error) return t('assistant.gate.unavailableTitle')
  return t('assistant.gate.notLoadedTitle')
})

const assistantEmptyBody = computed(() => {
  if (loadingModel.value) return modelStatusText.value
  if (!selectedModel.value && !models.value.length) return t('assistant.gate.noModelsBody')
  if (!selectedModel.value) return t('assistant.gate.selectBody')
  if (modelHealth.value?.error) return modelStatusText.value
  return modelStatusText.value
})

const assistantGateNote = computed(() => {
  if (loadingModel.value) return t('assistant.gate.loadingNote')
  // The body already says what to do when no model is selected.
  if (!selectedModel.value) return ''
  if (modelHealth.value?.error) return t('assistant.gate.unavailableNote')
  return t('assistant.gate.notLoadedNote')
})

const generateId = () => {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID()
  }
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, (c) => {
    const r = Math.random() * 16 | 0
    const v = c === 'x' ? r : (r & 0x3 | 0x8)
    return v.toString(16)
  })
}

const toggleSidebar = () => {
  sidebarCollapsed.value = !sidebarCollapsed.value
}

// Follow streamed text only while the reader is at the end of the chat:
// someone who scrolled up to read an earlier answer is not pulled back down
// by every token. Sending a message always scrolls (`force`).
const NEAR_BOTTOM_PX = 80
const scrollChatHistoryToBottom = async (force = false) => {
  const before = chatHistoryRef.value
  const wasNearBottom = !before || before.scrollHeight - before.scrollTop - before.clientHeight <= NEAR_BOTTOM_PX
  await nextTick()
  const element = chatHistoryRef.value
  if (element && (force || wasNearBottom)) {
    element.scrollTop = element.scrollHeight
  }
}

// Ctrl+Enter (Windows/Linux) or Cmd+Enter (macOS) sends; plain Enter adds
// a new line, which is what phone keyboards expect.
const onPromptKeydown = (event) => {
  if (event.isComposing || !(event.ctrlKey || event.metaKey)) return
  event.preventDefault()
  sendPrompt()
}

const persistConversation = () => {
  const storedMessages = messages.value
    .filter((message) => !message.streaming)
    .map((message) => ({
      id: message.id,
      role: message.role,
      text: message.text || '',
      thinkText: message.thinkText || '',
      isThinking: false,
      streaming: false,
      ...(Array.isArray(message.sources) ? { sources: message.sources } : {}),
      ...(message.lengthLimited ? { lengthLimited: true } : {}),
      ...(message.error ? { error: message.error } : {})
    }))

  try {
    localStorage.setItem(STORAGE_KEY_HISTORY, JSON.stringify({ messages: storedMessages }))
  } catch {
    // Ignore storage failures; the assistant still functions without persistence.
  }
}

const restoreConversation = () => {
  let stored = null
  try {
    stored = localStorage.getItem(STORAGE_KEY_HISTORY)
  } catch {
    stored = null
  }

  if (!stored) return

  try {
    const parsed = JSON.parse(stored)
    const restoredMessages = Array.isArray(parsed?.messages) ? parsed.messages : []
    messages.value = restoredMessages
      .filter((message) => message && typeof message === 'object' && typeof message.role === 'string')
      .map((message) => ({
        id: typeof message.id === 'string' && message.id ? message.id : generateId(),
        role: message.role,
        text: String(message.text || ''),
        thinkText: String(message.thinkText || ''),
        // A reload can never resume a stream, so never restore a live
        // "Thinking…" indicator.
        isThinking: false,
        streaming: false,
        sources: Array.isArray(message.sources) ? normalizeSources(message.sources) : null,
        lengthLimited: message.lengthLimited === true,
        error: typeof message.error === 'string' ? message.error : ''
      }))
  } catch {
    messages.value = []
  }
}

const activateModel = async (model) => {
  if (!model) return

  if (
    selectedModel.value?.filename === model.filename &&
    modelHealth.value?.loaded &&
    !loadingModel.value
  ) {
    return
  }

  const isModelSwitch = !!selectedModel.value?.filename && selectedModel.value.filename !== model.filename

  const selectionSequence = ++modelLoadSequence
  stopGeneration()

  if (isModelSwitch) {
    messages.value = []
    prompt.value = ''
    persistConversation()
  }

  selectedModel.value = model
  modelHealth.value = null
  loadingModel.value = true

  try {
    localStorage.setItem(STORAGE_KEY_MODEL, model.filename)
  } catch {
    // Ignore storage failures; the assistant still functions without persistence.
  }

  try {
    await loadHealth(model.filename)
    if (selectionSequence !== modelLoadSequence) return

    if (!modelHealth.value?.loaded) {
      await apiService.loadModel(model.filename)
      if (selectionSequence !== modelLoadSequence) return
      await loadHealth(model.filename)
    }
  } catch (error) {
    if (selectionSequence !== modelLoadSequence) return
    const detail = apiService.handleError(error)
    modelHealth.value = {
      loaded: false,
      error: detail
    }
  } finally {
    if (selectionSequence === modelLoadSequence) {
      loadingModel.value = false
    }
  }
}

const selectModel = async (model) => {
  if (isNarrow.value) sidebarCollapsed.value = true
  await activateModel(model)
}

const buildHistory = () => {
  const completedMessages = messages.value.filter(
    m => !m.streaming && (m.role === 'user' || (m.role === 'assistant' && m.text?.trim()))
  )
  const recent = completedMessages.slice(-MAX_HISTORY_MESSAGES)
  return recent.map(m => ({ role: m.role, text: withoutCitations(m.text, m.sources) }))
}

const sendPrompt = () => {
  if (!canSend.value) return

  stopGeneration()

  const userPrompt = prompt.value
  const history = buildHistory()
  messages.value.push({ id: generateId(), role: 'user', text: userPrompt })

  messages.value.push({
    id: generateId(),
    role: 'assistant',
    rawText: '',
    text: '',
    thinkText: '',
    isThinking: false,
    waitingForFirstToken: true,
    waitingForModel: false,
    lengthLimited: false,
    streaming: true,
    sources: null,
    error: ''
  })
  // Mutate through the reactive proxy (not the raw object) so streamed
  // tokens re-render immediately.
  const assistantMessage = messages.value[messages.value.length - 1]
  activeAssistantMessage.value = assistantMessage

  const preset = currentPreset.value
  streaming.value = true
  // Save the user's prompt now; the streaming reply is persisted on completion.
  persistConversation()
  eventSource = apiService.streamInference(
    selectedModel.value.filename,
    {
      prompt: userPrompt,
      temperature: preset.temperature,
      maxTokens: preset.maxTokens,
      history,
      useLibrary: useLibrary.value,
      sourcesLimit: LIBRARY_SOURCES_LIMIT
    },
    {
      onSources: (sources) => {
        assistantMessage.sources = sources
      },
      onStatus: (status) => {
        if (status === 'waiting') {
          assistantMessage.waitingForModel = true
        } else if (status === 'length_limit') {
          assistantMessage.lengthLimited = true
        }
      },
      onToken: (token) => {
        assistantMessage.waitingForFirstToken = false
        assistantMessage.waitingForModel = false
        assistantMessage.rawText += token
        const parsed = parseThinkAndText(assistantMessage.rawText)
        assistantMessage.text = parsed.text
        assistantMessage.thinkText = parsed.thinkText
        assistantMessage.isThinking = parsed.isThinking
        scrollChatHistoryToBottom()
      },
      onDone: () => {
        assistantMessage.streaming = false
        assistantMessage.isThinking = false
        assistantMessage.waitingForFirstToken = false
        activeAssistantMessage.value = null
        streaming.value = false
        eventSource = null
        scrollChatHistoryToBottom()
      },
      onError: (error) => {
        assistantMessage.error = describeStreamError(error)
        assistantMessage.streaming = false
        assistantMessage.isThinking = false
        assistantMessage.waitingForFirstToken = false
        activeAssistantMessage.value = null
        streaming.value = false
        eventSource = null
        scrollChatHistoryToBottom()
      }
    }
  )

  prompt.value = ''
  scrollChatHistoryToBottom(true)
}

const describeStreamError = (error) => {
  const status = error?.response?.status
  if (status === 409) {
    return t('assistant.errors.unloaded')
  }
  // fetch() rejects with a TypeError when the connection drops mid-stream
  // (phone screen off, Wi-Fi blip). The server stops generating once it
  // notices the client is gone.
  if (!status && error instanceof TypeError) {
    return t('assistant.errors.connectionLost')
  }
  return t('assistant.errors.generation', { error: apiService.handleError(error) })
}

// Replace the last exchange instead of appending a duplicate prompt (which
// also fed the previous answer back to the model as history).
const regenerate = () => {
  if (streaming.value || loadingModel.value) return
  let lastUserIndex = -1
  for (let i = messages.value.length - 1; i >= 0; i -= 1) {
    if (messages.value[i].role === 'user') {
      lastUserIndex = i
      break
    }
  }
  if (lastUserIndex === -1) return
  const lastPrompt = messages.value[lastUserIndex].text
  messages.value.splice(lastUserIndex)
  prompt.value = lastPrompt
  sendPrompt()
}

const restartConversation = () => {
  stopGeneration()
  messages.value = []
  prompt.value = ''
  persistConversation()
}

const stopGeneration = () => {
  if (eventSource) {
    eventSource.close()
    eventSource = null
  }
  if (activeAssistantMessage.value) {
    activeAssistantMessage.value.streaming = false
    activeAssistantMessage.value.isThinking = false
    activeAssistantMessage.value.waitingForFirstToken = false
    activeAssistantMessage.value = null
  }
  streaming.value = false
}

const shouldShowThinkingBlock = (message) => {
  return message.role === 'assistant' && (
    !!message.thinkText
    || !!message.isThinking
    || !!message.waitingForFirstToken
  )
}

const renderMarkdown = (text) => {
  const rendered = marked.parse(text || '')
  return DOMPurify.sanitize(rendered, {
    USE_PROFILES: { html: true }
  })
}

// Assistant answers: link [n] citations to their library sources, then render.
const renderAssistantMarkdown = (message) => {
  return renderMarkdown(linkCitations(message.text, message.sources))
}

// Citation links live in v-html, so route them through the SPA router
// instead of a full page load (modifier clicks keep browser behaviour).
const onMarkdownClick = (event) => {
  const anchor = event.target?.closest?.('a.citation')
  if (!anchor) return
  if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
  const href = anchor.getAttribute('href') || ''
  if (!href.startsWith('/') || href.startsWith('//')) return
  event.preventDefault()
  router.push(href)
}

// Split raw streamed text into visible response text and think-block content.
// Multiple <think>…</think> blocks are accumulated into a single thinkText.
// An unclosed <think> block sets isThinking=true so the UI can show a live indicator.
const parseThinkAndText = (raw) => {
  let text = ''
  let thinkText = ''
  let isThinking = false
  let remaining = raw

  while (remaining.length > 0) {
    if (!isThinking) {
      const thinkStart = remaining.indexOf('<think>')
      if (thinkStart === -1) {
        text += remaining
        break
      }
      text += remaining.slice(0, thinkStart)
      remaining = remaining.slice(thinkStart + '<think>'.length)
      isThinking = true
    } else {
      const thinkEnd = remaining.indexOf('</think>')
      if (thinkEnd === -1) {
        thinkText += remaining
        break
      }
      thinkText += remaining.slice(0, thinkEnd)
      remaining = remaining.slice(thinkEnd + '</think>'.length)
      isThinking = false
    }
  }

  return { text, thinkText, isThinking }
}

const loadModels = async () => {
  try {
    const response = await apiService.listAiModels()
    models.value = response.data || []
  } catch (error) {
    console.error('Failed to load models:', error)
  }
}

const loadHealth = async (filename) => {
  try {
    const response = await apiService.getModelHealth(filename)
    modelHealth.value = response.data || null
  } catch {
    modelHealth.value = null
  }
}

const restoreDefaultModel = async () => {
  let savedName = null
  try { savedName = localStorage.getItem(STORAGE_KEY_MODEL) } catch { /* ignore */ }
  if (!savedName) return

  const match = models.value.find(m => m.filename === savedName)
  if (!match) return

  await activateModel(match)
}

onMounted(async () => {
  narrowMedia?.addEventListener?.('change', onNarrowChange)
  restoreConversation()
  await loadModels()
  if (isNarrow.value && models.value.some(m => m.filename === readPref(STORAGE_KEY_MODEL))) {
    sidebarCollapsed.value = true
  }
  await restoreDefaultModel()
})

onBeforeUnmount(() => {
  clearTimeout(copiedTimer)
  narrowMedia?.removeEventListener?.('change', onNarrowChange)
  stopGeneration()
  persistConversation()
})

// Persisting serializes the whole conversation; skip it for every streamed
// token and save once the stream settles (done/error/stop all flip `streaming`).
watch(messages, () => {
  if (!streaming.value) persistConversation()
}, { deep: true })
watch(streaming, (isStreaming) => {
  if (!isStreaming) persistConversation()
})
watch(useLibrary, (value) => writePref(STORAGE_KEY_USE_LIBRARY, value ? 'true' : 'false'))
watch(selectedPreset, (value) => writePref(STORAGE_KEY_PRESET, value))
</script>

<style scoped>
.assistant-page {
  height: 100%;
}

.assistant-layout {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 1rem;
  min-height: calc(100vh - 230px);
}

.model-sidebar,
.chat-panel {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.3);
}

.model-sidebar {
  display: flex;
  flex-direction: column;
  width: 320px;
  min-width: 0;
  transition: width 0.2s ease;
}

.model-sidebar.collapsed {
  width: 64px;
}

.model-sidebar.collapsed:not(.narrow) .sidebar-header {
  justify-content: center;
  padding: 1rem 0;
}

.model-sidebar.collapsed:not(.narrow) .sidebar-title {
  display: none;
}

.sidebar-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 1rem;
  border-bottom: 1px solid var(--border);
}

.sidebar-header h3 {
  margin: 0;
}

.sidebar-title {
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  min-width: 0;
}

.sidebar-current {
  color: var(--text-muted);
  font-size: 0.8rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.icon-btn {
  background: var(--bg);
  color: var(--text);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  width: 32px;
  height: 32px;
  cursor: pointer;
}

.sidebar-content {
  padding: 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.hint-text {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.82rem;
}

.import-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  text-decoration: none;
}

.model-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
  max-height: calc(100vh - 350px);
  overflow: auto;
}

.model-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  padding: 0.65rem;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
  cursor: pointer;
}

.model-item.active {
  border-color: var(--success);
  background: var(--surface);
}

.model-name {
  font-weight: 600;
  font-size: 0.9rem;
  word-break: break-all;
}

.model-meta {
  color: var(--text-muted);
  font-size: 0.8rem;
}

.chat-panel {
  display: flex;
  flex-direction: column;
  padding: 1rem;
  gap: 1rem;
}

.assistant-gate {
  flex: 1;
  min-height: 280px;
  display: grid;
  place-items: center;
}

.assistant-gate-card {
  width: min(620px, 100%);
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: 0 12px 30px rgba(0, 0, 0, 0.28);
  padding: 1.25rem 1.3rem;
}

.assistant-gate-card h3 {
  margin: 0;
  color: var(--text);
  font-size: 1.25rem;
}

.assistant-gate-body {
  margin: 0.5rem 0 0;
  color: var(--text-muted);
  line-height: 1.55;
}

.assistant-gate-note {
  margin: 0.75rem 0 0;
  color: var(--text-muted);
  font-size: 0.9rem;
}

.status-row {
  display: flex;
  justify-content: space-between;
  gap: 1rem;
  flex-wrap: wrap;
}

.status-model {
  margin: 0;
  color: var(--text);
}

.status-model.loaded {
  color: var(--success);
}

.chat-history {
  flex: 1;
  min-height: 280px;
  max-height: calc(100vh - 420px);
  overflow: auto;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.bubble {
  max-width: 78%;
  border-radius: 10px;
  padding: 0.65rem 0.8rem;
  line-height: 1.4;
}

.bubble-content {
  overflow-wrap: anywhere;
}

.plain-content {
  white-space: pre-wrap;
}

.markdown-content :deep(p),
.markdown-content :deep(ul),
.markdown-content :deep(ol),
.markdown-content :deep(blockquote),
.markdown-content :deep(pre) {
  margin: 0 0 0.75rem;
}

.markdown-content :deep(p:last-child),
.markdown-content :deep(ul:last-child),
.markdown-content :deep(ol:last-child),
.markdown-content :deep(blockquote:last-child),
.markdown-content :deep(pre:last-child) {
  margin-bottom: 0;
}

.markdown-content :deep(h1),
.markdown-content :deep(h2),
.markdown-content :deep(h3),
.markdown-content :deep(h4) {
  margin: 0 0 0.6rem;
  line-height: 1.2;
}

.markdown-content :deep(code) {
  font-family: ui-monospace, SFMono-Regular, Consolas, "Liberation Mono", monospace;
  font-size: 0.95em;
}

.markdown-content :deep(pre) {
  overflow: auto;
  padding: 0.75rem;
  border-radius: 8px;
  background: rgba(0, 0, 0, 0.25);
}

.markdown-content :deep(pre code) {
  white-space: pre;
}

.markdown-content :deep(a) {
  color: var(--accent-text);
}

.markdown-content :deep(blockquote) {
  padding-left: 0.75rem;
  border-left: 3px solid rgba(255, 255, 255, 0.25);
  color: var(--text);
}

.bubble.user {
  align-self: flex-end;
  background: var(--surface-3);
}

.bubble.assistant {
  align-self: flex-start;
  background: var(--success-soft);
}

.controls {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.prompt-input {
  width: 100%;
  background: var(--bg);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.75rem;
  resize: vertical;
}

.preset-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.preset-label {
  color: var(--text-muted);
  font-size: 0.85rem;
  white-space: nowrap;
}

.preset-group {
  display: flex;
  gap: 0.4rem;
}

.preset-btn {
  background: var(--bg);
  color: var(--text-muted);
  border: 1px solid var(--border-strong);
  border-radius: 6px;
  padding: 0.3rem 0.75rem;
  font-size: 0.85rem;
  cursor: pointer;
}

.preset-btn.active {
  background: var(--surface);
  border-color: var(--success);
  color: var(--success);
  font-weight: 600;
}

.library-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  margin-left: auto;
  color: var(--text-muted);
  font-size: 0.85rem;
  cursor: pointer;
  user-select: none;
}

.bubble-error {
  margin: 0.5rem 0 0;
  color: var(--danger);
  font-size: 0.85rem;
}

.bubble-actions {
  display: flex;
  justify-content: flex-end;
  margin-top: 0.4rem;
}

.bubble-action {
  background: transparent;
  border: 1px solid rgba(255, 255, 255, 0.18);
  border-radius: 6px;
  color: var(--text-muted);
  font-size: 0.78rem;
  min-height: 1.9rem;
  padding: 0.2rem 0.6rem;
  cursor: pointer;
}

.bubble-action:hover,
.bubble-action:focus-visible {
  color: var(--text-primary);
  border-color: rgba(255, 255, 255, 0.35);
}

.bubble-note {
  margin: 0.5rem 0 0;
  color: var(--text-muted);
  font-size: 0.85rem;
  font-style: italic;
}

.sources-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
  margin-top: 0.6rem;
  padding-top: 0.5rem;
  border-top: 1px solid rgba(255, 255, 255, 0.12);
}

.sources-label {
  color: var(--text-muted);
  font-size: 0.78rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  margin-right: 0.2rem;
}

.sources-empty {
  color: var(--text-muted);
  font-size: 0.82rem;
  font-style: italic;
}

/* One line per chip: on a phone the title and file name are shortened with an
   ellipsis instead of wrapping letter by letter (the full text is the title). */
.source-chip {
  display: inline-flex;
  align-items: baseline;
  gap: 0.3rem;
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  white-space: nowrap;
  padding: 0.2rem 0.55rem;
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  background: var(--surface);
  color: var(--text);
  font-size: 0.8rem;
  text-decoration: none;
}

a.source-chip:hover {
  border-color: var(--success);
  background: var(--surface);
}

.source-num {
  flex: none;
  color: var(--success);
  font-weight: 600;
}

.source-title {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.source-file {
  flex: 0 1000 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--text-muted);
  font-size: 0.75rem;
}

.markdown-content :deep(.citation) {
  color: var(--success);
  font-size: 0.85em;
  font-weight: 600;
  text-decoration: none;
  vertical-align: super;
  line-height: 0;
}

.markdown-content :deep(a.citation:hover) {
  text-decoration: underline;
}

.action-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.6rem;
}

.btn {
  border: 0;
  border-radius: 8px;
  padding: 0.55rem 0.9rem;
  font-weight: 600;
  cursor: pointer;
}

.btn-primary {
  background: var(--accent);
  color: var(--on-accent);
}

.btn-secondary {
  background: var(--surface-3);
  color: var(--text);
}

.btn-danger {
  background: var(--danger);
  color: #fff;
}

.empty-state {
  color: var(--text-muted);
  font-style: italic;
  margin: 0;
}

.think-block {
  margin-bottom: 0.6rem;
  border: 1px solid var(--success);
  border-radius: 6px;
  overflow: hidden;
}

.think-summary {
  padding: 0.35rem 0.6rem;
  font-size: 0.82rem;
  color: var(--text-muted);
  cursor: pointer;
  user-select: none;
  background: var(--success-soft);
  list-style: none;
}

.think-summary::-webkit-details-marker {
  display: none;
}

.think-summary::before {
  content: '▶ ';
  font-size: 0.7em;
}

details.think-block[open] .think-summary::before {
  content: '▼ ';
}

.think-content {
  padding: 0.5rem 0.75rem;
  font-size: 0.82rem;
  color: var(--text-muted);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 12rem;
  overflow-y: auto;
  background: var(--bg);
}

.think-cursor {
  display: inline-block;
  animation: blink 1s step-end infinite;
}

@keyframes blink {
  50% { opacity: 0; }
}

@media (max-width: 1024px) {
  .assistant-layout {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
  }

  .model-sidebar,
  .model-sidebar.collapsed {
    width: 100%;
  }

  .model-sidebar.collapsed .sidebar-header {
    padding: 0.6rem 0.9rem;
    border-bottom: none;
  }

  .model-sidebar.collapsed .sidebar-header h3 {
    font-size: 0.95rem;
  }

  .assistant-layout {
    gap: 0.75rem;
    min-height: 0;
  }

  .model-sidebar.collapsed .sidebar-current.loaded {
    color: var(--success);
  }
}

@media (max-width: 768px) {
  .chat-panel {
    padding: 0.75rem;
    gap: 0.75rem;
  }

  .preset-row {
    flex-wrap: wrap;
    gap: 0.5rem 0.75rem;
  }

  .action-row > .btn {
    flex: 1 1 auto;
  }
}
</style>
