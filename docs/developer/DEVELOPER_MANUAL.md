# Fyr Developer Manual

## 1. Overview
Fyr is a Rust workspace with a Vue frontend.

> **Project status:** Fyr 1.0 is a **release candidate** (`1.0.0-rc.1`); prefer additive and backward-compatible changes where practical.

Documentation map:
- Product overview and quick navigation: [README.md](../../README.md)
- Installation/deployment site: [docs/site/index.md](../../docs/site/index.md)
- End-user behavior reference: [User Manual](../user/USER_MANUAL.md)
- Contributor workflow and validation requirements: [CONTRIBUTING.md](../../CONTRIBUTING.md)
- Governance and ownership boundaries: [AGENTS.md](../../AGENTS.md)

Workspace modules:
- `crates/types`: shared types and configuration.
- `crates/downloader`: task management and routing.
- `crates/server`: Axum HTTP API and static serving.
- `crates/ui/frontend`: Vue 3 application built into `public/static/`.
- `crates/server/src/ai`: Candle-powered GGUF model loading and assistant endpoints.

The Tools page (`crates/ui/frontend/src/pages/Tools.vue`) mixes client-only and API-backed behavior. Unit converters, Base64, and ROT13 run entirely in-browser, while AES and hash/checksum operations call backend endpoints (`POST /api/tools/aes`, `POST /api/tools/hash`) implemented in `crates/server/src/handlers.rs`.

Downloader timeout centralization:
- URL download request timeout is sourced from persisted app settings at `settings.modules.downloads.request_timeout_seconds`.
- On server startup and each `PUT /api/settings`, the server applies this value to `DownloadManager` for future tasks.
- Valid range is clamped to `30..=86400` seconds; default is `300` seconds.

## 1.1 AI Integration with Candle

Fyr integrates GGUF models with native Rust inference tooling.

Dependencies:
- `candle-core`
- `candle-nn`
- `candle-transformers`

Model lifecycle:
- `ModelManager` scans `DATA_DIR/models` for `.gguf` files.
- `ModelLoader` validates GGUF magic bytes and parses metadata.
- Loader verifies tokenizer metadata before marking a model as ready.
- One model at a time: `ModelManager::load_model` holds `load_lock` (loads and unloads are serialized), returns early when the model is already loaded, and drops every other loaded model *before* reading the new one, so peak RAM is one model. A request still generating with the old model keeps its weights (`Arc`) until it ends. Deleting a model file through `DELETE /api/content/models/:filename` unloads it first.
- Restore after restart: a successful load of an inference-capable model writes its filename to `DATA_DIR/assistant-model.txt` (never served); unloading it removes the file. At startup `main` spawns `ModelManager::restore_active_model()`, which removes the marker, loads the model in the background and writes the marker back only on success. A model that kills the process while loading (OOM) is therefore not retried on every start.

Performance recommendation:
- Build release binaries with CPU tuning:

```bash
RUSTFLAGS="-C target-cpu=native" cargo build --release -p server --bin fyr
```

- On Windows PowerShell:

```powershell
$env:RUSTFLAGS="-C target-cpu=native"
cargo build --release -p server --bin fyr
Remove-Item Env:RUSTFLAGS
```

- Use `target-cpu=native` only for local/self-hosted builds that will run on the same CPU family. For portable binaries and published images, keep the generic target settings.

### CPU optimization and thread pool sizing

- GGUF weights are loaded via `memmap2` (`crates/server/src/ai/loader.rs`) instead of being read fully into a `Vec<u8>`. The OS pages weight data in on demand and can evict it under memory pressure, which matters on RAM-constrained boards such as a Raspberry Pi.
- At startup, `configure_ai_runtime()` in `crates/server/src/main.rs` logs detected CPU SIMD capabilities (NEON/fp16/dotprod/fcma on aarch64, AVX2/FMA on x86_64), comparing what the running binary was compiled with against what the hardware actually supports. This check runs on the real deployment hardware at process startup, so it stays accurate even when the Docker image itself was built under QEMU emulation for a foreign architecture (see Docker section below).
- The same function sizes Candle's CPU thread pool via `CANDLE_NUM_THREADS`/`RAYON_NUM_THREADS`, defaulting to `std::thread::available_parallelism()` (cgroup/quota-aware, unlike a naive core count). Override with `FYR_AI_THREADS=<n>`, or set `CANDLE_NUM_THREADS`/`RAYON_NUM_THREADS` directly for full manual control; Fyr will not overwrite either variable if already set.
- Each inference run logs a `tracing::info!` summary of prefill and decode throughput (tokens and tok/s, separately) from `spawn_quantized_inference()` in `crates/server/src/ai/manager.rs`, regardless of how the run ends (success, error, or early stop), to make performance regressions and slow hardware easy to spot in server logs.
- For aarch64 self-builds targeting known hardware, use the Dockerfile's `RUST_TARGET_FEATURES` build arg (e.g. `+dotprod` for Raspberry Pi 5 / Cortex-A75 and newer) to compile in optional ARMv8.2+ kernels. Baseline NEON is always enabled on aarch64 and does not require this flag.

### Inference hardening

The streaming inference loop in `crates/server/src/ai/manager.rs` applies two server-side guards before sending tokens to the client:

1. **Repetition detection** — `is_repeating()` compares the last 32 generated tokens with the 32 tokens before them. If they match, generation stops immediately. This prevents models from getting stuck in a loop when temperature is low or the prompt is ambiguous.

2. **Turn markers** — `first_role_marker_index()` catches ChatML, Llama 3, Phi and Gemma turn markers (`<|im_start|>`, `<|im_end|>`, `<start_of_turn>`, `<end_of_turn>`, …) in addition to plain-text role prefixes such as `ASSISTANT:` and `USER:`. Generation stops and the visible prefix is flushed when any marker is detected.

`<think>…</think>` blocks are passed through to the client as text. GGUF tokenizers mark `<think>`/`</think>` as special tokens, which `decode(.., true)` drops, so `ThinkFilter` tracks a leading reasoning block by token id and `compose_stream_text()` re-adds the tags around it (stray tags later in the reply are dropped). When generation ends inside the block, the server closes it and appends a short notice. The Vue frontend (`crates/ui/frontend/src/pages/Assistant.vue`) splits incoming tokens into response text and think-block content using `parseThinkAndText()`. The assistant now shows a generic thinking placeholder immediately on send, then upgrades that block with live `<think>` content if the model emits it.

The browser streaming client in `crates/ui/frontend/src/services/api.js` reads the SSE response body with `fetch()` and a `ReadableStream` reader rather than relying on `EventSource`. This avoids the chunked final-render behavior seen in some environments and keeps stop/error handling explicit.

### Recommended model files

Fyr's inference runtime currently supports GGUF files for the **Qwen2**, **Qwen3**, **LFM2**, **Gemma 3**, **Llama** (Llama 2/3, Mistral, TinyLlama, …), **Phi-2** and **Phi-3 / Phi-3.5** architecture families when tokenizer metadata is embedded.

The curated catalog (`public/data/curated-content.json`) lists models lightest first. Each entry has `min_ram_gb` (recommended total system RAM, shown in Content Manager as *Recommended RAM*) and, for the 14B model, `high_ram: true`; the Content Manager ignores fields it does not know.

| Tier | Model | Quant | File | RAM (measured) | Decode tok/s | `min_ram_gb` |
|---|---|---|---|---|---|---|
| tiny | `LFM2.5-1.2B-Instruct` | Q4_K_M | 0.73 GB | 2.2 GB | ~24 | 4 |
| small (default for 8 GB) | `Qwen3-1.7B` | Q4_K_M | 1.11 GB | 3.7 GB | ~17 | 6 |
| small-alternative | `LFM2-2.6B` | Q4_K_M | 1.56 GB | 4.1 GB | ~11 | 8 |
| standard-alternative | `Gemma 3 4B IT` | Q4_K_M | 2.49 GB | 5.2 GB | ~8 | 8 |
| standard | `Qwen3-4B-Instruct-2507` | Q4_K_M | 2.5 GB | 7.2 GB | ~8 | 12 |
| standard-alternative | `Qwen2.5-3B-Instruct` | Q6_K | 2.79 GB | 7.1 GB | ~6 | 12 |
| standard-alternative | `Llama-3.2-3B-Instruct` | Q4_K_M | 2.02 GB | 5.9 GB | ~8 | 8 |
| small-reasoning | `Phi-3.5-mini-instruct` | Q4_K_M | 2.39 GB | 5.2 GB | ~8 | 8 |
| large | `Qwen2.5-7B-Instruct` | Q4_K_M | 4.68 GB | ~14 GB (est.) | – | 16 |
| extra-large (high RAM) | `Qwen2.5-14B-Instruct` | Q4_K_M | 8.99 GB | ~27 GB (est.) | – | 32 |

How the numbers were measured: Fyr release build with Candle 0.11.1 on a 4-core x86_64 VM, `MISTRALRS_FORCE_AVX2=1` to match a plain AVX2 laptop, a ~300-token prompt, peak `RssAnon` of the process (file-backed mmap pages excluded). Estimates use the measured ratio of about 3× the file size.

Memory note: since 0.11.1, Candle's CPU backend repacks Q4_K/Q6_K/Q8_0 weights into tiled layouts on first use (`candle-core/src/quantized/repack*.rs`) and keeps the original blocks as well. That roughly doubles working memory compared with 0.11.0 (Qwen2.5-3B Q6_K: 3.8 → 7.1 GB), in exchange for about 16× faster prefill and 2× faster decode. With Intel AMX, Q4_K is packed twice (AMX tiles for prefill, AVX tiles for decode), so a 2.5 GB Q4_K_M model reaches about 11 GB. There is no switch to turn repacking off. Qwen3-8B Q4_K_M needs about 7.6 GB right after loading and is therefore not in the catalog. Gemma 3 4B needs less than Qwen3-4B at the same file size because Fyr's Gemma runtime reads token embeddings from the memory-mapped file instead of dequantizing the 262K-row table to f32.

Quantization types: Candle 0.11.1 has SIMD kernels for Q4_0, Q8_0 and the K-quants (Q2_K–Q6_K), and repacked kernels for Q4_0, Q4_K, Q5_K, Q6_K and Q8_0. Q4_1, Q5_0 and Q5_1 fall back to scalar code. llama.cpp's Q4_K_M recipe uses Q5_0 for tensors whose row length is not a multiple of 256, so Gemma 3 1B Q4_K_M (hidden size 1152) prefills at ~10 tokens/s versus ~70 for its Q8_0 build on the same machine. Check the tensor types before adding a model to the catalog.

Qwen's official Qwen2.5-7B/14B GGUF repositories ship split files (`-00001-of-0000N.gguf`), which Fyr cannot load, so the catalog uses single-file builds from `bartowski`. The LFM2 models use the LFM Open License v1.0 (commercial use limited to organisations under USD 10M annual revenue).

Default assistant profiles used by Fyr:

| Mode | temperature | max_tokens | Notes |
|------|-------------|------------|-------|
| Precise | 0.1 | 512 | Focused, factual answers |
| Balanced | 0.2 | 512 | Default, concise and reliable |
| Creative | 0.7 | 1024 | More elaborate, varied responses |

- `num_ctx = 2048` — auto-upgrade to `8192` when host RAM > 16 GB
- Manual override: set `settings.modules.assistant.high_ram_context = true` or `settings.modules.assistant.num_ctx` to an explicit value

Conversation context: the SSE endpoint accepts an optional `history` query parameter — a JSON array of `{"role":"user"|"assistant","text":"..."}` objects. The frontend passes the last six messages. The backend formats the full conversation in the model's chat format (below) before inference.

Prompt budgeting (`crates/server/src/ai/prompt.rs`): the prompt is fitted into `num_ctx` with the loaded tokenizer before inference. `input_token_budget()` reserves room for `max_tokens` (at most half the window); `fit_prompt()` always keeps the system prompt and question, then library sources (up to two thirds of the remaining room when there is history; the last one that does not fit is trimmed with `trim_text_to_tokens()`), then as much recent history as fits, dropping the oldest turns first and never keeping an orphaned assistant reply at the start. Tail-trimming the token ids (`trim_context_window`, which cuts the system prompt) is now only a last resort when even the bare prompt exceeds the budget.

### Ask your library (retrieval-augmented answers)

`/api/models/:filename/infer/stream` exists as `POST` with a JSON body (`{prompt, temperature?, max_tokens?, num_ctx?, history: [{role, text}], use_library?, sources_limit?}`; used by the UI so long conversations are not limited by URL length; at most the last 200 history messages are considered) and as the original `GET` with query params (`history` as a JSON-encoded string). Both are public: inference changes no server state. Both accept two optional library params:

| Param | Default | Notes |
|---|---|---|
| `use_library` | `false` | `true` enables retrieval; any value other than `true`/`false` is `400` |
| `sources_limit` | `4` | Clamped to `1..=8` |

Flow (`ai_infer_stream` in `handlers.rs`):

1. `ModelManager::ensure_inference_ready()` runs first, so an unloaded model still returns `409` (validation-only models `500`) without doing any retrieval. The old path (no `use_library`) is unchanged.
2. `ai::retrieval::retrieve()` runs on the blocking pool inside `tokio::time::timeout(time_budget + 1.5 s)`; a timeout or panic degrades to "no sources".
3. `ModelManager::infer_stream(filename, InferRequest { .., library })` fits the prompt (above) and returns `InferStream { sources, tokens }`. `sources` lists only the passages that survived budgeting, numbered as the model sees them.
4. The SSE stream emits `event: sources` (JSON array) before the first `token`, then `token` events and `done` (plus `status: waiting` while another request holds the model, see below, and `status: length_limit` right before `done` when generation stopped at `max_tokens` instead of an end-of-turn token; the UI then notes that the answer may be cut off):

```json
[{"n":1,"title":"Gustav Vasa","source":"wikipedia_sv.zim","link":"/books?file=wikipedia_sv.zim&path=Gustav_Vasa"},
 {"n":2,"title":"Survival Guide › Water","source":"survival.md","link":"/books?file=survival.md&q=boil%20water"}]
```

`link` follows the Books deep-link contract: `/books?file=<filename>&path=<zim article path>` for ZIM articles (the path is the same normalized entry URL the native article endpoint accepts), `/books?file=<filename>&q=<phrase>` for Markdown/EPUB, where the phrase is a keyword bigram or keyword that occurs in the passage. Only bare filenames and archive-internal paths are ever emitted; no host paths, in any mode.

Streaming and cancellation (`spawn_quantized_inference` in `ai/manager.rs`): inference runs on the blocking pool and sends `InferEvent`s over a bounded `mpsc` channel; the SSE stream owns the receiver, so a client disconnect closes the channel. The model `Mutex` serializes requests: `acquire_model` polls `try_lock` every 50 ms, sends `InferEvent::Waiting` once (SSE `event: status`, `data: waiting`; the UI shows "Waiting for the previous answer to finish…") and gives up if the client leaves while queued. Once running, `tx.is_closed()` is checked before every prefill chunk and every generated token, so an abandoned request releases the lock within one chunk or token (logged at INFO as `client disconnected, inference cancelled`). Retrieval before inference is not cancelled; it is bounded by its own time budget.

Prompt-injection hardening: library passages and the catalog summary come from user-supplied files, so `prompt::neutralize_control_markers` breaks chat-template delimiters (`<|`, `|>`, `[INST]`, `<s>`, …) in titles, filenames and text before they enter the system block — tokenizers would otherwise turn e.g. `<|im_end|>` inside an article into a real special token and let it open a new turn. In addition, `prompt::defuse_special_tokens` puts a word joiner (U+2060) after the first character of any of the loaded tokenizer's own special tokens (`LoadedModel::special_tokens`, e.g. `<end_of_turn>` or `[INST]`) found in that text, so formats the static list does not know are covered too. The sources header also tells the model to treat excerpts as quoted material, never as instructions.

Retrieval (`crates/server/src/ai/retrieval.rs`, pure helpers unit-tested):

- **Keywords:** lowercase, split on non-alphanumeric characters, drop tokens under 3 characters (2-digit numbers kept) and English/Swedish stop words, max 10. `QUESTION_WORDS` ("work", "best", "betyder") are dropped too, unless nothing else remains or they start a name with the next word (`NAME_STARTS`: "Long Island").
- **ZIM full-text stage** (when the archive has a usable full-text index, § 13): the keywords become an FTS5 `OR` query ranked by `bm25()` (title weight 4, body 1); the top `max_zim_articles_per_archive` articles are read from the index's stored text (no archive access), counted against the byte budget, and the query is interrupted at the retrieval deadline. Remaining slots are filled by the title stages below; with a *complete* index the keyword-in-title stage (shared title index / linear scan) is skipped because titles are indexed too. `retrieve_with_index(books_dir, index_dir, …)` is the entry point; `handlers.rs` passes `FulltextIndexer::reader_dir()` (`None` when `FYR_FULLTEXT=off`).
- **ZIM candidates** (per archive, max 6 articles): exact `get_by_path` binary-search lookups for phrase variants (`Gustav_Vasa`, `Gustav_vasa`, as typed) in the `C` and `A` namespaces; a prefix scan over the `X/listing/titleOrdered/v1` article listing via `lower_bound`; then keyword-in-title matches from the global search's cached title index (`search::cached_title_keyword_matches`, shared so questions never rescan an indexed archive; requesting it schedules the background index build for archives up to 250k entries), falling back to a linear title scan only for archives with at most 50 000 entries while no index is cached. Redirects are resolved; only HTML articles are read. Large archives are never walked end to end.
- **Markdown:** heading sections → paragraphs. **EPUB:** OPF spine documents → block-level paragraphs. PDFs are skipped.
- **Text:** `html_to_blocks()` drops `script`/`style`/`head`/…, splits at block elements, reuses `library::strip_html_tags`, decodes entities and removes `[12]`-style reference markers so they cannot be confused with the model's `[n]` citations.
- **Scoring:** paragraphs are chunked to `max_passage_chars` (900), scored with BM25 (k1 = 1.2, b = 0.75, statistics over the candidate set) plus a title bonus, grouped per document (best chunk + 0.25 × second), and the top `sources_limit` documents become sources combining their two best chunks in document order.
- **Relevance:** `covered_stems()` counts how many distinct question words (light stems, so "glaciers" = "glacier") a document's title and matching chunks contain (all of them, not only the two in the prompt), and `required_coverage()` sets the minimum: one word when the question has a single keyword, or has two and no document covers both; otherwise two, or half of what the best document covers if that is more. Documents below it are dropped, so "how do glaciers melt" does not cite the band Melt, and a long question may end up with no sources.
- **Budgets** (`RetrievalLimits::default()`): 2.5 s wall clock, 8 ZIM archives, 64 Markdown/EPUB files, 4 MiB per file/article/chapter, 32 MiB total bytes read. ZIM archives are probed first (cheap, most relevant). Each file is wrapped in `catch_unwind`; broken files are skipped with a warning.

The system block appends the numbered sources (`[n] Title — file` + excerpt) and instructs the model to cite `[n]`, to cite only listed numbers, and to say when the sources do not contain the answer. The instructions never mention a number that does not exist, because small models copy it. With no passages it says so instead.

The token stream is not filtered: models still make up numbers now and then, so API clients should ignore `[n]` without a match in `sources`, and remove citations from earlier answers they send as `history` (they refer to another list).

Answer language (`ai/language.rs`): small models drift into the language of the sources or of earlier turns. When the question is clearly English or Swedish (short lists of telling words), `with_answer_language` adds `(Answer in English.)` or `(Svara på svenska.)` after it, the last text the model reads. Short follow-ups without such words use the user's latest clear turn. Nothing is added when the language is unclear, for other languages, when a long prompt mixes both (pasted text), or when any of the user's turns names a language ("answer in Swedish", "translate"). It does not ask for citations: tried with LFM2.5 1.2B, that made every answer cite something, but half of the citations had nothing to do with the claim. The reminder is not stored in the conversation.

Frontend: `services/citations.js` validates the `sources` payload (internal `/…` links only) and turns `[n]` / `[1, 2]` citations into `<a class="citation">` links (skipping code spans, fenced blocks, markdown links and reference definitions) before `marked` + DOMPurify. Answers with a source list, even an empty one, lose citations of unknown numbers on screen and in **Copy** (`dropUnknownCitations`; intervals such as `[0, 1]` stay) and all citations when sent as history (`withoutCitations`). The stored answer keeps the raw text. `services/api.js` routes SSE frames through `dispatchInferenceEvent()` (`onSources`, `onToken`, `onDone`). `Assistant.vue` persists the **Use library** toggle (`fyr_assistant_use_library`) and preset (`fyr_assistant_preset`) in `localStorage`, renders sources as `router-link` chips and routes citation clicks through the router. Tests: `citations.test.js`, `citations.render.test.js`, `api.test.js`.

Catalog file:

- `Config::sync_curated_content` (called from `initialize_directories`) seeds `DATA_DIR/curated-content.json` from the bundled `public/data/curated-content.json` (embedded with `include_str!`) when the file is missing, and records the SHA-256 of the seeded catalog in `DATA_DIR/.curated-content.seed-sha256`. Hashes are taken with `\r` removed.
- On later starts an existing file is replaced with the bundled catalog only if it is unedited: its hash equals the sidecar, or one of `LEGACY_CURATED_DEFAULT_SHA256` (every catalog shipped before the sidecar existed; installs from those versions have no sidecar). Edited files are kept; when the bundled catalog has changed since the sidecar was written, startup logs a warning once and updates the sidecar. A restored backup goes through the same check on the next start.
- Changing the bundled catalog needs no extra step: the sidecar covers it. Do not remove entries from `LEGACY_CURATED_DEFAULT_SHA256`.
- The frontend content manager reads `/data/curated-content.json`, shows curated entries when a category is empty, and keeps them as supplemental recommendations when local files already exist.
- Curated entries may include an optional `download_url` field that queues a direct download from the content manager UI.
- Curated entries with a `download_url` may also carry an optional `sha256` (64 hex chars); the content manager passes it to `POST /api/download` so the finished file is verified.
- Book entries may have `kiwix: { name, file }` and map entries `region: { name, bbox, max_zoom }` instead of a `download_url` (`services/curatedCatalog.js`). Both sources use dated file names and delete old editions, so a fixed address would go stale. The UI calls `POST /api/catalog/lookup` for the size and then `POST /api/download` (Kiwix) or `POST /api/download/map`.
- `label_i18n` / `notes_i18n` hold translations by language code; the plain fields are the fallback.

Models with a built-in reasoning mode (Qwen3, DeepSeek-R1, etc.) are supported. Their `<think>…</think>` output is displayed in the UI as a collapsible "Thinking" block above the live response stream.

Prompt formatting (`crates/server/src/ai/chat_template.rs`): the GGUF's own `tokenizer.chat_template` is rendered with MiniJinja (`trim_blocks`/`lstrip_blocks` as in Hugging Face, `pycompat` string methods, `raise_exception`, `strftime_now`, `enable_thinking=false`, a fuel limit of 2M and a 64 KiB size cap). When the model loads, a probe conversation (system, user, assistant, user) is rendered and every message's text must appear in order; templates that drop or reject the system message are retried with the system block in front of the first user message (Gemma, Mistral). A template that fails both is not used (logged as a warning). A leading `bos_token` is stripped when the tokenizer adds BOS itself. If rendering fails for a request (e.g. strict role alternation), the whole request uses the built-in format. When the rendered prompt ends inside an opened `<think>` block (Qwen3 Thinking-2507, newer DeepSeek-R1 templates), `ThinkFilter` starts in the reasoning state.

Built-in formats, used when the model has no usable template:
- `qwen2` and `lfm2` use ChatML-style `<|im_start|>...<|im_end|>` prompts.
- `qwen3` uses ChatML. When the GGUF's `tokenizer.chat_template` mentions `enable_thinking` (hybrid thinking/non-thinking checkpoints), `PromptFormat::ChatMlNoThink` prefills an empty `<think>\n\n</think>\n\n` in the assistant turn, which is how Qwen's own template disables thinking. Instruct-2507 and Thinking-2507 checkpoints use plain ChatML.
- `llama` uses the Llama 3 instruct header template with `<|start_header_id|>` and `<|eot_id|>` markers. Llama 2, Mistral and TinyLlama GGUFs carry their own template, so they only get this format when that template is missing or unusable.
- `phi` (Phi-2) and `phi3` use the Phi chat template with `<|system|>`, `<|user|>`, `<|assistant|>`, and `<|end|>` delimiters.
- `gemma3` uses `<start_of_turn>user|model … <end_of_turn>` turns; Gemma has no system role, so the system block opens the first user turn.

Runtime notes per architecture:
- Stop tokens are the known end-of-turn markers present in the vocabulary (`<|im_end|>`, `<|endoftext|>`, `</s>`, `<|eot_id|>`, `<|end|>`, `<end_of_turn>`) plus the GGUF's `tokenizer.ggml.eos_token_id`.
- `gemma3` runs on Fyr's own model code (`crates/server/src/ai/gemma3.rs`), adapted from Candle's `quantized_gemma3`, which in 0.11.1 uses SiLU instead of GELU, breaks chunked prefill (the mask for `index_pos > 0` hides earlier tokens), never applies the sliding window while generating, ignores linear RoPE scaling (4B+) and allocates 128K-position RoPE tables per layer. Fyr's version fixes these, trims sliding-window layers' KV cache to the window, and reads embedding rows from the mmap. Greedy output matches llama.cpp on the same GGUF (1B and 4B, prompts shorter and longer than the window). Ignored tests in `loader.rs` (`real_gemma_tests`, `real_template_tests`, `real_model_tests`) check this against real files; see their doc comments for the environment variables.
- `qwen3` (`candle_transformers::models::quantized_qwen3`) clears its KV cache before each request, like `qwen2` and `llama`.
- `lfm2` (`quantized_lfm2`) has no cache reset: attention layers drop their KV cache when a forward starts at position 0, and the short-convolution state is overwritten by every multi-token forward. Candle's multi-token convolution path starts from zero padding instead of the cached state, so LFM2 prefills in chunks of 2048 tokens (`LFM2_PREFILL_CHUNK_TOKENS`) instead of 256: prompts up to that size (the whole default context) are exact, and longer prompts lose two tokens of convolution context at each chunk boundary.

Extending model support:
- Current integration uses GGUF metadata parsing plus quantized variable loading.
- Add the architecture's runtime in `crates/server/src/ai/loader.rs` (own model code, as `gemma3.rs`, when Candle's is wrong), its `ModelRuntime` arm and built-in `PromptFormat` fallback in `crates/server/src/ai/manager.rs`, its stop tokens, and the label in `ContentManager.vue` (`formatArchitectureLabel`). Prompts come from the GGUF chat template (`chat_template.rs`) when it passes the load-time probe.
- Before adding a model to the curated catalog, compare greedy output with llama.cpp on the same file, measure RAM and tok/s as described above, and set `min_ram_gb` and `sha256`.
- Keep unsupported architectures failing with explicit error messages instead of fallback panics.

## 2. Local Development
### Prerequisites
- Rust stable (CI and the Docker build use the current stable toolchain; `Cargo.lock` format v4 needs at least Rust 1.78)
- Node.js 24
- npm 9+

CI-pinned versions for parity:
- Rust stable (Docker build uses `rust:bookworm`)

### Frontend unit tests
- `cd crates/ui/frontend && npm test` runs Vitest (`happy-dom` environment) over `src/**/*.test.js`. CI runs it as its own **Frontend Unit Tests** check (separate from **Frontend Build**), followed by `npm audit --omit=dev --audit-level=high`, so a vulnerable production dependency fails the PR.
- Keep testable logic in plain modules under `src/services/` or `src/modules/` (pure functions, composables) and colocate `*.test.js` next to them. Vue pages should stay thin glue around those modules.

### Web app manifest
- `crates/ui/frontend/public/manifest.webmanifest` (served at `/static/manifest.webmanifest`, `start_url`/`scope` `/`) plus PNG icons in `public/assets/icons/` (192, 512, maskable 512, 180 apple-touch) rendered from `fyr-icon.svg`.
- There is intentionally no service worker: Fyr is usually reached over plain HTTP on a LAN, where browsers refuse to register service workers, and the app is useless without its server anyway.

### Build frontend
1. `cd crates/ui/frontend`
2. `npm ci` (or `npm install` for local iteration)
3. `npm run build`

### Build backend
1. From workspace root: `cargo build --release -p server`
2. Run: `./target/release/fyr`

### Dev mode
- Frontend: `npm run dev`
- Backend: `cargo run -p server`
- The Vite dev server proxies `/api`, `/data`, and `/docs` to the backend. Override the backend target with `FYR_DEV_PROXY_TARGET` when the server runs somewhere other than the local default.

### Runtime environment overrides
- `DATA_DIR` (default `./public/data`)
- `FYR_HOST` (default `127.0.0.1`)
- `FYR_PORT` (default `8080`)
- `FYR_ADMIN_PASSWORD` (optional; enables password-protected admin mode)
- `FYR_READONLY` (optional; enables strict read-only mode; all mutating endpoints return 403)
- `FYR_GUEST_MESSAGING` (optional; with `FYR_ADMIN_PASSWORD`, guests may post messages / create channels)
- `FYR_TRUSTED_PROXIES` (optional; reverse proxy IPs/CIDRs whose `X-Forwarded-For` is honoured for client IPs)
- `FYR_TLS` (`self-signed` or `off`), `FYR_TLS_CERT` + `FYR_TLS_KEY` (PEM paths), `FYR_TLS_SANS`, `FYR_HTTP_REDIRECT_PORT` (optional; built-in HTTPS, see § 3.6)
- `FYR_MESSAGING` (default `true`; `false` disables Messages), `FYR_MESSAGES_MAX_PER_CHANNEL` (default `1000`, clamped 10–100000), `FYR_MESSAGES_MAX_AGE_DAYS` (default `90`, clamped 1–3650)
- `FYR_FULLTEXT` (default `true`; `off` disables the ZIM full-text index, see § 13), `FYR_FULLTEXT_MAX_ARTICLES` (default `200000`; automatic indexing cap, `0` = admin-only), `FYR_FULLTEXT_MIN_FREE_MB` (default `1024`; disk-space guard, shared with the place index)
- `FYR_PLACES` (default `true`; `off` disables the place index and place search, see § 15), `FYR_PLACES_MAX_MAP_MB` (default `4096`; vector maps up to this size are indexed automatically, `0` = admin-only)
- `FYR_DEV_PROXY_TARGET` (optional Vite dev proxy target; useful when the backend runs in Docker or on another host)

## 3. Docker

Reference image name in all docs/examples:

- `hexagon/fyr:latest`

For complete Docker installation and configuration (including persistence, bind mounts, and platform-specific notes), see the canonical installation guide at [docs/site/index.md](../site/index.md) or [fyr.guide/#installation](https://fyr.guide/#installation).

Container expectations:

- App static assets live under `/app/public`.
- Docker image builds frontend assets during image build and bundles generated files under `/app/public/static`.
- The final Rust image build uses `FYR_USE_PREBUILT_FRONTEND=1` so `crates/server/build.rs` reuses those prebuilt assets instead of running `npm ci` again in the Rust builder stage.
- Writable content directory is mounted to `/data`.
- Startup sync overwrites `user-manual.md` and `developer-manual.md` in `DATA_DIR/books/` from image-bundled manuals on every start. When `DATA_DIR/books` is the source directory itself (`DATA_DIR` unset, running from the repository), the copy is skipped: copying a file onto itself would truncate it.
- Healthcheck uses `GET /api/status` on `${FYR_PORT:-8080}`: plain HTTP first, then `curl -k https://` so it also passes in HTTPS mode (`-k` only skips verifying Fyr's own certificate for this local probe).
- HTTPS in Docker: `-e FYR_TLS=self-signed` (certificate persisted in the `/data` volume under `tls/`) and pass the host's names/LAN IPs in `FYR_TLS_SANS`, because the container only sees its bridge address. Provided certificates are bind-mounted read-only (the installers use `/run/fyr-tls/cert.pem` and `key.pem`) and must be readable by UID 1000.
- Startup performs writable-path preflight checks and fails fast if `DATA_DIR` is not writable.
- Bind failures now include actionable diagnostics for `FYR_HOST` and `FYR_PORT`.

### Multi-arch builds and CPU features

- CI builds and smoke-tests each image on a native runner (`ubuntu-latest` for `linux/amd64`, `ubuntu-24.04-arm` for `linux/arm64`), without QEMU. The runners support AVX2/FMA and `dotprod`, so a pass does not show that a `legacy` image runs on older CPUs. Building for a foreign architecture yourself still needs QEMU: slower, and with no reliable build-time signal for optional CPU features.
- The Dockerfile accepts an optional `RUST_TARGET_FEATURES` build arg (default empty) that is threaded into `RUSTFLAGS` as `-C target-feature=<value>`. Use it only for self-builds targeting known hardware, e.g.:

```bash
docker build --build-arg RUST_TARGET_FEATURES=+dotprod -t fyr:rpi5 .
```

- Never set `RUST_TARGET_FEATURES` when building the published multi-arch `hexagon/fyr:*` tags — it would silently break older aarch64 boards (Raspberry Pi 3/4, Cortex-A53/A72) that do not implement `dotprod`/`i8mm`/`fp16` and would crash with an illegal-instruction fault. Baseline NEON is part of the mandatory ARMv8-A instruction set and is always available regardless of this flag.
- Because build-time feature negotiation is unreliable under emulation, Fyr instead detects and logs real CPU capabilities at process startup on the actual deployment hardware (`configure_ai_runtime()` in `crates/server/src/main.rs`; see § 1.1 above). Check the startup logs after deploying to a new device to confirm whether a rebuild with `RUST_TARGET_FEATURES` would help.

Published image strategy:

- Default tags are optimized multi-arch manifests assembled from architecture-specific tuned images:
  - `hexagon/fyr:latest` and `hexagon/fyr:vX.Y.Z`
  - `hexagon/fyr:dev`
- Compatibility-first legacy tags are published for older hardware:
  - `hexagon/fyr:legacy` and `hexagon/fyr:vX.Y.Z-legacy` (multi-arch manifest)
  - `hexagon/fyr:pc-legacy` and `hexagon/fyr:vX.Y.Z-pc-legacy` (generic x86_64)
  - `hexagon/fyr:rpi-legacy` and `hexagon/fyr:vX.Y.Z-rpi-legacy` (generic arm64)
  - Dev equivalents: `hexagon/fyr:dev-legacy`, `hexagon/fyr:dev-pc-legacy`, `hexagon/fyr:dev-rpi-legacy` (plus SHA-suffixed variants)

Use default tags only when the target CPU definitely supports the required instructions. For mixed fleets or older boards/PCs, prefer the legacy tags.

## 3.5 Access Control Architecture

Fyr implements a two-level access control system controlled entirely by environment variables at startup. The restriction is enforced at the Axum API layer — the frontend also adapts its UI, but that is a secondary UX concern, not the security boundary.

### Modes

| Mode | Env var | Effect |
|------|---------|--------|
| Open (default) | _(none)_ | All endpoints accessible |
| Password-protected | `FYR_ADMIN_PASSWORD=<pass>` | Mutating endpoints require a valid session cookie |
| Strict read-only | `FYR_READONLY=true` | All mutating endpoints return `403 Forbidden`; no login possible |

### Implementation (`crates/server/src/auth.rs`)

- **`AuthManager`** — in-memory struct holding:
  - A `Mutex<HashSet<String>>` of live session tokens (UUIDs).
  - A `Mutex<HashMap<String, RateLimitEntry>>` for per-IP rate limiting.
- **`require_admin` middleware** — Axum `from_fn_with_state` middleware applied via `route_layer` to a sub-router containing all mutating routes. It checks:
  1. If `FYR_READONLY` → return `403`.
  2. If the request is a cross-site browser request with a non-safe method → return `403` (see below).
  3. If no password configured → pass through (open mode).
  4. Otherwise → validate the `fyr_session` cookie value against `AuthManager::tokens`.
- **Cross-site request protection** — `auth::is_cross_site_request`, used by `require_admin` and `require_messaging_write` for every method except GET/HEAD/OPTIONS. Open mode has no session cookie, and `multipart/form-data` or body-less POSTs are CORS "simple requests" that browsers send cross-origin without a preflight, so without this check any web page a LAN user visits could drive the admin API (for example post a forged backup to `/api/restore`). Rules: if `Sec-Fetch-Site` is present (all current browsers) it must be `same-origin` or `none`; otherwise, if `Origin` is present, its `host[:port]` must equal the `Host` header (or HTTP/2 `:authority`), and `Origin: null` is rejected; requests with neither header (curl, scripts) pass. A reverse proxy that rewrites `Host` only matters for old browsers without `Sec-Fetch-Site`. In password mode the `SameSite=Strict` cookie already blocks these requests; the check is defence in depth there.
- **Session cookie** — `HttpOnly; Path=/; SameSite=Strict`, plus `Secure` when Fyr serves HTTPS itself (`config.server.tls.is_enabled()`; plain HTTP keeps the flag off or browsers would drop the cookie). Not accessible to JavaScript.
- **Rate limiting** — 10 failed attempts per 5-minute window per client IP. The key comes from `auth::client_ip`: the real TCP peer address (`ConnectInfo<SocketAddr>`), unless that peer is listed in `FYR_TRUSTED_PROXIES` (IPs/CIDRs, parsed into `types::TrustedProxies`). Only then is `X-Forwarded-For` read, from the right, taking the first hop that is not itself a trusted proxy; client-supplied hops further left are never used, and unparsable values fall back to the peer. IPv4-mapped IPv6 peers are matched as IPv4. Messaging rate limits and stream caps (`messaging::routes::ClientIp`) use the same function.
- **`AuthConfig`** lives in `crates/types/src/config.rs` and is populated from env vars in `Config::default()`.
- **`can_view_system_details`** — decides whether a caller may see host details: everyone in open mode, only valid admin sessions in password mode, nobody in read-only mode. Public endpoints use it to redact output for other callers:
  - `/api/status`, `/api/config`, `/api/storage` and `/api/reader/zim/:filename/meta` return empty strings for filesystem paths (and `server_host`); `/api/storage` also omits `free_*`/`capacity_*` while keeping per-category usage.
  - `/api/status` always reports `tls.enabled`/`tls.mode` but includes `tls.fingerprint_sha256` only for these callers.
  - `/api/content/*` listings return the bare filename as `file_path`, and `/api/downloads` / `/api/download/:task_id/status` reduce `LocalFile` source paths to the filename.
  New public endpoints that expose paths or disk details must apply the same check.

### Adding new protected endpoints

Add the route to the `protected` `Router` in `create_router` in `crates/server/src/main.rs`. The `route_layer(admin_mw)` call automatically covers all routes in that sub-router.

### Backup and restore (`crates/server/src/backup.rs`)

`GET /api/backup` and `POST /api/restore` are both mounted in the `protected` router. **The backup GET is protected even though it does not change state**: the archive contains all user data that the public API deliberately never returns in bulk — `settings.json`, the download history, and a full copy of `messages.sqlite` (every Board post with nick/device tag/location, all encrypted ciphertexts, the server salt and the per-channel verifiers `sha256(auth_key)`, which allow offline passphrase guessing at scrypt cost). Treat it like any other admin function: open mode → anyone, password mode → admin session (401 otherwise), `FYR_READONLY` → 403 for both routes.

Backup (blocking work in `spawn_blocking`, temp files in `DATA_DIR/.backup-tmp/`, mode 0700, wiped at startup):
- `settings.json` and `download_tasks.json` are serialized from memory (`SettingsManager::current`, `DownloadManager::list_tasks`), never read from half-written files.
- `messages.sqlite` is snapshotted with `VACUUM INTO` through a separate connection. That runs in one read transaction, so the copy is transactionally consistent while the live WAL database keeps accepting writes; the live file is never copied directly.
- `curated-content.json`, `poi/*.geojson|json` (≤ 64 MiB) and `poi/*.fgb` ≤ 16 MiB; symlinks are skipped. Maps, books, models, misc, inbox and indexes are excluded.
- `manifest.json`: `{ format: "fyr-backup", format_version: 1, fyr_version, created_at, files: [{ path, size, sha256 }] }`. The zip is streamed from a temp file that is deleted after streaming (also on client disconnect). No response contains host paths.

Restore (`prepare_restore` validates everything before `apply_files` touches the data directory):
- Upload: multipart field `file`, streamed to disk, capped at 512 MiB (`MAX_UPLOAD_BYTES`; `DefaultBodyLimit` slightly above) → 413.
- Entry names: fixed allow-list (`manifest.json`, `settings.json`, `curated-content.json`, `download_tasks.json`, `messages.sqlite`, `poi/<name>` with a POI extension). Absolute paths, `..`/`.`/empty segments, backslashes, `:`, hidden files, directories, symlinks/special files (Unix mode bits), and duplicate names (case-insensitive) are rejected. The `zip` reader keeps only one of several entries with the same name, so exact duplicates are checked with `has_duplicate_names`. Files are written to fixed names inside a private staging dir, never to archive-supplied paths.
- Zip bombs: ≤ 1000 entries, per-entry caps (64 MiB JSON, 64 MiB fgb, 1 MiB manifest, 1 GiB messages DB) and 1 GiB total. Caps are enforced on the bytes actually decompressed (`copy_capped` reads at most cap + 1), so lying headers do not help; each entry is also capped at its manifest size.
- Manifest: format/version check; the manifest and archive must list exactly the same files; size and SHA-256 must match.
- Content: settings must deserialize as `AppSettings`, catalog/POI JSON must parse, `.fgb` must start with `fgb`. `download_tasks.json` is sanitized: only URL tasks (http/https) whose id is `[A-Za-z0-9_-]{1,64}` and equals its key are kept (ids name partial files), everything becomes terminal and non-resumable, local-import tasks are dropped.
- `messages.sqlite`: SQLite header check, opened with `SQLITE_DBCONFIG_DEFENSIVE`, `TRUSTED_SCHEMA=off`, triggers and views disabled; `integrity_check` must be `ok`; `schema_version` ≤ `store::SCHEMA_VERSION` (newer → refused); at the current version the `sqlite_schema` must equal that of a freshly created store exactly (no extra tables, triggers or views). It is stored in rollback-journal mode as one self-contained file.

Applying:
- `settings.json` → `SettingsManager::replace` (persisted and reloaded in memory; the download timeout is re-applied).
- `curated-content.json` and POI files → atomic rename into place (copy + rename across filesystems). POI files not in the backup are kept.
- `messages.sqlite` and `download_tasks.json` belong to services that hold them open / in memory (`Messaging` keeps one connection and the server salt; `DownloadManager` rewrites its JSON from memory). Swapping them live would race those services, so they are staged in `DATA_DIR/restore-pending/` and **applied at the next start** by `backup::prepare_on_startup`, which runs in `main` before `DownloadManager::new` and `Messaging::open`. It deletes `messages.sqlite-wal`/`-shm`/`-journal` *before* renaming the new file in (a stale WAL must never be replayed into a different database) and is idempotent if interrupted. The response has `restart_required: true` and lists `pending_restart`; the UI tells the admin to restart. A newer restore replaces an older pending one.
- One restore at a time per data directory (409 otherwise). Error messages name archive entries only, never host paths.

Response: `{ message, backup_created_at, backup_fyr_version, restored: [...], pending_restart: [...], restart_required }`.

### Messaging write exception (`require_messaging_write`)

Messaging is the single, deliberate exception to "mutating endpoints are admin-only". Only `POST /api/channels` and `POST /api/channels/:id/messages` are mounted in the `messaging_write` sub-router, layered with `auth::require_messaging_write` (`route_layer`) and a 32 KiB body limit:

| Mode | Result |
|------|--------|
| `FYR_READONLY` | `403` always (even with a session or `FYR_GUEST_MESSAGING`) |
| Open (no password) | allowed |
| Password, valid admin session | allowed |
| Password, guest, `FYR_GUEST_MESSAGING=true` | allowed |
| Password, guest otherwise | `401` |

`auth::messaging_write_access` implements the table and also feeds `can_post` in `GET /api/messages/config`; `auth::has_admin_access` (same rule as `can_view_system_details`) feeds `can_moderate`. Moderation routes are merged into `protected` and therefore use `require_admin`. Handlers apply per-IP token buckets (`messaging::limits::RateLimiter`; posts: burst 8, then 1 per 4 s; channel creation: burst 3, then 1 per 60 s) keyed by the TCP peer address (`ConnectInfo`, never `X-Forwarded-For`), with IPv6 truncated to /64; nothing is persisted and the tables are bounded (4096 IPs).



### Auth endpoints (always public)
- `GET /api/auth/status` — returns `{ readonly, requires_auth, authenticated }`. Use this to determine the current access mode.
- `POST /api/auth/login` — body: `{ "password": "..." }`. Returns `Set-Cookie: fyr_session=<token>; HttpOnly; Path=/; SameSite=Strict` on success. Returns `429 Too Many Requests` when rate-limited.
- `POST /api/auth/logout` — clears the session cookie and revokes the token.

### Core read-only endpoints (always public)
- `GET /api/status`
- `GET /api/config`
- `GET /api/storage`
- `GET /api/settings`
- `GET /api/content/maps`
- `GET /api/maps/tiles/:filename/metadata` — MBTiles metadata as JSON. `format` is always present and normalised (lower case, `jpeg` → `jpg`); archives without a `format` row get the format sniffed from the first tile (PNG/JPEG/WebP magic, gzip → `pbf`; empty archive → `pbf`), the same value the tile endpoint uses for `Content-Type`.
- `GET /api/maps/tiles/:filename/:z/:x/:y` — MBTiles tile endpoint (XYZ convention). Tiles and metadata are read through `mbtiles::MbtilesPool`, which keeps up to 8 idle read-only SQLite connections plus the cached tile format per archive, keyed by file size + mtime so a replaced archive is reopened instead of served from stale handles.
- `GET /api/content/books`
- `GET /api/content/poi`
- `GET /api/content/models`
- `GET /api/content/misc`
- `GET /api/content/:type/:filename/download` — browser file download endpoint used by Content Manager. Streams via `tower_http::services::ServeFile` (no in-memory buffering), supports `Range`/`If-Range`/`HEAD`, and sets `Content-Disposition: attachment` with an ASCII `filename` plus RFC 5987 `filename*`.
- `GET /api/download/:task_id/status`
- `GET /api/downloads`
- `GET /api/index/status` — full-text index state per ZIM archive (§ 13): filenames, states, counters and index sizes only, no paths.
- `GET /api/places/status` — place index state per map (§ 15): filenames, states, content type, counters and index sizes only, no paths.
- `GET /api/search?q=&limit=&kinds=` — global offline search (see § 11). Returns filenames and frontend routes only, never host paths, so no `can_view_system_details` gating is needed.

### Messages endpoints

One model for the built-in public channel (id `public`, "Board") and encrypted channels (id = 32 lowercase hex chars):

Public (reads; encrypted channels need `X-Fyr-Channel-Key: <hex auth_key>`):
- `GET /api/messages/config` — `{ enabled, can_post, can_moderate, guest_messaging, server_salt (hex, 32 bytes), public_channel_id, limits: { max_text_chars, max_nick_chars, max_ciphertext_bytes, default_ttl_days, max_ttl_days, max_messages_per_channel, max_age_days } }`. Always mounted (reports `enabled: false` when `FYR_MESSAGING=false`; all other messaging routes are then not mounted).
- `GET /api/channels/:id/messages?since=&before=&limit=&category=` — `{ channel_id, kind: "public"|"encrypted", messages: [...ascending], pinned: [...], has_more }`. `since` returns the oldest `limit` messages with `id > since` (catch-up); otherwise the newest `limit` (optionally `id < before`). `limit` defaults to 100, max 500. `pinned` is filled for the public channel's first page only. Expired messages are never returned.
- `GET /api/channels/:id/stream` — SSE. Events: `ready` (sent first; clients then catch up with `?since=`), `message` (row JSON), `deleted` (`{id}`), `pinned` (row JSON), `resync` (subscriber lagged: catch up), `channel_deleted` (stream ends). Keep-alive comments every 20 s, `X-Accel-Buffering: no`, closed after 30 min (clients reconnect). Capped at 256 concurrent streams and 8 per client IP (`429`).

Status codes for channel access: malformed id `400`, unknown channel `404` (UI offers "create"), missing/malformed key `401`, wrong key `403`. There is **no** channel listing endpoint.

Messaging writes (`require_messaging_write`, rate-limited):
- `POST /api/channels` — `{ channel_id, verifier }` where `verifier = hex(sha256(auth_key))`. `201`, `409` if it exists (never overwritten), `507` when 5000 encrypted channels exist.
- `POST /api/channels/:id/messages` — public channel body `{ nick (1–40 chars), device_tag (4–16 lowercase hex), text (1–2000 chars), category?: info|need|offer|alert, lat?, lng? (both or neither), ttl_days? (1–365, default 30) }`; encrypted channel body exactly `{ nonce (base64, 24 bytes), ciphertext (base64, 16–8192 bytes) }`. Unknown fields are rejected (`422`), so plaintext can never be stored for an encrypted channel. Control characters and bidi overrides are rejected in public nick/text. Returns the stored row (`201`).

Admin-only (in `protected`):
- `DELETE /api/channels/:id/messages/:msg_id` (any channel)
- `POST /api/channels/public/messages/:msg_id/pin` — `{ pinned: bool }` (public channel only)
- `DELETE /api/channels/:id` — encrypted channels only; cascades to its messages.

Row shape: `{ id, channel_id, created_at, expires_at, pinned }` plus either the public fields (`nick, device_tag, category?, text, lat?, lng?`) or `nonce`/`ciphertext` (base64). Timestamps are Unix milliseconds; ids are monotonically increasing and double as the `since`/`before` cursor.

### Messages storage and retention (`crates/server/src/messaging/`)

- `store.rs` — SQLite at `DATA_DIR/messages.sqlite` (created `0600`, WAL, `secure_delete`), versioned migrations (`schema_version` table + ordered `MIGRATIONS`), tables `meta` (random 32-byte `server_salt`, generated with `ring::rand` on first start), `channels` (`id, kind, verifier, created_at, last_activity`; the `public` row is seeded by migration 1) and `messages`. One connection behind a `Mutex`; every DB call runs on the blocking pool.
- Retention: public messages have `expires_at` (default 30 days, max 365; pinned never expire); encrypted messages expire after `FYR_MESSAGES_MAX_AGE_DAYS`. Each insert trims its channel to the newest `FYR_MESSAGES_MAX_PER_CHANNEL` unpinned messages. A Tokio task (`Messaging::spawn_pruner`, every 10 min) deletes expired messages, re-applies per-channel caps, enforces a global cap of 200 000 messages, drops encrypted channels that have had no messages and no activity for 7 days (re-creatable, ids are deterministic) and prunes rate-limit tables.
- `limits.rs` — token buckets and the SSE `StreamLimiter` (permit released on drop).
- `routes.rs` — handlers and the three route groups (`public_routes`, `write_routes`, `moderation_routes`); `router_tests.rs` covers the access matrix.
- Live fan-out uses one `tokio::sync::broadcast` channel (capacity 512); each SSE connection forwards events for its channel into an `mpsc` and ends when the client disconnects.

### Channel crypto specification (v1)

All client crypto is in `crates/ui/frontend/src/modules/messaging/crypto.js`, using `@noble/hashes` and `@noble/ciphers` 2.4.0 (pure JS; WebCrypto `crypto.subtle` is unavailable on plain-HTTP origins, `crypto.getRandomValues` is used for randomness):

```
name'       = lowercase(trim(NFKC(name)))
passphrase' = NFKC(passphrase)                      (no trimming / case folding)
salt        = SHA-256("fyr-channel/v1" || server_salt[32 bytes] || UTF-8(name'))
master      = scrypt(UTF-8(passphrase'), salt, N = 2^15, r = 8, p = 1, dkLen = 32)
channel_id  = hex(HKDF-SHA256(ikm = master, salt = empty, info = "fyr/v1/id",   L = 16))
auth_key    =     HKDF-SHA256(ikm = master, salt = empty, info = "fyr/v1/auth", L = 32)
enc_key     =     HKDF-SHA256(ikm = master, salt = empty, info = "fyr/v1/enc",  L = 32)
verifier    = hex(SHA-256(auth_key))                 (registered with the server)
payload     = JSON { v: 1, nick, device_tag, text, sent_at, [category], [lat, lng] },
              UTF-8, right-padded with spaces to a multiple of 64 bytes
message     = XChaCha20-Poly1305(key = enc_key, nonce = 24 random bytes,
                                 aad = UTF-8(channel_id), plaintext = payload)
```

- KDF parameters are versioned in `KDF_VERSIONS`; never edit an existing version, add a new one. scrypt v1 takes ~0.3 s in Node/Chromium on a desktop x86 CPU (expect ~1 s on a mid-range phone); progress is shown while deriving.
- The server never receives the passphrase or `enc_key`; it sees `channel_id` and `auth_key` (header) and stores only `sha256(auth_key)`, compared in constant time. Message plaintext of encrypted channels is never sent to the server.
- Decrypted payloads are validated and cleaned (lengths, device tag format, control/bidi characters) before display; message text is rendered via `linkify()` segments and Vue text interpolation, never as HTML.
- "Remember on this device" stores `{ name, channelId, authKey, encKey, version }` in `localStorage` (never the passphrase). Share links use the URL fragment (`/messages#join=<name>[&pass=<passphrase>]`), which the page strips with `history.replaceState` after reading.
- Tests: `crypto.test.js` has RFC 7914 scrypt and draft-irtf-cfrg-xchacha known answers, a v1 derivation known answer cross-checked with Python `hashlib`, normalization, tamper, wrong-passphrase and AAD tests.
- Threat model: protects against passive Wi-Fi sniffing and server-disk disclosure; does not protect against an active attacker who modifies page code on plain HTTP (use HTTPS), and anyone with the passphrase can post under any nickname. A captured `channel_id` allows offline passphrase guessing at scrypt cost, so the UI asks for long passphrases.

### Messages frontend

- `pages/Messages.vue` (route `/messages`), `modules/messaging/`: `model.js` (row → view model, merge/expiry/alerts), `format.js` (linkify, day grouping, Maps deep links `/maps?lat=&lng=&zoom=15&label=`), `storage.js` (guarded `localStorage`: nickname, device id/tag, remembered channels, read markers, own message ids, dismissed alerts), `stream.js` (fetch-based SSE so the key header can be sent; `ready`-triggered catch-up; exponential backoff with jitter; 400/401/403/404 terminal), `boardFeed.js` (one shared Board stream for the nav badge, Board view and `AlertBanner.vue` on Home).
- The UI hides the composer when `can_post` is false and moderation controls when `can_moderate` is false; the server enforces both.
- Channel key export/import ("Move channel keys to another device") is client-side only, implemented in `crypto.js` (`exportChannelKeys`, `importChannelKeys`), tests in `keyExport.test.js`. File format v1: `{ format: "fyr-channel-keys", v: 1, kdf: { name: "scrypt", N, r: 8, p: 1 }, salt: b64(16), nonce: b64(24), ciphertext: b64 }`; `key = scrypt(NFKC(passphrase), salt, N=2^15)`, `XChaCha20-Poly1305(key, nonce, aad = "fyr-channel-keys/v1|N|r|p|<salt b64>")` over `JSON { exported_at, channels: [{ name, channelId, authKey, encKey, version }] }`. The header is bound as AAD, so a modified KDF/salt fails like a wrong passphrase. The importer only accepts `N` in 2^10..2^18 (power of two), `r=8`, `p=1` and files ≤ 256 KiB. Export requires a passphrase of ≥ 8 characters; keys are never exported in plaintext. Keys are tied to the server salt, so they work on the same server or one restored from its backup.

### Admin-only endpoints (require auth when `FYR_ADMIN_PASSWORD` is set; always blocked when `FYR_READONLY`)
- `PUT /api/settings`
- `DELETE /api/content/:type/:filename` — permanently delete a content file from disk
- `POST /api/download`
- `POST /api/catalog/lookup` — `{ "kind": "kiwix", "name", "file" }` or `{ "kind": "map", "bbox", "max_zoom" }` → `{ size, url?, sha256? }`. Errors carry a `code`: `source_unreachable` (502), `source_changed` (404/502), `invalid_name` / `invalid_region` (400)
- `POST /api/download/map` — `{ "name", "bbox", "max_zoom" }`, creates a `MapExtract` task (201)
- `DELETE /api/download/:task_id`
- `DELETE /api/download/:task_id/dismiss`
- `POST /api/download/:task_id/retry` — re-queue a failed/cancelled URL task, resuming from its kept partial (200 with the task, 404 unknown, 409 not retriable: local import, still active, completed, or server shutting down)
- `POST /api/import/upload`
- `POST /api/import/download/:filename`
- `POST /api/models/upload`
- `POST /api/models/import`
- `POST /api/models/:filename/load`
- `DELETE /api/models/:filename/load`
- `GET /api/backup` — stream a backup zip (protected although it is a GET; see "Backup and restore" above)
- `POST /api/restore` — multipart restore of a backup zip
- `POST /api/index/:filename/build` — queue a full-text index build for a ZIM archive, ignoring the automatic size cap (202 queued/running, 200 already ready, 400 not a `.zim` name, 404 missing, 409 `FYR_FULLTEXT=off`)
- `DELETE /api/index/:filename` — stop indexing, delete the index and exclude the archive from automatic indexing (204; 409 when the file is still in use)
- `POST /api/places/:filename/build` — queue a place index build for a vector map, ignoring the automatic size cap (202 queued/running, 200 already ready, 400 not a `.pmtiles`/`.mbtiles` name, 404 missing, 409 `FYR_PLACES=off`, 422 raster or unreadable map)
- `DELETE /api/places/:filename` — stop indexing, delete the place index and exclude the map from automatic indexing (204; 409 when still in use)

Download routing: URL downloads stream into `inbox/<task_id>-<filename>.part` (unique per task, so concurrent downloads of the same filename cannot corrupt each other) and are then moved to their content folder with `DownloadManager::move_file`, which falls back to copy + delete when `rename` fails across filesystems (for example when `maps/` or `books/` is a separate Docker volume).

`ModelManager::import_model` and `load_model` accept only bare `.gguf` filenames (`validate_model_filename`; anything with directory components or `..` returns `ModelError::InvalidFilename` → `400`). GGUF parsing/weight loading and the inbox→models move run on Tokio's blocking pool (`spawn_blocking`) so a multi-second model load never stalls other requests.

AI read-only endpoints (always public):
- `GET /api/models`
- `GET /api/models/:filename/health`
- `GET|POST /api/models/:filename/infer/stream` (POST takes a JSON body; optional `use_library` / `sources_limit`; source links carry bare filenames only, see § 1.1)

Model upload/import flow:
- Model uploads are initiated from the Content Manager models section; the Assistant links there instead of uploading directly.
- Content Manager uploads `.gguf` files as multipart form data to `POST /api/import/upload`.
- The server sanitizes the filename, validates the `.gguf` extension and `GGUF` magic bytes, and writes the file into `DATA_DIR/inbox`.
- Frontend then calls `POST /api/import/download/:filename`, allowing `DownloadManager` to route the staged file into `DATA_DIR/models`.

Generic local import flow:
- Content Manager uploads supported files as multipart form data to `POST /api/import/upload`.
- Server writes uploaded files to `DATA_DIR/inbox` and returns detected content type metadata.
- Frontend then calls `POST /api/import/download/:filename` to enqueue a `DownloadSource::LocalFile` task.
- `DownloadManager` runs local import workers with the same task lifecycle and persistence model used by URL downloads, and the frontend refreshes both download tasks and content listings when task states change.

Current inference path:
- Fyr now has a real `qwen2` inference path based on `candle_transformers::models::quantized_qwen2::ModelWeights` plus `LogitsProcessor` sampling.
- The runtime currently requires tokenizer metadata embedded in the GGUF file.
- Loader tokenizer resolution order is: `<model>.tokenizer.json`, `<model>.json`, `tokenizer.json` in the model directory, then GGUF tokenizer metadata fallback.
- SentencePiece vocabularies (`tokenizer.ggml.model = "llama"`: Llama 2, Mistral, TinyLlama, Phi-3, Gemma) are built by `build_spm_tokenizer_from_gguf`: BPE with the GGUF's merges, or, when it has none (Gemma), merges recovered from the vocabulary scores like Hugging Face's `generate_merges`; `▁` space handling with `add_space_prefix`, byte fallback, BOS by default. Control tokens are special; user-defined tokens (Gemma's `\n\n`, HTML tags) are matched whole but decode as text. Encodings match the models' Hugging Face `tokenizer.json` for Gemma 3, TinyLlama and Phi-3.5, so a sidecar is no longer needed for them.
- If tokenizer metadata is missing, model loading fails with a clear validation error.

Unified Library API endpoints (read-only, always public):
- `GET /api/library/books/:filename` — Unified book metadata (title, author, format, file size, MIME type, TOC/search availability)
- `GET /api/library/books/:filename/toc` — Unified table of contents (EPUB nav/ncx, ZIM articles, PDF outline, Markdown headings)
- `GET /api/library/books/:filename/search?q=...&limit=20` — Unified full-text search (ZIM article titles, EPUB spine items, Markdown lines; for EPUB and Markdown also loose matches, see § 11 *Book text*)

Handlers that do synchronous disk or archive work — content listings (including EPUB/ZIM title extraction), `/api/status` file counts, `/api/storage` directory walks, the assistant's content catalog summary, library metadata/TOC/search and all native ZIM article/content/search endpoints — run that work through `handlers::run_blocking` (a `spawn_blocking` wrapper). New handlers that walk directories, parse archives or scan ZIM indexes must do the same so tiles and UI requests keep flowing on low-core devices such as a Raspberry Pi.

The library module (`crates/server/src/library.rs`) implements format-agnostic extraction for metadata, TOC, and search. Each format handler (EPUB, ZIM, PDF, Markdown) is isolated in its own helper section within the module. EPUB documents (OPF, table of contents, chapters) are read through `read_zip_entry`, which returns an error above 32 MiB unpacked (`MAX_EPUB_ENTRY_BYTES`); the search then skips that chapter.

Reader and ZIM endpoints:
- `GET /api/reader/capabilities`
- `GET /api/reader/open/:filename` (`zim`, `epub`, `md`, `pdf`; `mobi` returns a descriptor with every `supports_*` false, since there is no built-in reader)
- `GET /api/reader/zim/:filename/meta`
- `GET /api/reader/zim/:filename/capabilities`
- `GET /api/reader/zim/:filename/native/article`
- `GET /api/reader/zim/:filename/native/content/*path`

Static content aliases:
- `GET /static/*path` — SPA build output. Content-hashed bundles under `/static/js/` and `/static/css/` are served with `Cache-Control: public, max-age=31536000, immutable` (`static_cache_headers` in `main.rs`), as are content-hashed Vite assets under `/static/assets/` (`name-<hash>.ext`, e.g. MapLibre's worker; `has_content_hash`). `index.html`, unhashed files copied from `crates/ui/frontend/public/` (`fyr-icon.svg`, `icons/`) and all other responses keep the global `no-store` policy.
- MapLibre 6 runs its renderer in a separate module worker. `Maps.vue` imports `maplibre-gl/dist/maplibre-gl-worker.mjs?url` and calls `maplibregl.setWorkerUrl()`, so the worker ships as a local asset (no CDN, works offline). Vite asset names keep their extension (`assets/[name]-[hash][extname]`) because browsers refuse module workers served with a non-JavaScript MIME type.
- `GET /data/maps/*path`, `GET /data/books/*path`, `GET /data/poi/*path` and `GET /data/curated-content.json` — the only published parts of `DATA_DIR`. `settings.json`, `download_tasks.json`, `messages.sqlite`, `inbox/`, `models/` and `misc/` are intentionally not served; unmatched `/data/*` and `/api/*` paths return `404` instead of the SPA `index.html`.
- `GET /docs/books/*path` (book-only alias used by reader integrations)
- Content Manager's per-file **Download** action calls `/api/content/:type/:filename/download`.

Maps frontend notes (`crates/ui/frontend/src/pages/Maps.vue` + `src/modules/maps/`):
- `Maps.vue` is glue around plain modules, each with colocated Vitest tests:
  - `geo.js` — haversine/path length, distance/duration/byte formatting, longitude wrapping, bounds normalisation (`[w,s,e,n]` arrays or MBTiles `"w,s,e,n"` strings, antimeridian-aware), `pickMapForPoint` (smallest containing bounds wins).
  - `coords.js` — decimal/DMS formatting and `parseCoordinate` (decimal pairs, decimal commas, `geo:` URIs, hemisphere letters as prefix or suffix, DMS/DM with or without symbols). Returns `null` for anything ambiguous or out of range.
  - `deepLink.js` — the deep-link contract (below), `buildMapsLink()` for other pages.
  - `bounds.js` — `createBoundsResolver` caches map coverage per file version: PMTiles header `minLon/minLat/maxLon/maxLat` (read client-side with the `pmtiles` library, a small range request) or MBTiles metadata `bounds` from `GET /api/maps/tiles/:filename/metadata`. No backend change was needed.
  - `mapTitles.js` — titles shown instead of file names: the catalog label for files named after a catalog `region.name`, else a tidied file name. File names stay the identifiers in links and API calls.
  - `mapFiles.js` / `mapSources.js` — archive URLs and `loadMapSource(map, filename)`, which attaches PMTiles (tile types 1/6 vector, 2–5 raster, with fallback) or MBTiles (tile endpoint). MBTiles vector layer ids are read from the spec `json` metadata row or a top-level `vector_layers` row; the MBTiles source's `minzoom`/`maxzoom` come from the metadata (`mbtilesZoomRange`, defaults 0–14 vector / 0–19 raster) so MapLibre over-zooms instead of requesting missing tiles. PMTiles tile type 6 sets `encoding: 'mlt'`. Label layers use `labelTextField(lang)` (`name:<lang>`, `name_<lang>`, `name`, plus `ref` for roads) and Maps.vue updates them on locale change (`LABEL_LAYERS`). The map `error` handler ignores tile 404s. The archive's `attribution` metadata becomes the source's attribution (MapLibre sanitizes the HTML).
  - `poi.js` — FlatGeobuf POI files (`.fgb`) are decoded client-side by `flatgeobuf.js` (hand-written FlatGeobuf v3 reader, no dependency: header, packed R-tree skipped, all simple/multi geometries and collections incl. Z, every column type except Binary; lazy-loaded chunk) via `api.readPoi`; `flatgeobuf.test.js` checks it against GDAL-written fixtures in `modules/maps/fixtures/`; they are read-only in the UI (`isEditablePoiFile`), matching `PUT /api/poi` which only accepts `.geojson`/`.json`.
  - `style.js` — base style, default vector layer builder (source-layer name mapping for Protomaps/Shortbread/OpenMapTiles schemas), layer-toggle groups, and overlay layers (measure, POI points/lines/polygons, live track).
  - `poi.js` — FeatureCollection normalisation, filename helpers (`uniquePoiFilename`, `slugifyFilename`).
  - `gpx.js` — `parseGpx` (DOMParser, namespace-agnostic local-name matching, GPX 1.0/1.1; `wpt`→Point, each `trkseg`→LineString, `rte`→LineString with `gpxType:'rte'`; elevation as 3rd coordinate, times in `properties.coordTimes`) and `toGpx` (GPX 1.1, XML-escaped, invalid XML chars stripped, polygons skipped and counted).
  - `tracking.js` / `useTrackRecorder.js` — pure track accumulation (accuracy ≤ 75 m, ≥ 3 m steps, monotonic time) and an app-wide `watchPosition` recorder (`getTrackRecorder()`) that survives SPA navigation, requests a screen wake lock, and snapshots the in-progress/unsaved track to `localStorage` (`fyr.maps.trackRecording`) for recovery. Insecure contexts (`window.isSecureContext === false`) are detected up front with an explanatory message.
  - `browser.js` — clipboard copy with an `execCommand` fallback (the async Clipboard API is unavailable on plain-http LAN origins), client-side downloads.
- Deep-link contract: `/maps?map=<filename>&lat=<lat>&lng=<lng>&zoom=<z>&label=<text>`, all optional (`lon`/`long` and `z` accepted as aliases). With `lat`+`lng` a labelled marker is shown (label rendered via `textContent`, never HTML; max 200 chars) and the view centres there (`zoom` default 14, clamped 0–22). Without `map`, the current map is kept if it covers the point, else the most specific installed map whose bounds contain it, else the current/first map. An unknown `map` shows an error banner. Selecting a map, picking one for a point, and *Go to coordinate* update the URL with `router.replace`; the page compares a normalised key of the query to avoid re-applying its own writes. Other pages should build links with `buildMapsLink({ lat, lng, zoom, label, map })` from `src/modules/maps/deepLink.js`.
- Access control: POI saves go through the admin-protected `PUT /api/poi/:filename`. The page hides create/place/remove/save (including saving recorded tracks) when `isAdminLocked()` is true; viewing POI files, importing GPX for display, measuring, recording and downloading remain available to guests.
- POI files render points (circle + label), lines (casing + line) and polygons (translucent fill). Clicking a point/line/polygon with no tool active opens a popup (built with `textContent`) with its name, length for lines, the coordinate in both formats and copy buttons.

Native ZIM integration notes:
- Frontend reader logic is split into format-specific modules under `crates/ui/frontend/src/modules/reader/` (`useEpubReader`, `useMarkdownReader`, `usePdfReader`, `useZimReader`) and orchestrated by `useUnifiedReader`.
- `.zim` archives are opened through the native ZIM module, which fetches metadata/capabilities from server endpoints and renders article HTML in a sandboxed iframe (`srcdoc`) with same-origin navigation bridged via `postMessage`.
- Native ZIM rendering preserves sanitized archive root attributes (`html`/`body` class, id, lang, dir, style) so archive-authored layout systems (for example Wikipedia main-page mosaic rules) can apply without Fyr-specific fallback selectors.
- The ZIM sandbox document does not inject Fyr fallback theme CSS; rendering uses archive-provided CSS plus browser defaults.
- Server-side article resolution uses the Rust `zim` crate and returns article payloads through `/api/reader/zim/:filename/native/article`.
- Blob/resource lookup is available via `/api/reader/zim/:filename/native/content/*path`, and rewritten asset links in the frontend target this endpoint.
- Article and resource lookups are binary searches over the archive's path index (`Zim::get_by_path`), so they cost the same on a 15 GB Wikipedia as on a small archive. A requested path is tried at every percent-decoding level, least decoded first (mwoffliner stores some media names percent-encoded, e.g. `Foo%2C_Bar.jpg`, referenced in HTML as `Foo%252C_Bar.jpg`), with underscores/spaces swapped, in the `C`, `A`, `I` and `-` namespaces, then as a namespace-prefixed old-scheme path (`-/s/style.css`, `I/m/x.png`). Article requests also try an exact title match in `X/listing/titleOrdered/v1`. The main page comes from `Zim::main_page()` (`W/mainPage`, then the header).
- Linear scans of the URL index (title/path matches, `_assets_` basename fallback, substring search in `/native/search`) are only a last resort for archives with at most `ZIM_LINEAR_SCAN_MAX_ENTRIES` (100 000) entries. Larger archives answer `/native/search` with a title-prefix search over the title listing (as typed and with the first letter capitalized; v0 listing restricted to `A` for old-scheme archives). Never add an unbounded `iterate_by_urls()` walk to a per-request path: a page pulls in dozens of resources and each walk over millions of entries costs seconds.
- The frontend decodes asset URLs exactly once (`decodePathOnce` in `useZimReader.js`) and `encodePathPreservingSlashes` encodes the decoded path verbatim, so a literal `%` in a stored name survives the round trip.
- Native mode is always active for `.zim` archives. The `FYR_ZIM_NATIVE_EXPERIMENTAL` toggle has been removed.

Reader shell layout notes:
- `Books.vue` uses a unified reader viewport where each format surface owns its own scroll behavior.
- Read mode has one toolbar row (`.reader-toolbar-row`): back, library toggle (wide layout only), title + subtitle (current ZIM article, else file name), status badge (loading/failed only), ZIM ‹ ›, search toggle, add-bookmark, and a `⋯` popover (`#reader-menu`: text size/zoom, theme, bookmarks panel toggle, focus mode, format · size · file name). The popover has a fixed transparent backdrop so taps over the article iframe also close it; <kbd>Esc</kbd> closes it before it leaves focus mode. There are no metadata chips (the ZIM adapter is always `native`).
- In-book search: `bookSearchOpen` starts open when `matchMedia('(min-width: 1081px)')` matches and folded otherwise; the `/` shortcut, a `?q=` deep link and route changes with `q` open it. Folding it on a narrow screen clears the query and results and syncs the URL.
- Layout: above 1080 px the library and reader sit side by side and the library auto-collapses when a book is opened (session-local, not persisted). At ≤ 1080 px the page is master/detail via CSS on `.books-page.has-book` (library hidden while a book is open, the empty reader stage hidden otherwise); at ≤ 640 px the open book is edge to edge (no page padding, stage card or surface border).
- Focus mode (`.books-page.reader-focus`) hides the app's `.topbar` and `.bottom-nav` with `:global(.app-container:has(...))` rules, so `App.vue` needs no state for it.
- The ZIM sandbox document (`buildZimSandboxDocument` in `useZimReader.js`) does not set link colours (forcing `#0000ee` broke Wikipedia's dark mode) and only re-enables scrolling with a neutral `scrollbar-color`; no `::-webkit-scrollbar` painting.
- Legacy dynamic iframe height synchronization for ZIM and cross-surface resize plumbing were removed to avoid nested scrollbar complexity.

Licensing and distribution notes:
- Fyr source code remains MIT-licensed at repository root.
- Native ZIM support is implemented directly in server code using Rust dependencies in `crates/server/Cargo.toml`.

Download lifecycle notes:
- Download tasks are persisted to `DATA_DIR/download_tasks.json`. `TaskFile::save` reads the list and writes it under one lock, so concurrent workers never save an outdated list. Changes to byte progress alone are not saved; after a restart the size of the partial file is used.
- Small state files (settings, POI files, download tasks, catalog) are written with `types::write_atomic` (temporary file, fsync, rename). Use it for new ones too.
- Persisted tasks are loaded on startup and immediately available through `GET /api/downloads`.
- URL downloads and local file imports both run in background workers with bounded retry/copy status updates.
- Cancellation is cooperative: `DELETE /api/download/:task_id` marks the task as cancelled and worker state transitions preserve that terminal status.
- Startup cleanup prunes stale `*.part` temp files from `DATA_DIR/inbox` (older than 24h), except partials of URL tasks that are still `resumable`.

Resumable URL downloads (`crates/downloader/src/manager.rs`, `fetch_url_to_partial`):
- `POST /api/download` takes `{ "url": "...", "sha256": "<hex>"? }`; a malformed `sha256` returns `400 {"message": ...}`. `normalize_sha256` lowercases it and it is stored on the task.
- `DownloadTask` gained `sha256`, `etag`, `last_modified`, `resumable` and `resumed_from` (all `#[serde(default)]`, so older `download_tasks.json` files still load) and the `verifying` status.
- Every attempt checks the partial file `inbox/<task_id>-<filename>.part`. When it is non-empty the request carries `Range: bytes=<len>-` plus `If-Range` with the strong ETag (weak `W/` ETags are skipped) or else `Last-Modified`, both persisted from the `200` response that started the file.
- `206` with a `Content-Range` starting at `<len>` (and an unchanged ETag) appends; `200` truncates and restarts (no Range support, or If-Range mismatch); `416` accepts the partial only when its size equals the `Content-Range: bytes */<total>` total (or the persisted `total_bytes`), otherwise truncates and restarts. A stream that ends short of the announced length is treated as a network failure.
- Network/stream errors and retriable HTTP codes (408/429/5xx) are retried in-task with backoff (`MAX_DOWNLOAD_ATTEMPTS` consecutive failures). An attempt that grows the partial beyond its largest size so far resets the counter, so a link that keeps making progress is resumed until done, while a server that ignores Range and drops at the same offset still runs out of attempts.
- On final failure the partial is kept and the task is `failed` + `resumable` (non-retriable HTTP errors keep an existing partial too; disk write errors and checksum mismatches delete it). User cancel deletes the partial; dismissing an idle task deletes its partial; a running worker deletes its own partial when it sees the cancel flag (workers hold their own flag `Arc`, so dismiss removing the map entry cannot hide the cancellation).
- `retry_task` holds the `cancel_flags` and `tasks` locks together (always in that order) so the "no worker running" check and the re-queue to `queued` are atomic.
- With a `sha256`, the finished partial is hashed with `ring` on the blocking pool (`verifying`) before it is renamed into the inbox; a mismatch fails the task and removes the file.
- Restart recovery (`recover_interrupted_tasks`) marks non-terminal URL tasks `failed` with "interrupted by server restart – retry to resume", keeps the partial and sets `bytes_downloaded` to its on-disk size; local-import partials are still removed.
- Failures carry `error_code` (`DownloadErrorCode`: `network`, `http` with `http_status`, `web_page`, `unsupported_type`, `checksum`, `storage`, `interrupted`), which the UI translates; `error` is the technical message.
- `resolve_filename` runs on the `200` response before the body is read: `text/html` is rejected as `web_page`; a URL name without a known extension is replaced by the `Content-Disposition` name or the name after redirects (`DownloadTask::filename`), else the task fails as `unsupported_type`. A finished non-text file that starts like HTML is rejected too. `filename` becomes a path component: it is sanitized where it is used and cleared when a backup is restored.

Catalog sources (`crates/downloader/src/catalog.rs`, `map_extract.rs`):
- `resolve_kiwix` queries the Kiwix OPDS catalog on `opds.library.kiwix.org` (the host for programs; `browse.library.kiwix.org` serves a confirmation page) by exact book name, picks the newest `<file>_YYYY-MM.zim` and reads the SHA-256 from its `.meta4` file. Only `https` links on `kiwix.org` hosts are accepted. A missing checksum does not stop the download.
- `latest_map_build` picks the newest `YYYYMMDD.pmtiles` from Protomaps' build list. Clients never supply an address to either lookup.
- `map_extract::plan` does what `pmtiles extract` does: it reads the header and the directories that cover the box (tile id ranges come from a quadtree walk, since all tiles below a node are consecutive on the Hilbert curve), then builds the complete header, directories and metadata of the new archive and the byte ranges to copy. Nearby ranges are merged (at most 5 % extra bytes) and requests are at most 4 MiB, six at a time, written in order.
- The plan is deterministic, so a retry rebuilds it, checks that the partial file starts with the same bytes and skips the finished requests. Protomaps keeps daily builds for about a week.
- A server that answers a range request with `200` is refused without reading the body.

Graceful shutdown (`crates/server/src/main.rs`):
- `axum::serve(...).with_graceful_shutdown` listens for Ctrl+C everywhere and SIGTERM on Unix (`tokio::signal`).
- On the signal, `DownloadManager::shutdown` first sets a shutdown flag and wakes workers through a `Notify` (so workers blocked on a stalled stream or a retry backoff stop at once). URL workers flush their partial and record themselves as `failed` + `resumable` ("interrupted by server shutdown – retry to resume"); local imports fail and drop their temp copy. After up to 3 s it persists all tasks with partial sizes read from disk. Open connections then get up to 5 s to drain before the process exits, so SSE streams or large file transfers cannot block shutdown.

## 3.6 Built-in HTTPS (`crates/server/src/tls.rs`)

Configuration is parsed in `crates/types/src/tls.rs` (`TlsConfig::from_lookup`, pure and unit-tested) into `config.server.tls`. Invalid combinations are stored in `config.server.tls_error` and `Config::validate()` makes startup fail:

| Variables | Result |
|-----------|--------|
| none, or `FYR_TLS=off` | plain HTTP (`off` with cert paths set: warning, HTTP) |
| `FYR_TLS_CERT` + `FYR_TLS_KEY` | `TlsMode::Provided`; only one of them → error |
| `FYR_TLS=self-signed` | `TlsMode::SelfSigned`; combined with cert paths → error |
| other `FYR_TLS` values | error |
| `FYR_TLS_SANS` | normalised DNS names (optional `*.`) / IPs; invalid entry → error; ignored with a warning outside self-signed mode |
| `FYR_HTTP_REDIRECT_PORT` | requires TLS, 1–65535, must differ from `FYR_PORT` |

**Serving.** `main::serve` uses `axum-server` 0.7 for both HTTP and HTTPS (`from_tcp` / `tls_rustls::from_tcp_rustls`) with `into_make_service_with_connect_info::<SocketAddr>()`, so `ConnectInfo` (login and messaging rate limits) works in both modes. rustls 0.23 uses the `ring` provider (no OpenSSL, no aws-lc build; builds for x86_64 and aarch64), TLS 1.2+1.3, ALPN `h2`/`http/1.1`, 10 s handshake timeout. Shutdown is unchanged in behaviour: on SIGINT/SIGTERM download workers stop first (`DOWNLOAD_SHUTDOWN_GRACE`), then both listeners get `Handle::graceful_shutdown(Some(CONNECTION_DRAIN_TIMEOUT))`, after which remaining connections (SSE streams) are closed. The optional redirect listener (`tls::redirect_router`) answers every request with `308` to `https://<Host without port>[:FYR_PORT]<path?query>`; Host values that are not a DNS name or IP literal get `400`. `Strict-Transport-Security: max-age=15552000` is added only in provided mode (with a self-signed certificate it would make the warning unskippable).

**Provided certificates.** `load_pem_files` reads the chain and key (PKCS#8, PKCS#1 or SEC1) with errors that name the file and variable but never include contents; rustls rejects a key that does not match. Files are read once at startup (restart after renewal). A world-readable key is logged as a warning, not modified.

**Self-signed lifecycle.** Files in `DATA_DIR/tls/` (directory `0700`): `key.pem` (ECDSA P-256, PKCS#8, `0600`), `cert.pem`, `meta.json` (`sans`, `not_before_unix`, `not_after_unix`, `fingerprint_sha256`). Each file is written to a temporary sibling and renamed; `meta.json` last. Required names (`compute_sans`): `localhost`, `127.0.0.1`, `::1`, the hostname and `<hostname>.local`, a specific `FYR_HOST`, interface IPv4 addresses except loopback/link-local, IPv6 unique-local (`fc00::/7`) addresses, and `FYR_TLS_SANS`. Global IPv6 addresses are skipped because privacy addresses rotate and would force a new certificate on every restart. `regeneration_reason` (pure) regenerates when: no certificate; files unreadable or not matching `meta.json`; a required name is missing (the new certificate keeps the old names too, so an interface that is down at boot does not cause churn); or fewer than 30 days remain (renewal starts from the current name set). Certificates are leaf certificates (`CA:FALSE`, EKU serverAuth, random 128-bit serial so Firefox never sees a reused issuer+serial), valid 825 days (Apple's maximum), backdated one day. If the clock reads earlier than 2026-01-01 (RTC-less Pi booted offline) generation uses that date instead and logs a warning. The private key is never logged; startup logs the path, validity, names and SHA-256 fingerprint, which `/api/status` also returns to callers allowed by `can_view_system_details` (shown on the Overview page for admins).

**Tests.** `types::tls::tests` (parsing/validation), `tls::tests` (SANs, regeneration decisions, persistence/permissions, clock floor, PEM errors, redirect targets) and `tls_tests` (real router + `serve` on `127.0.0.1:0`, reqwest/rustls client trusting only the generated certificate: status over TLS, `Secure` cookie on login, fingerprint visibility, 308 redirect, HSTS only in provided mode, graceful shutdown with an open SSE stream).

## 4. Platform Support Guidance

Primary support targets:

- Linux `x86_64`
- Linux `aarch64` (including Raspberry Pi 64-bit)
- Windows `x86_64`

Recommendations:

- Prefer Docker multi-arch images for operational parity.
- Buildx example:

```bash
docker buildx build \
  --platform linux/amd64,linux/arm64 \
  -t hexagon/fyr:latest \
  --push .
```

- For native releases, cross-compile with explicit Rust targets.
- Keep ARM runtime memory/storage constraints in mind for large map/ZIM archives.

## 5. Release Process (dev/main)

Branch model:
- `dev` is the integration branch. Every merged PR publishes a **dev snapshot** that is only smoke-tested; **pre-releases** (`vX.Y.Z-<pre>`) are tagged here.
- `main` is the stable branch. **Stable releases** (`vX.Y.Z`) are tagged here only.

Versions are [SemVer](https://semver.org) with a leading `v` in the tag: `v1.0.0-beta.0`, `v1.0.0-beta.1`, `v1.0.0-rc.0`, `v1.0.0`. Build metadata (`+…`) is not allowed (Docker tags cannot contain `+`). The tagged commit must carry the same version (without `v`) in the workspace `Cargo.toml` (`[workspace.package] version`) and `crates/ui/frontend/package.json`; the UI footer reads the latter.

### Cutting a pre-release (from `dev`)

```bash
git checkout dev && git pull
# set version = "1.0.0-beta.0" in Cargo.toml and crates/ui/frontend/package.json
cargo check -p server                      # refreshes Cargo.lock
git commit -am "Release 1.0.0-beta.0"
git push origin dev                        # or merge it via a PR into dev
git tag v1.0.0-beta.0                      # on that dev commit
git push origin v1.0.0-beta.0
```

### Cutting a stable release (from `main`)

```bash
# on dev: set version = "1.0.0" in both files, commit, merge dev -> main (PR)
git checkout main && git pull
git tag v1.0.0                             # on the main commit
git push origin v1.0.0
```

The release notes are the text at the top of the version's section in [CHANGELOG.md](../../CHANGELOG.md), from its heading down to the first change list (`### Added`). While `[Unreleased]` holds them, a pre-release takes only the change lists; the text stays under `[Unreleased]` until the stable release. The GitHub release only gets a generated list of pull requests, so paste the text above that list when the **Release** run is done.

`main` receives `dev` as a squash/merge commit, so tag the commit **on `main`**, not the `dev` commit it came from.

### Workflows

- `.github/workflows/release.yml` (**Release**)
  - Trigger: push of any `v*` tag, or manual dispatch with an existing `tag` (re-publish).
  - `.github/scripts/release-meta.sh <tag> <sha>` classifies and validates the tag: SemVer syntax, channel (`-<pre>` → pre-release, otherwise stable), the tagged commit is reachable from `origin/dev` (pre-release) or `origin/main` (stable), and both version files match. Any failure stops the release before anything is built. Tests: `sh .github/scripts/release-meta.test.sh` (also run in PR validation).
  - Runs the full preflight (cargo test/check, frontend tests and build, docs build), then builds the four images (`amd64-avx2`, `arm64-dotprod`, `pc-legacy`, `rpi-legacy`) from the tag, starts each one on its own architecture with `.github/scripts/image-smoke-test.sh`, and pushes it as `hexagon/fyr:<tag>-<variant>`. An image that fails the smoke test is not pushed, and no manifest or GitHub release is published.
  - Publishes manifests:

    | | Stable `vX.Y.Z` | Pre-release `vX.Y.Z-<pre>` |
    |---|---|---|
    | Optimized multi-arch | `<tag>`, `latest` | `<tag>`, `next` |
    | Legacy multi-arch | `<tag>-legacy`, `legacy` | `<tag>-legacy`, `next-legacy` |
    | Per legacy variant | `pc-legacy`, `rpi-legacy` | `next-pc-legacy`, `next-rpi-legacy` |

    Pre-releases never move `latest`/`legacy`/`pc-legacy`/`rpi-legacy`. The installers (`docs/site/install.sh`, `install.ps1`) accept `next`, `dev` and exact tags; their legacy mapping (`apply_legacy_tag` / `Resolve-LegacyTag`) turns `next` into `next-legacy`/`next-pc-legacy`/`next-rpi-legacy` and `vX.Y.Z[-pre]` into `<tag>-legacy`/`-pc-legacy`/`-rpi-legacy`, so keep it in step with these tag names. `sh .github/scripts/install.test.sh` tests both installers against a fake `docker` (CI runs it; `install.ps1` needs `pwsh`).
  - Creates the GitHub release with generated notes. Pre-releases are marked *pre-release* and never *Latest*; `v0.*` stable tags are also marked pre-release (pre-1.0), as before.
- `.github/workflows/pr-validation.yml` (**PR Validation**)
  - Trigger: every pull request. Runs the tests and builds, and builds and smoke-tests the same four images without pushing them.
- `.github/workflows/release-dev.yml` (**Dev Release**)
  - Trigger: push to `dev` (every merged PR, and release commits) or manual dispatch. Runs the preflight, smoke-tests the four images like the Release workflow and publishes the snapshot tags `hexagon/fyr:dev`, `dev-<git-sha>`, `dev-legacy`, `dev-<git-sha>-legacy` and the per-variant `dev-<variant>` / `dev-<git-sha>-<variant>` tags. No GitHub release, no version check. A newer push to `dev` cancels a Dev Release that is still running, so only the newest commit is built.

The smoke test runs the image as `docker run` would and passes when the image's own health check reports healthy, `/api/status` reports the version in `Cargo.toml`, the start page and its script load, and the bundled manuals have been copied to `/data`. It does not cover AI inference, maps, ZIM archives or HTTPS mode. Run it locally with `sh .github/scripts/image-smoke-test.sh <local-image> linux/amd64` (or `linux/arm64`).

Required repository secrets:
- `DOCKERHUB_USERNAME`
- `DOCKERHUB_TOKEN`

After a release, confirm the **Release** run's summary lists the expected Docker tags and that the GitHub release has the right pre-release flag.

## 6. Documentation Rules
1. Keep implementation details in developer docs, not user docs.
2. Keep transient delivery/status reports out of permanent docs.
3. Update docs in the same change set as endpoint or behavior changes.
4. Canonical docs are restricted to `README.md`, `docs/site/index.md`, `AGENTS.md`, `docs/user/USER_MANUAL.md`, `docs/developer/DEVELOPER_MANUAL.md`, `CONTRIBUTING.md` and `CHANGELOG.md`.

## 7. Building Documentation Artifacts
- Source script: `docs/build/build-manuals.js`
- Outputs:
  - `public/data/books/user-manual.md`
  - `public/data/books/developer-manual.md`

Runtime note:
- These two files are treated as system-managed docs and are synchronized into `DATA_DIR/books/` at server startup.
- The outputs are not committed. The Dockerfile copies the two manuals into `public/data/books/` itself, so images built from a clean checkout (as the release workflows do) still contain them; without them startup logs `Skipping managed manual sync: source books directory not found`.

Run `npm run build:manuals` in `docs/build`. (`npm run build` also builds the website.)

### Website (fyr.guide)
The site is built with [ombryt](https://ombryt.56k.guru) 0.6.0 from `docs/ombryt.toml` and `docs/site/` into `docs/_site/`. The built site is not committed. ombryt is a single binary that must be on the `PATH` ([release archives](https://github.com/Hexagon/ombryt/releases/tag/v0.6.0)); the workflows install it with the `Hexagon/ombryt` action. The version is set in `docs-site.yml` and `validation-reusable.yml`: change both, and this section, together.

In `docs/build` (the scripts need Node.js, and no packages):
- `npm run serve` serves the site on `http://localhost:8000` and rebuilds when a file in `docs/site/` changes. Restart it for changes in the manuals.
- `npm run build:site` builds the site and fails on broken internal links and `#fragments`.
- `npm run check` builds it and runs `check-site.js` (one `<h1>`, heading order, unique title/description, canonical/OG tags, JSON-LD parsing, links, image alt/size, sitemap coverage, and installer and hotspot commands in the guides matching the landing page). PR validation runs it.

What is where in `docs/site/`:
- `index.md`: the landing page and installation guide. The hero, feature cards, screenshots and FAQ are in its front matter, which the page and its JSON-LD share; the text of the file is the installation guide.
- `guides/*.md`, `compare.md`: one Markdown file per page. A guide's `## Step N: …` headings also become its HowTo JSON-LD. Set `updated` when the content changes; it is the date on the page and in the sitemap.
- `_data.yaml`: the menu, the links below the navigation and the closing call to action.
- `_includes/`: what goes in the head (icons, share image, JSON-LD for the guides) and the footer.
- `theme/custom.css`: the site's colours and fonts.
- `install.sh`, `install.ps1`, `CNAME`, `img/`, `fonts/` and other files are published as they are, at the same path.
- `docs/user-manual.md`, `docs/developer-manual.md` and `_data.json` are generated by `docs/build/build-assets.js` and not committed: the two canonical manuals with links that work on the site, and the version from the workspace `Cargo.toml`. Heading anchors are the same as on GitHub.

The look comes from the theme in `docs/product/`, which builds on ombryt's `docs` theme (navigation, search, dark mode, code blocks). It holds nothing about Fyr, so that other sites can use it. The fields a landing page can have are described at the top of `docs/product/_includes/product.html`.

The deploy workflow (`.github/workflows/docs-site.yml`) checks and publishes the site to GitHub Pages on pushes to `main`, or when started by hand on another branch.

Images: landing-page AVIF/WebP variants and `img/og-image.jpg` are generated from the source PNGs with `node optimize-images.js` after `npm install --no-save sharp@0.34.5` (not part of the regular build). The Interface section shows `screenshot-N.png` (desktop, 1280×720 CSS px at 2×) in a browser frame and `screenshot-N-mobile.png` (phone, 390×844 at 3×) in a phone frame; tab N is Maps, Library, Assistant, Search. Capture both sizes from a running Fyr with real content in English, then run the script on the full-size captures: it also shrinks the PNG fallbacks to 1600 / 780 px.

## 8. Road to 1.0 and Known Gaps

Fyr's 1.0 goal: a household, camp or community can run one box (Pi or homelab) as a hotspot and get maps for navigation, a searchable offline library, a local assistant grounded in that library, and local communication, with nothing that silently loses data or locks up the device.

### Delivered in the 1.0 betas
- **Library:** accent- and case-insensitive global search across books, ZIM article titles and full text (background FTS5 index, § 13), Markdown/EPUB text, maps, places and POIs (§ 11); deep links, reading positions, bookmarks, "Continue reading", reader themes, one-row reader toolbar, focus mode and master/detail layout on phones (§ 12); PDF reader on pdf.js with the same features plus in-book search.
- **Maps:** deep links, coordinate readout/copy/go-to (decimal, DMS, `geo:`), GPX import/export, track recording, line/polygon POIs, place search from vector-tile labels (§ 15).
- **Assistant:** "Ask your library" answers with cited sources (§ 1.1), context-window budgeting, prompt-injection hardening, GGUF chat templates, Qwen3/LFM2/Gemma 3 support, RAM-based model recommendations, cancellation on disconnect.
- **Messages:** public Board channel plus end-to-end encrypted passphrase channels (§ 3.5, rule 8 in AGENTS.md).
- **Content:** resumable, checksum-verified downloads (every curated entry with a `download_url` has a `sha256`); an unedited curated catalog is replaced by the bundled one on upgrade (#99); graceful shutdown that keeps partial downloads.
- **Platform:** built-in HTTPS (§ 3.6, installer `--https`), English and Swedish UI (§ 14), installable web app, Overview page with readiness checklist (§ 16), `FYR_TRUSTED_PROXIES`, Vitest frontend tests, fyr.guide with guides and rendered manuals.
- **Backup and portability:** admin backup/restore of settings, POIs, catalog, download history and messages (§ 3.5); encrypted export/import of channel keys; export/import of reading progress and bookmarks (§ 12); upgrade guide from 0.5.x (User Manual § 6b).

### Remaining before 1.0 (priority order)
1. **Release engineering.** Dev Release (`release-dev.yml`) now runs on push to `dev`; before, the `pull_request: closed` trigger got a read-only cache token and every arm64 build failed, so `hexagon/fyr:dev` was stale. Remaining: one green Dev Release and one release run with all four images, version bump to 1.0.0, and extend the upgrade guide (User Manual § 6b) with any new data folders or env vars.
2. **Real-hardware validation on a Pi 4/5 with real data:** full Wikipedia ZIM (full-text index build time and size, search and retrieval latency), place index for a country/continent extract, memory use with the recommended models, scrypt timing for encrypted channels on low-end phones, and the self-signed HTTPS "accept the warning" flow plus geolocation on real Android and iOS devices. The test suites only use synthetic data.
3. **UI pass on phones and desktop:** every page at 360 px, tablet and desktop widths, and the reader on real phones/tablets with a full Wikipedia ZIM (including the ZIM frame background below short articles in Wikipedia dark mode).
4. **Release notes:** drafted at the top of `[Unreleased]` in CHANGELOG.md. Before the release, check them against the hardware validation above and any later changes, then publish them as described in § 5.

### After 1.0
- Global search and assistant retrieval over PDF text (server-side extraction).
- Server-side reading progress for guests on shared devices; restoring the messages database without a restart.
- Auto-hide the reader toolbar while scrolling in focus mode; split `Books.vue` (≈ 2 400 lines) into library panel, toolbar/menu and bookmarks components; consider moving **Move reading progress** into Settings.
- Bundled gazetteer for raster-only setups; GPSd as a location source (issue #12).
- Further UI locales and translated manuals.

### Known gaps
- Interrupted URL downloads are not resumed automatically after a restart; the user clicks **Resume** (`POST /api/download/:task_id/retry`). Interrupted local imports are not resumable and must be re-imported.
- In open mode anyone on the network can post Board alerts (shown on Home); rate limits and admin deletion are the only mitigation. Use `FYR_ADMIN_PASSWORD` without `FYR_GUEST_MESSAGING` where that matters.
- Reading positions and bookmarks are per browser; there is no automatic cross-device sync (manual export/import only).
- A restored messages database and download history only take effect after a restart.
- PDF text is only searched inside the open PDF (in the browser). Global search and the assistant still match PDFs by title only, and scanned PDFs without a text layer cannot be searched at all.
- CI checks for markdown/manual consistency are still basic and do not enforce cross-document semantic consistency.

## 9. Recommended Validation Sequence
Run from repository root unless noted:

1. `cargo test --workspace --all-targets`
2. `cargo check -p server`
3. `cd crates/ui/frontend && npm ci && npm run build`
4. `cd docs/build && npm run build`
5. Validate native ZIM flow by opening a `.zim` file in Books and confirming article payload retrieval.

## 10. Native ZIM Reader Notes
1. Keep server-side reader contracts stable:
  - `/api/reader/zim/:filename/meta`
  - `/api/reader/zim/:filename/capabilities`
  - `/api/reader/zim/:filename/native/article`
  - `/api/reader/zim/:filename/native/content/*path`
2. Maintain clean-room implementation boundaries: all ZIM reader logic must be implemented directly in Fyr's Rust server code using the `zim` crate. Do not bundle or wrap third-party reader JavaScript bundles.
3. Validate representative archives after reader changes and monitor unsupported compression/edge-case failures. The [openzim/zim-testing-suite](https://github.com/openzim/zim-testing-suite) repository has small real archives in both namespace schemes (`data/nons/`, `data/withns/`), e.g. `wikipedia_en_climate_change_mini_2024-06.zim` (zstd, images, percent-encoded media names) and `wikibooks_be_all_nopic_2017-02.zim`; render their main page and an article in Books and check that no `/native/content` request fails.

## 11. Global Search (`/api/search`)
Implemented in `crates/server/src/search.rs`, routed publicly in `main.rs`; frontend in `pages/Search.vue`, `components/HeaderSearch.vue` and `modules/search/searchResults.js`.

**Request:** `GET /api/search?q=<text>&limit=<1..200, default 40>&kinds=<comma list>`. `kinds` accepts `book`, `article`, `article_text`, `content`, `map`, `poi`, `place` (unknown names are ignored; omitted = all). Blank `q` returns an empty result set; `q` is truncated to 200 characters.

**Response:** `{ query, results: [{ kind, title, subtitle?, snippet?, place_kind?, source, score, link, lat?, lng? }], total, truncated, partial, suggestion?, elapsed_ms }`. `suggestion` is the query with likely misspellings corrected (see *Spelling* below). `place_kind` (`city`, `village`, `lake`, `peak`, … from the map data) is set on `place` hits so the UI can translate the kind; `subtitle` is then `<English kind>[ · <matched alternative name>]`. `source` is a filename. `partial` means the time budget ran out before every source was searched.

**Link contracts** (consumed by Books/Maps; values are percent-encoded):
- book: `/books?file=<filename>`; ZIM article: `/books?file=<filename>&path=<zim path>` (same path form as `/native/search`); ZIM article text: `/books?file=<filename>&path=<zim path>&q=<query>`; text hit: `/books?file=<filename>&q=<query>`
- map: `/maps?map=<filename>`; POI: `/maps?lat=<lat>&lng=<lng>&zoom=14&label=<name>` (no map param; Maps picks a covering map); place: `/maps?map=<filename>&lat=<lat>&lng=<lng>&zoom=<by kind>&label=<name>` (zoom from `places::KIND_RULES`: country 5, city 11, town 12, village/peak 14, POI 17, …)

**Sources** (cheapest first): map filenames → book titles (`library::extract_title`, cached per path+size+mtime; PDFs > 16 MB use the filename) → GeoJSON POIs (FeatureCollection/Feature/array; Point or mean of line/polygon positions; parsed records cached; files > 32 MB skipped, ≤ 150k records per file) → places from the place index of each vector map (§ 15; each map gets an equal share of the remaining budget, min 60 ms) → ZIM titles → ZIM article bodies from the full-text index (§ 13; queries ≥ 3 chars; all terms must match, the last also as a prefix; when that gives fewer than 3 hits in an archive, `relaxed_exprs` retries without glue words: every word with common endings stripped by `light_stem` and matched as a prefix, then any of the words; those hits carry the shortened query in `q`; ≤ 10 hits per archive; each archive gets an equal share of the remaining budget, min 100 ms, enforced inside SQLite by a progress handler; hits whose article already appears as a title hit are dropped; `snippet` is `[{text, match}]` segments from FTS5 `snippet()`, rendered as text in `Search.vue`) → Markdown/EPUB full text via `library::search_book_text` (below; queries ≥ 3 chars, ≤ 40 books, size caps 8 MB / 32 MB).

**Book text (`book_text.rs`):** shared by the global search and `/api/library/books/:filename/search`, so a hit opened from the global search shows the same hits in the reader. Books are read on every search; there is no index. Markdown is split into heading sections of passages (paragraphs with joined lines, list items, table rows, code lines), EPUB into chapters of text blocks (`html_to_text_blocks`, so markup never matches). A passage matches as `Phrase` (the folded query as typed, also inside words), `AllWords` (every `fulltext::relaxed_terms` word of `SearchQuery::focus`, the same word rules as `relaxed_exprs`; the words may be spread over the section or chapter, and the passage with most of them stands for it) or `SomeWords` (at least half of them in the section or chapter). Within the two loose tiers, passages with more of the words go first, and a Markdown heading counts as one more word. A looser tier is only used when the better ones gave fewer than 3 matches in the book. EPUB gives at most one result per chapter. The global search shows the best match per book and drops `SomeWords` books when 3 or more books match better; the deadline is checked between books and EPUB chapters.

**ZIM titles:** per archive, `article_list_by_title` (v1) or `entry_list_by_title` (v0) is used.
- ≤ 60k entries: a folded-title index is built synchronously and cached.
- ≤ 250k entries: the index is built on one background thread (one build at a time); meanwhile prefix lookup is used.
- Larger: prefix lookup only — binary search on the title-ordered listing for several case variants of the query (`as typed`, `Capitalised`, `Title Case`, lower, UPPER, underscores), walking forward while titles match. Cost is O(variants × (log n + limit)) directory reads regardless of archive size.
- No title listing: URL-order scan bounded by the deadline.
Redirects resolve to their target; duplicates by resolved path are dropped; at most 15 hits per archive. Index cache is LRU-bounded to 500k entries total (~20 MB).

**Ranking (pure, unit-tested):** case- and accent-folded (NFKD with combining marks removed, Unicode lowercase, `_` → space) tiers: exact 1400 > whole words at the start 1200 > whole words anywhere 1000 > prefix mid-word 800 > word-start 600 > all tokens at word starts 450 > substring 300 (2+ chars) > article-body hit 290 − 3 × rank within the archive > text/description hit 250 (book text + 10 per match, at most 3) > relaxed query 240 (all words) or 200 (any word; book text: at least half), article bodies − 3 × rank, book text + 0.5 × words in the passage, minus ≤ 100 for extra length; books/maps +40, POIs and places +20; places add 0.35 × importance (0–100), always less than the gap between tiers. A text that does not match the query as typed is scored against `SearchQuery::focus`, the query without glue words (the assistant's `STOP_WORDS`) and punctuation: 0.7 × the tier above, or 360 when every word matches in some form ("climate changing" → "Climate change"). `merge_results` de-duplicates by `link` (best score wins), reserves 5 slots per kind, then fills by score.

**Spelling (`spelling.rs`):** words of 4–24 letters that the searched sources use at most 3 times are compared with every word one edit away (swap, extra, missing or, from 5 letters, wrong letter; the first letter is only swapped). The most used one wins, weighted by kind of mistake; a word that does occur is only corrected to one ≥ 50 times more common. Unfinished last words and known words with another ending are left alone. The vocabulary is what already exists: full-text indexes (or the cached title index), book titles and place indexes, limited to the requested kinds. Each candidate is one FTS5 lookup, so cost follows word length and not library size. 250 ms budget on top of the search budget; an unfinished check gives no suggestion. `Search.vue` shows it as a "Did you mean" link; the query is never replaced silently.

**Bounds:** whole search runs in one `run_blocking` task with a 1.5 s budget (each ZIM archive gets an equal share of what remains, minimum 150 ms); at most 2 searches run concurrently (others queue on a semaphore); a dropped request (client abort) sets a cancel flag that stops the blocking work at its next check. Archive/parsing panics are caught per source.

**Testing:** pure ranking/merge/limit/link/cache tests and temp-file source tests live in `search.rs`; a router test in `main.rs` covers kinds, links, limits and path leakage in read-only mode. Real archives for tests are written by the hand-built ZIM writer in `crates/server/src/test_zim.rs` (`write_zim(path, articles, redirects)`; uncompressed, format 6.1, `C` namespace, title listing); `zim_title_search_against_fixture_archives` additionally runs against real archives when `FYR_TEST_ZIM_DIR` points at a folder of `.zim` files (for example the openZIM testing-suite `data/` archives). Full-text search merging is tested in `fulltext/tests.rs`. Frontend logic is tested in `modules/search/searchResults.test.js`.

## 12. Library Reading State (progress, bookmarks, deep links)
All of this lives in the browser. There are no server endpoints or server writes, so guests in password mode and in `FYR_READONLY` mode get the same features.

Modules (`crates/ui/frontend/src/modules/`):
- `library/deepLink.js`: pure mapping between `route.query` and reader state. Other pages should use `buildBookDeepLink(file, { path, page, q })` or `bookRoute(...)` rather than building URLs by hand. The contract is:
  - `file`: a library filename. Values containing `/`, `\`, `..` or control characters are rejected.
  - `path`: a ZIM article path. A `#fragment` is allowed and leading slashes are stripped.
  - `page`: a PDF page (positive integer, at most 7 digits). Invalid values are ignored rather than rejecting the link, and links without `page` behave as before. The reader clamps a page past the end of the document.
  - `q`: an in-book search query.
- `library/progress.js`: `createProgressStore()` / `progressStore`, stored under the localStorage key `fyr.library.progress.v1`:
  - Stores the last-opened time, the position and the bookmarks for each book.
  - Keeps the 200 most recent books and 100 bookmarks per book.
  - Entries are held in an array rather than an object keyed by filename, so filenames such as `__proto__` cannot collide with prototype keys.
  - Every storage access is wrapped in try/catch (see `library/safeStorage.js`). If stored JSON is corrupt or has the wrong shape, it is treated as empty.
  - If storage is missing or throws, the store falls back to an in-memory copy. If a write fails because the quota is full, the store drops the older half of the books and retries once.
- Position shapes: `{type:'epub', cfi, href, label}`, `{type:'zim', path, label}`, `{type:'md', line, label}`, `{type:'pdf', page, offset, label}`. For PDFs, `offset` is the fraction (0–1) of the page height above the top of the viewport, so a position survives zoom and a different screen width. PDF bookmarks are de-duplicated per page (`positionKey` is `pdf:<page>`).
- Export/import: `progressStore.exportData()` returns `{ format: "fyr-reading-progress", v: 1, exported_at, books }`; `importData(raw)` normalizes the input with the same validators as stored data and merges without deleting: new books are added, the newer `updatedAt` position wins, `lastOpened` takes the max, missing title/format are filled, bookmarks are united by `positionKey` (local titles win, colliding ids get a suffix). `Books.vue` exposes this as **Move reading progress** (files ≤ 5 MiB via `services/fileTransfer.js`).
- `library/readerPrefs.js`: theme (`light`/`sepia`/`dark`) and font scale (70–200%), stored under `fyr.reader.prefs.v1`.
- `library/continueReading.js`: intersects `progressStore.listRecent()` with `GET /api/content/books` for the Home page.
- `reader/articleHistory.js`, `reader/shortcuts.js`, `reader/markdownPosition.js`: pure helpers. `shortcutForEvent` ignores inputs, textareas, selects, contenteditable elements and events with modifier keys.

Reader behaviour:
- `useUnifiedReader.selectBook()` creates a cancellation token for each selection. Readers check `token.cancelled` after every `await`, so a slow earlier book, or its error, never replaces the book the user switched to. `useZimReader.loadNativeArticle()` numbers its requests in sequence and returns `null` for a superseded request.
- EPUB positions come from epub.js `relocated` events (saved after an 800 ms debounce) and are restored with `rendition.display(cfi)`. If the CFI is invalid, the reader falls back to the start of the book.
- EPUB teardown is deferred (`destroyWhenSettled` in `useEpubReader.js`): the rendition and book are destroyed only after the in-flight `display()`, the book's `loaded.*` promises and `book.opened` (which waits for epub.js resource replacement / `replaceCss`) settle, with a 5 s cap. The viewer element is passed to `renderTo` directly because epub.js resolves a string id later from a queue that waits for `book.opened`. Destroying synchronously made a quick open → back throw `reading 'package'`, `reading 'replaceCss'` and `Not an Element`. Tests: `epubTeardown.test.js`.
- Markdown is rendered block by block. `renderMarkdownWithLines` wraps each top-level block in `data-md-line="<source line>"`. Positions use the top visible block, and `/api/library/books/:f/search` hits (`#<line>`) scroll to the block that contains that line.
- ZIM positions are the current article path (including any `#hash`). If the start path fails to load, the reader shows the main page and displays a notice.
- PDFs (`reader/usePdfReader.js`, `reader/PdfViewer.vue`, `reader/pdfLayout.js`, `reader/pdfSearch.js`, `reader/pdfjsLoader.js`):
  - pdf.js (`pdfjs-dist`, pinned exact version, **legacy** build because the modern build needs very recent JS such as `Map.prototype.getOrInsertComputed`) is loaded with a dynamic `import()` only when a PDF is opened, so it is a separate chunk of the Books route and no other page pays for it. The worker is imported with `?url` (like MapLibre's worker) and emitted as a content-hashed `.mjs` under `/static/assets/`. CMaps, standard fonts, the JPEG 2000/JBIG2 wasm decoders and ICC profiles are copied from `pdfjs-dist` to `/static/pdfjs/<version>/` by a small plugin in `vite.config.js` (and served from `node_modules` by the dev server). Nothing is loaded from a CDN.
  - `usePdfReader.open(descriptor, token)` follows the unified reader's cancellation token. `dispose()` (called by `useUnifiedReader` on every new selection) destroys the in-flight loading task, which aborts the download and terminates its worker; a document that finishes loading after its selection was cancelled is destroyed instead of shown. The document proxy is held in a `shallowRef` with `markRaw`, because pdf.js uses private class fields that break behind Vue proxies. Load errors are mapped by `describePdfError` (password-protected, invalid/damaged, missing, other).
  - `PdfViewer.vue` stacks pages in one scroll container. `pdfLayout.js` computes the layout from page sizes (page 1's size is the estimate until a page's real size is known) and maps scroll offsets to `{ page, offset }` and back. Only the pages in the viewport ±1 have DOM nodes; they are rendered one at a time, nearest first, into a fresh canvas that replaces the old one when done (so zooming does not flash). Canvases are capped at 8 M device pixels and a pixel ratio of 2; pages leaving the range have their render task and text layer cancelled and their canvas shrunk to 0×0. Whenever the layout changes (zoom, resize, a corrected page size) the viewer scrolls back to the same `{ page, offset }`.
  - Fit width is the default; zoom is `readerPrefs.fontScale / 100`. Themes are CSS filters on the page canvas (sepia tone, or `invert(0.88) hue-rotate(180deg)` for dark); the transparent pdf.js `TextLayer` on top provides selection and copy.
  - In-book search is client-side: the server's `/api/library/books/:f/search` does not read PDFs (a pure-Rust PDF text extractor would be a new, heavier dependency). `pdfSearch.js` folds case, accents and ligatures (NFKD) with an index map back to the original text, builds each page's text from pdf.js text items (the same items, in the same order, as the TextLayer's spans), and returns `{ page, occurrence, snippet }` results, at most 200. Page text (strings only) is cached per document. Highlights split the matched text-layer spans into `<span class="highlight">` segments; the selected result also gets `selected` and is scrolled into view.
  - The viewer reports positions 250 ms after scrolling stops; `Books.vue` saves them with the usual 800 ms debounce and mirrors the page to `?page=`. Before switching or closing a book (and on `pagehide`) Books reads the viewer's exact current position so the last scroll is not lost. Positions from a viewer that belongs to another book are ignored.
- `Books.vue` mirrors the reader state to the URL with `router.replace`. It records the queries it set itself, so its route watcher can tell its own URL updates apart from external navigation (for example a `/books` nav click, which closes the book). If the requested file is not in the library listing, the page shows a notice and clears the query.
- Pending saves are written immediately on book switch, on `pagehide`, when the page becomes hidden, and on unmount.

Tests: `cd crates/ui/frontend && npm test` runs Vitest with the shared happy-dom environment. Tests live next to the modules in `*.test.js` files. `readerHelpers.test.js` replaces DOMPurify with an identity function, because happy-dom's parser makes DOMPurify unwrap the first top-level element of each fragment; real browsers are not affected. That file tests line anchoring, not sanitization. `pdfReader.test.js` mocks `pdfjsLoader` (no real pdf.js in happy-dom) to test PDF load cancellation, cleanup and error messages; `pdfLayout.test.js` and `pdfSearch.test.js` cover the pure position and search helpers. Canvas rendering is checked in a real browser (Playwright against the server), not in Vitest.

## 13. Full-text Index for ZIM Archives (`crates/server/src/fulltext/`)

Global search and retrieval can only afford title lookups in big archives at request time, so a background worker builds one SQLite FTS5 database per archive. `FYR_FULLTEXT=off` disables building and querying entirely.

**Storage.** `DATA_DIR/index/<sanitised stem>-<12 hex of SHA-256(filename)>.fts.sqlite` (+ `-wal`/`-shm`). `index/` is never served (only `maps/`, `books/`, `poi/` are under `/data`). Schema v1: `meta(key, value)`, the build queue `todo(cluster, blob, entry)` (dropped when ready) and `articles USING fts5(path UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2')` with persistent rank `bm25(0, 4, 1)`; matching is case- and accent-insensitive like § 11. No prefix index: prefix queries scan the term range, which is cheap for the ≥ 3-character prefixes issued and keeps the file smaller. `meta` records schema, archive filename, size and mtime (ns), state (`building`/`ready`/`failed`), resume cursor (next URL-pointer index), total entries, stored and queued article counts and a path-free note. An index whose stamp differs from the archive is ignored by readers and deleted/rebuilt by the worker. WAL mode, `synchronous=NORMAL`, 8 MiB page cache; readers open read-write without create plus `PRAGMA query_only` (so they work after the WAL files were checkpointed away) with a 200 ms busy timeout. rusqlite needs the `hooks` feature (progress handler); FTS5 is part of the bundled SQLite build.

**Content.** Every `A`/`C` entry with an HTML mime type and real content (redirects, metadata and `_assets_/` are skipped). Body = `ai::retrieval::html_to_text_blocks(html, 1)` (scripts/styles dropped, block-level paragraphs, entities decoded, reference markers removed) joined by newlines, control and highlight-marker characters (U+E000/U+E001) stripped, capped at 256 KiB; articles over 8 MiB of HTML are indexed by title only. Paths use `library::normalize_zim_url`, so they match the deep-link contract.

**Worker** (`worker.rs`, thread `fyr-fulltext`, started in `main.rs`; stopped on graceful shutdown with a 3 s grace):
- Picks admin requests first (FIFO), else scans `books/`: resumes `building` indexes, deletes stale, unreadable and orphaned ones, and starts archives with ≤ `FYR_FULLTEXT_MAX_ARTICLES` articles (title-listing length, or header entry count) that are not excluded. A picked job is made the running job under the same lock that re-checks the exclusion (`claim`, same in the place indexer), so a delete either cancels the job or prevents it. Idle: sleeps until woken or 60 s.
- Two resumable phases. **Scan:** directory entries are read in URL order (20 000 per transaction, no content reads) and each HTML article is queued as `(cluster, blob, entry)` in a `todo` table (`WITHOUT ROWID`, keyed in that order); `cursor` records the next URL index. **Index:** the queue is consumed in cluster order, 200 articles per transaction, so each cluster is decompressed about once whatever order the archive's directory has; every transaction inserts the articles, deletes their queue rows and updates the counters together (resume without duplicates or gaps). After each transaction the worker sleeps 0.5 × its work time (≤ 5 s), so it uses at most about two thirds of one core. At the end it runs FTS5 `optimize` (interruptible), drops `todo` and marks the index `ready`. Progress = 10 % × scan + 90 % × stored / (stored + queued).
- Stops cleanly on shutdown (index stays resumable), admin delete, preemption by an admin build (automatic jobs only), archive changed or removed (index deleted), and when free space on the index volume drops below `FYR_FULLTEXT_MIN_FREE_MB` (paused, retried after 60 s; `SQLITE_FULL` is treated the same). Cancellation is checked every 16 articles; an interrupted chunk rolls back. A corrupt archive or a panic marks the index `failed` (not retried until the archive changes or an admin rebuilds). `DELETE /api/content/books/<file>.zim` calls `forget_archive` first so the worker releases the file (needed on Windows).
- Admin-deleted archives are listed in `index/excluded.json` so they stay excluded across restarts until `POST /api/index/:filename/build`.

**API** (`routes.rs`): `GET /api/index/status` (public; `{enabled, auto_max_articles, min_free_mb, low_disk, archives: [{filename, state, articles, indexed_articles, processed_entries, total_entries, percent, auto, index_bytes, note?}]}`; states `not_indexed`, `queued`, `indexing`, `paused`, `ready`, `failed`, `excluded`, `disabled`), `POST /api/index/:filename/build` and `DELETE /api/index/:filename` (protected router: 401 without a session in password mode, 403 always in `FYR_READONLY`). All handlers run on the blocking pool.

**Queries** (`mod.rs`): user text is folded with `search::fold`, split on non-alphanumerics (as `unicode61` does), and every term is emitted as a double-quoted FTS5 string (`"a" "b" *` for search, `"a" * OR "b" *` for relaxed search, `"a" OR "b"` for retrieval), so operators, column filters, `NEAR` and quotes in input are inert; at most 12 terms of ≤ 64 characters. Readers also use partially built indexes (`open_reader` requires a matching stamp and ≥ 1 stored article). Every query installs a progress handler that interrupts it at the caller's deadline or cancel flag.

**Frontend.** Content Manager → Books shows a Full-text column for `.zim` files (`modules/library/fulltextIndex.js`: status normalisation, labels, applicable actions, polling every 3 s while work is pending); Build/Delete buttons are hidden when `isAdminLocked()`. Search renders `article_text` hits with their snippet segments via text interpolation (`normalizeSnippet` in `modules/search/searchResults.js`).

**Tests.** `fulltext/tests.rs`: end-to-end indexing of hand-built archives, accent-insensitive and prefix matching, hostile FTS syntax, interrupts, re-index after archive replacement, resume from the cursor and rollback, WAL readers during an open batch, disk guard, corrupt archives, the worker thread (auto cap, exclusion, admin build, shutdown), global-search merge and retrieval preferring FTS hits. Jobs run synchronously via `run_job` except in the worker tests, which wait explicitly for each state. `main.rs` router tests cover the access matrix and `FYR_FULLTEXT=off`; Vitest covers `fulltextIndex.test.js` and snippets in `searchResults.test.js`. The ignored `fulltext_throughput` test measures indexing speed: `cargo test -p server --release -- --ignored fulltext_throughput --nocapture`.

## 14. Internationalisation (UI languages)

The SPA uses **vue-i18n 11** (composition API, `legacy: false`, pinned in `package.json`). Locales: `en` (default and fallback) and `sv`. Manuals, API error texts and server data stay in English; content (book titles, filenames, map and POI names) is never translated.

**Files.** `crates/ui/frontend/src/i18n/`:
- `locales/<locale>/<namespace>.json`: one file per namespace. `core.json` holds keys every page may use (`app`, `nav`, `routes`, `common`, `time`, `category`, `alerts`, `api`, `files`, `home`, `language`, `headerSearch`); every other file (`maps`, `books`, `content`, `messages`, `tools`, `assistant`, `search`, `settings`, `login`) has exactly one top-level key equal to its file name.
- `index.js`: the i18n instance and helpers for plain modules — `t`, `locale()`, `formatNumber`, `formatBytes`, `errorText`, `setLocale`, `initLocale`, `loadNamespace`, `withMessages`.
- `detect.js`: pure detection/persistence (`detectLocale(navigator.languages)`: first `sv*`/`en*` entry wins, else English; `readStoredLocale`/`storeLocale` with try/catch around `localStorage` key `fyr.locale`).
- `errors.js`: `localizedError(key, englishMessage, params)` for modules that must stay free of vue-i18n (crypto, GPX parsing, file helpers). The UI turns them into text with `errorText(err, fallbackKey)`; `apiService.handleError` does the same.

**Loading.** Only English `core` is bundled into the entry chunk. Each other file is its own chunk: route loaders in `main.js` use `withMessages(import('./pages/X.vue'), 'x')`, so a page and its strings arrive together; Swedish is never downloaded by an English browser. `setLocale(code)` first loads core and every namespace requested so far for the new locale (plus English as fallback), then switches, sets `<html lang>` and `document.title`, and stores the choice. `initLocale()` runs before the router is installed so the first page loads its namespace in the final language. The choice is per browser (stored choice → `navigator.languages` → English) and never sent to the server, because guests cannot write settings in password mode. The header has a compact `LanguageSwitcher`; Settings has the full one.

**Conventions.**
- Components: `const { t, n, locale } = useI18n()`; templates use `t('ns.key')`. Plain modules import `t` from `src/i18n/index.js` and call it inside functions (never at module load), so text follows the active language.
- Option tables store message keys, not text, in properties ending in `Key` (`labelKey: 'search.filter.all'`, route `meta.titleKey`); templates call `t(item.labelKey)`.
- Counts use pluralisation: `'{count} file | {count} files'` with `t(key, { count }, count)`. Dates use `toLocaleString(locale.value)`/`Intl` with the active locale; sizes use `formatBytes`; large numbers `n()`/`formatNumber`.
- Markup inside a sentence uses `<i18n-t keypath="…" scope="global">` with named slots (`{strong}`, `{link}`, …). Never put HTML in messages and never render messages with `v-html`; interpolated values are escaped by Vue.
- vue-i18n syntax characters must be escaped in messages: `{'@'}` for `@`, `{'{'}` for `{`, and `|` only as a plural separator.
- A page may use only `core` keys and its own namespace (keys used everywhere belong in `core`).

**Adding a string.** Add the key to `locales/en/<ns>.json` and `locales/sv/<ns>.json` with the same `{placeholders}`, then use it. **Adding a locale:** create `locales/<code>/` with the same files, add the code to `SUPPORTED_LOCALES` in `detect.js` and its own-language name to `LOCALE_NAMES` in `index.js`.

**Tests** (`npm test`): `i18n/locales.test.js` fails when locales have different keys or namespace files, when `{placeholders}` differ, when a message is empty or does not compile and render, when a literal key used in source (`t('…')`, `$t('…')`, `keypath="…"`, `…Key: '…'`) is missing from English, or when a page uses another page's namespace. `detect.test.js` and `index.test.js` cover detection, persistence (including blocked storage), lazy loading and `<html lang>`. `src/i18n/testSetup.js` loads every English namespace so module tests assert real English text.

## 15. Place Search on Maps (`crates/server/src/places/`)

Vector maps carry place labels inside compressed tiles. A background worker extracts them into one SQLite FTS5 database per map so global search (`kind = place`) and the Maps page can find towns, lakes, peaks and named POIs offline. `FYR_PLACES=off` disables building and querying.

**Modules.** `mvt.rs` — minimal hand-written protobuf/MVT 2.x decoder (borrowing, bounds-checked; varints > 10 bytes or overflowing, unknown wire types, groups and truncated lengths are errors; ≤ 100 000 vertices per feature; invalid UTF-8 keys/values are ignored, not fatal; a deterministic byte-flipping fuzz test). Chosen over `prost` + code generation or an MVT crate: the format is five small messages and only reads are needed. `tiles.rs` — PMTiles v3 (127-byte header, varint directories with leaf directories ≤ 6 deep, run-length entries, Hilbert tile IDs) and MBTiles (`tiles` table, TMS rows, ordered reads by `(tile_column, tile_row)`) readers, gzip/zlib/zstd decompression via `flate2`/`zstd` (both already in the tree through `zip`/`zim`) capped at 32 MiB per tile (8 MiB compressed), and tile-local → WGS84 math (clamped to ±85.0511°). Brotli PMTiles are reported as unsupported. `store.rs`, `worker.rs`, `routes.rs` follow the full-text index (§ 13) and reuse its `ArchiveStamp`, meta helpers, disk guard, throttle and `CancelReason`.

**What is indexed** (data-driven tables in `places/mod.rs`): `LAYER_RULES` maps layers of OpenMapTiles (`place`, `water_name`, `mountain_peak`, `aerodrome_label`, `park`, `poi`), Protomaps (`places`, `pois`, `water`, `physical_point`), Shortbread (`place_labels`, `water_polygons_labels`, `water_lines_labels`) and Mapbox Streets (`place_label`, `natural_label`, `water_label`, `airport_label`, `poi_label`) to a category (place, water, natural, park, transport, poi), the kind attributes to read and whether only Point features count. `KIND_RULES` gives known kinds a category (a `peak` in a POI layer is natural), base importance and link zoom; unknown kinds keep the layer's category and defaults. Names: first of `name`, `name:latin`, `name_int`, `name_en`, `name:en`; up to 6 distinct alternatives from `name:sv`, `name:en`, `name_en`, `name_sv`, `name_int`, `name:latin` (searchable, shown when they matched). Points use their position, lines the middle vertex, polygons the vertex mean; features outside `0..extent` (tile buffer) are skipped because the neighbouring tile owns them. Importance = kind base + 3·log10(population) (≤ 20) + OpenMapTiles `rank` / Protomaps `population_rank` / `capital` bonuses + (14 − zoom first seen), capped at 100.

**Zoom passes.** `zoom_plan`: 3, 6, 9, 12 within the map's range plus its max zoom capped at 14, ascending, so important places are searchable while villages are still being read. Tiles of each pass are read in archive order (PMTiles tile-ID order via a lazy directory walk; a run of identical tiles is decoded once and placed at ≤ 256 positions).

**Storage.** `DATA_DIR/index/places-<sanitised stem>-<12 hex of SHA-256(filename)>.sqlite` (+ WAL files; never served; the full-text orphan cleanup only touches `.fts.sqlite`). Schema v1: `meta`, `places(id, name, alt, category, kind, lon, lat, importance, min_zoom, coord_zoom, dkey, cx, cy)` with an index on `(dkey, cy, cx)`, and `places_fts USING fts5(name, alt, content='places', content_rowid='id', tokenize='unicode61 remove_diacritics 2')`. **De-duplication:** `dkey` = folded name + category; a new sighting within the category radius (place 3 km, water 10 km, natural 1 km, park/transport 3 km, poi 300 m; haversine, grid cells of that size with a longitude window widened by 1/cos(lat)) merges into the stored row: lowest zoom, highest importance, union of alternative names (FTS row rewritten with the external-content `delete` command), position from the most detailed zoom. `meta` stores the map's size/mtime, state, zoom plan, pass, position inside the pass (PMTiles: next tile ID; MBTiles: `column << 32 | row`), processed/total tile entries, place count, skipped (undecodable) tiles and a path-free note.

**Worker** (thread `fyr-places`, started in `main.rs`, stopped with the full-text indexer on shutdown): admin requests first, then resumes `building` indexes, deletes stale/orphaned ones and starts vector maps ≤ `FYR_PLACES_MAX_MAP_MB` (default 4096; `0` = manual) that are not excluded (`index/places-excluded.json`). The total is counted first (PMTiles directory walk / `COUNT(*)` per zoom); then 256 tile entries (or 16 MiB of decoded tiles) per transaction together with the cursor and counters, then a 0.5 × work-time pause. Cancellation every 16 tiles (shutdown, delete, preemption, map changed → index deleted, free space under `FYR_FULLTEXT_MIN_FREE_MB` or `SQLITE_FULL` → paused). Undecodable tiles are counted and skipped; a damaged PMTiles directory or a panic marks the index `failed`. Raster (`format` png/jpg/webp, PMTiles tile types 2–5) and unreadable maps get no index file and report `unsupported`. `DELETE /api/content/maps/<file>` calls `forget_map` first.

**API.** `GET /api/places/status` (public; `{enabled, auto_max_mb, min_free_mb, low_disk, maps: [{filename, state, content, places, processed_tiles, total_tiles, percent, auto, index_bytes, note?}]}`, states as § 13 plus `unsupported`; `content` is `vector`/`raster`/`unknown`), `POST /api/places/:filename/build` (202/200; 400 bad name, 404 missing, 409 disabled, 422 raster/unsupported) and `DELETE /api/places/:filename` (204) in the protected router (401 without a session in password mode, 403 always in `FYR_READONLY`). All handlers run on the blocking pool.

**Queries** (`search::search_places`): per map with a usable index (stamp matches, ≥ 1 place, ready or building), two FTS queries built with the full-text module's quoting — whole words (`exact_terms_expr`) then all terms with the last as a prefix (`all_terms_expr`) — 120 candidates each by importance, so an exact small place is never pushed out by many larger prefix matches. Candidates are scored with the § 11 tiers against the name and alternatives, plus importance; ≤ 15 per map. The same folded name and kind within 2 km in several maps is returned once (best score). Every query runs under the search deadline via the SQLite progress handler.

**Frontend.** `modules/maps/placeSearch.js` (API params, link → router query, result normalisation, debounced latest-wins controller with `AbortController`), `modules/maps/placeKind.js` (translated kind labels in `core.placeKind`, used by Maps and Search), `modules/maps/placeIndex.js` (Content Manager status). `Maps.vue` puts **Find a place** at the top of the Tools overlay; picking a result pushes the result's deep link (`router.push`), so the existing deep-link code switches map, centres (`flyTo` when staying on the same map) and shows the labelled marker; on ≤ 768 px the Tools panel collapses. Global search renders `place` hits as their own group with the translated kind.

**Tests.** `places/mvt.rs` and `places/tiles.rs` unit tests (varints, malformed input, fuzzing, Hilbert IDs against the reference values, coordinate round trips at several zooms in all hemispheres, capped decompression, directory parsing). `places/tests.rs` builds real MBTiles and PMTiles files (`places/fixtures.rs`: hand-encoded MVT, gzip tiles and directories, leaf directories, runs): extraction, buffer handling, dedup across zooms, accent-insensitive and alternative-name matching, ranking, hostile FTS input, re-index after replacement, resume after repeated interruption without duplicates, rollback on cancel, disk guard, raster/broken/damaged maps, corrupt tiles, merge across maps, time budget, the worker thread (auto cap, admin build, exclusion, forget) and shutdown. `main.rs` router tests cover the access matrix, `FYR_PLACES=off` and path leaks in search/status. Vitest: `placeSearch.test.js`, `placeIndex.test.js`, place hits in `searchResults.test.js`. Throughput: `cargo test -p server --release -- --ignored places_throughput --nocapture` (on a 4-core x86 dev VM, unthrottled: ~2 900 tiles/s ≈ 110 MB/s of map for basemap-like tiles with few names; ~3 700 tiles/s ≈ 40 000 places/s for name-dense tiles). Demo maps for manual testing: `FYR_PLACES_DEMO_DIR=<maps dir> cargo test -p server -- --ignored write_demo_place_maps`.

## 16. Overview Page and App Shell

**Overview (`pages/Home.vue`).** Built from `/api/status` (`content_count`), `/api/storage` (admins only, as before), the saved location and the shared Board feed. Sections: *Today* (clock, location, sun times and daylight left from `services/locationClock.js`; re-rendered every 15 s), shortcut tiles (Messages only when `boardFeed.enabled`), *Continue reading*, the readiness checklist, and storage (usage bar, low-disk warning under 2 GiB or 5 % free, data directory / per-folder usage / TLS fingerprint / version behind a `<details>`). The checklist and storage are hidden when `isAdminLocked()` (rule 6); guests on an empty server get a short note instead.

**Readiness checklist (`services/readiness.js`).** `buildReadinessChecklist(contentCount, hasLocation)` returns the ordered items `map`, `reference`, `location`, `poi` (optional), `assistant` (optional), each with `done` and a link (`/content?category=<folder>` or `/settings`). Strings live under `home.readiness.<id>.{title,hint,action}`. The section disappears when every item is done. Add new items there, with both locales.

**Sun times.** `calculateSunEventMinutes` returns UTC minutes; `getLocationClock` shifts them by the same longitude-estimated offset as `timeText` (earlier releases printed UTC) and exposes `daylightLeftMinutes` (`daylightLeft()`: 0 outside sunrise–sunset, `null` without a location or during polar day/night).

**Navigation (`App.vue`).** Sticky frosted top bar (`.topbar`) with the menu built from `navItems` (icons from `components/Icon.vue`; admin tools are icon-only with a tooltip and pushed right). 769–1100 px: all items icon-only. ≤ 1440 px: clock hidden. ≤ 768 px: one compact row (logo, search, language) and a fixed bottom tab bar (`bottomItems`: Overview, Maps, Library, Messages or Search when messaging is off) with **More**, which opens the same menu (`#primary-navigation`) as a bottom sheet with a backdrop; route changes and <kbd>Esc</kbd> close it. Fixed elements reserve `env(safe-area-inset-*)`; `.app-container` is padded so content is never hidden behind the bar. The footer version comes from `package.json` at build time (a Vite `define` constant set in `vite.config.js`). `index.html` sets `viewport-fit=cover` so those `env()` insets are non-zero on notched phones. `App.vue` turns the route's `meta.titleKey` into a visually hidden `<h1>` and the document title (`<title> · Fyr`); pages start their own headings below it.

**Design tokens (`src/styles/theme.css`).** Imported once in `main.js`. One dark palette with one accent (lighthouse amber): surfaces `--bg`, `--surface-sunken`, `--surface`, `--surface-2`, `--surface-3`; borders `--border`, `--border-strong`; text `--text`, `--text-muted`, `--text-faint` (all at least 4.5:1 on `--bg`, `--surface` and `--surface-2`); accent `--accent`, `--accent-strong`, `--accent-text` (accent-coloured text/links), `--accent-soft`, `--accent-line`, `--on-accent` (text on accent fills — always pair it with an `--accent` background); semantic `--success`, `--danger` (+ `-soft`), `--info`; shape `--radius-sm/--radius/--radius-lg/--radius-pill`, `--ring`; fonts `--font-sans`, `--font-mono`. Use tokens instead of literal colours in new CSS. Page-local aliases (`--panel`, `--line`, `--muted`, …) in Books, Search, Tools and Messages point at these tokens; never redefine `--text` or `--accent` locally. Reader page colours (`READER_THEME_COLORS`, PDF pages) are deliberately separate.

**Icons (`components/Icon.vue`).** `<Icon name="map" :size="18" />`: 24×24 stroke icons drawn with `currentColor`, shapes after Lucide (ISC). Add new shapes to `ICONS` there; never pass user data to it (it renders the static table with `v-html`). Use icons rather than emoji in UI chrome (search result groups use `KIND_ICONS` names). `theme.css` also defines a global `.visually-hidden` utility.
