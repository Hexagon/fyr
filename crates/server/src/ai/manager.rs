use super::chat_template::ends_in_open_think;
use super::error::ModelError;
use super::language::with_answer_language;
use super::loader::{LoadedModel, ModelLoader, ModelRuntime};
use super::prompt::{defuse_special_tokens, fit_prompt, input_token_budget};
use super::retrieval::{Passage, SourceRef};
use super::types::{ModelHealthResponse, ModelLoadState, ModelRegistryEntry};
use candle_core::Tensor;
use candle_transformers::generation::LogitsProcessor;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, RwLock};
use tokenizers::Tokenizer;
use tracing::{info, warn};
use types::Config;

const CHAT_SYSTEM_PROMPT: &str = "You are Fyr Assistant, an offline help assistant embedded in Fyr — a self-hosted offline content server that provides maps, books (EPUB and ZIM archives), and local AI inference. You run entirely on the user's own device without internet access. Answer in the same language as the user. Be direct, avoid repeating the user's prompt, and do not invent hidden instructions or internal reasoning. If the answer is uncertain, say so briefly.";

/// Prompt tokens fed to the model per forward pass during prefill.
const PREFILL_CHUNK_TOKENS: usize = 256;
/// LFM2's short-convolution layers in Candle only carry state between
/// single-token steps: a multi-token forward starts its convolution from
/// zero padding. Prefilling in one pass keeps prompts up to this size exact
/// (that covers the whole default context window); longer prompts are split
/// and lose two tokens of convolution context at each chunk boundary.
const LFM2_PREFILL_CHUNK_TOKENS: usize = 2048;

/// Shown when generation stops while the model is still inside a hidden
/// `<think>` block, so the user is not left with an empty answer.
const REASONING_EXHAUSTED_NOTICE: &str = "[The model used its whole answer length on reasoning before replying. Try again with a higher maximum answer length.]";

#[derive(Clone, Copy)]
enum PromptFormat {
    ChatMl,
    /// ChatML with an empty `<think></think>` block prefilled in the
    /// assistant turn: the documented way to switch hybrid Qwen3 models to
    /// non-thinking mode.
    ChatMlNoThink,
    Llama3,
    Phi3,
    /// `<start_of_turn>user … <end_of_turn>` turns with a `model` role and
    /// no system role: the system block opens the first user turn.
    Gemma,
}

/// Everything needed to start one streamed inference run.
pub struct InferRequest {
    pub prompt: String,
    pub temperature: f64,
    pub max_tokens: usize,
    pub num_ctx: usize,
    /// Prior turns as `(role, text)`, oldest first.
    pub history: Vec<(String, String)>,
    /// Content catalog summary appended to the system prompt.
    pub app_context: String,
    /// `Some` when library grounding was requested (possibly with no
    /// passages found); `None` keeps the plain assistant behaviour.
    pub library: Option<Vec<Passage>>,
}

/// A started inference run.
pub struct InferStream {
    /// Sources actually included in the prompt (after context budgeting),
    /// numbered as the model was told to cite them. `None` when the library
    /// was not requested.
    pub sources: Option<Vec<SourceRef>>,
    pub tokens: mpsc::Receiver<InferEvent>,
}

/// File in `DATA_DIR` naming the model to load again after a restart.
/// Plain text (one bare filename); never served.
const ACTIVE_MODEL_FILENAME: &str = "assistant-model.txt";

#[derive(Clone)]
pub struct ModelManager {
    config: Arc<Config>,
    loaded: Arc<RwLock<HashMap<String, LoadedModel>>>,
    states: Arc<RwLock<HashMap<String, (ModelLoadState, Option<String>)>>>,
    /// Serializes loads and unloads, so two requests cannot load models side
    /// by side (each needs about three times its file size in RAM).
    load_lock: Arc<tokio::sync::Mutex<()>>,
}

impl ModelManager {
    pub fn new(config: Arc<Config>) -> Self {
        Self {
            config,
            loaded: Arc::new(RwLock::new(HashMap::new())),
            states: Arc::new(RwLock::new(HashMap::new())),
            load_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    fn active_model_path(&self) -> PathBuf {
        self.config.data_dir.join(ACTIVE_MODEL_FILENAME)
    }

    /// The model that was loaded when Fyr last ran, if its file still exists.
    fn read_active_model(&self) -> Option<String> {
        let raw = std::fs::read_to_string(self.active_model_path()).ok()?;
        let filename = raw.trim().to_string();
        if validate_model_filename(&filename).is_err() {
            return None;
        }
        self.config.models_dir().join(&filename).is_file().then_some(filename)
    }

    fn write_active_model(&self, filename: Option<&str>) {
        let path = self.active_model_path();
        let result = match filename {
            Some(name) => std::fs::write(&path, format!("{name}\n")),
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        if let Err(error) = result {
            warn!("Could not update {}: {}", path.display(), error);
        }
    }

    /// Load the model that was loaded before the last shutdown, so the
    /// Assistant works again after a restart or power cut without an admin
    /// visiting the page (guests cannot load models in password mode).
    ///
    /// The marker is removed before loading and written back only on
    /// success: if loading the model kills the process (out of memory), the
    /// next start does not try again.
    pub async fn restore_active_model(&self) {
        let Some(filename) = self.read_active_model() else {
            self.write_active_model(None);
            return;
        };
        self.write_active_model(None);
        info!("Loading assistant model {} (loaded before the last shutdown)", filename);
        match self.load_model(&filename).await {
            Ok(()) => info!("Assistant model {} is ready", filename),
            Err(error) => warn!("Could not load assistant model {} again: {}", filename, error),
        }
    }

    pub async fn list_models(&self) -> Result<Vec<ModelRegistryEntry>, ModelError> {
        let mut entries = Vec::new();
        let models_dir = self.config.models_dir();

        if !models_dir.exists() {
            return Ok(entries);
        }

        let loaded = self.loaded.read().await;
        let states = self.states.read().await;

        for entry in std::fs::read_dir(&models_dir)
            .map_err(|e| ModelError::Internal(format!("read_dir failed: {}", e)))?
        {
            let entry = entry.map_err(|e| ModelError::Internal(e.to_string()))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if !ext.eq_ignore_ascii_case("gguf") {
                continue;
            }

            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

            let loaded_flag = loaded
                .get(&filename)
                .map(|model| model.supports_inference())
                .unwrap_or(false);
            let (state, error) = states
                .get(&filename)
                .cloned()
                .unwrap_or((ModelLoadState::Unloaded, None));

            entries.push(ModelRegistryEntry {
                filename,
                size_bytes,
                loaded: loaded_flag,
                state,
                error,
            });
        }

        entries.sort_by(|a, b| a.filename.cmp(&b.filename));
        Ok(entries)
    }

    pub async fn import_model(&self, filename: &str, source: &str) -> Result<PathBuf, ModelError> {
        validate_model_filename(filename)?;

        let source_dir = match source {
            "inbox" => self.config.inbox_dir(),
            "misc" => self.config.misc_dir(),
            other => {
                return Err(ModelError::ImportFailed(format!(
                    "unsupported source directory: {}",
                    other
                )))
            }
        };

        let source_path = source_dir.join(filename);
        let target_path = self.config.models_dir().join(filename);

        // Validation and the move itself touch the disk (a cross-device move
        // copies the whole multi-gigabyte file), so keep it off the async
        // runtime threads.
        tokio::task::spawn_blocking(move || {
            if !source_path.exists() {
                return Err(ModelError::NotFound(source_path.display().to_string()));
            }

            let mut file = std::fs::File::open(&source_path)
                .map_err(|e| ModelError::ImportFailed(e.to_string()))?;
            let mut magic = [0u8; 4];
            use std::io::Read;
            file.read_exact(&mut magic)
                .map_err(|e| ModelError::InvalidMagic(e.to_string()))?;
            if magic != *b"GGUF" {
                return Err(ModelError::InvalidMagic(source_path.display().to_string()));
            }
            drop(file);

            if source_path == target_path {
                return Ok(target_path);
            }

            std::fs::rename(&source_path, &target_path)
                .or_else(|_| {
                    std::fs::copy(&source_path, &target_path)
                        .map(|_| ())
                        .and_then(|_| std::fs::remove_file(&source_path))
                })
                .map_err(|e| ModelError::ImportFailed(e.to_string()))?;

            Ok(target_path)
        })
        .await
        .map_err(|e| ModelError::Internal(format!("model import task failed: {}", e)))?
    }

    /// Load `filename`, replacing any other loaded model. Only one model is
    /// kept in memory: two would easily exceed the RAM of the small machines
    /// Fyr runs on. Loading an already loaded model is a no-op.
    pub async fn load_model(&self, filename: &str) -> Result<(), ModelError> {
        validate_model_filename(filename)?;
        let model_path = self.config.models_dir().join(filename);
        let _load_guard = self.load_lock.lock().await;

        let already_loaded = self.loaded.read().await.contains_key(filename);
        if already_loaded {
            return Ok(());
        }

        {
            // Free the previous model before reading the next one, so peak
            // memory is one model, not two. A request still answering with
            // the old model keeps its weights until it finishes.
            let mut loaded_models = self.loaded.write().await;
            let mut states = self.states.write().await;
            for previous in loaded_models.keys() {
                info!("Unloading assistant model {} to load {}", previous, filename);
                states.insert(previous.clone(), (ModelLoadState::Unloaded, None));
            }
            loaded_models.clear();
            states.insert(filename.to_string(), (ModelLoadState::Loading, None));
        }
        self.write_active_model(None);

        // Parsing GGUF and materializing quantized weights can take many
        // seconds; run it on the blocking pool so tiles, books and status
        // requests keep being served while a model loads.
        let loaded = tokio::task::spawn_blocking(move || ModelLoader::load(&model_path))
            .await
            .unwrap_or_else(|e| Err(ModelError::Internal(format!("model load task failed: {}", e))));

        match loaded {
            Ok(model) => {
                let supports_inference = model.supports_inference();
                let validation_reason = model.validation_reason();
                {
                    let mut loaded_models = self.loaded.write().await;
                    loaded_models.insert(filename.to_string(), model);
                }
                let mut states = self.states.write().await;
                states.insert(
                    filename.to_string(),
                    (ModelLoadState::Ready, validation_reason),
                );
                if supports_inference {
                    self.write_active_model(Some(filename));
                }
                Ok(())
            }
            Err(err) => {
                let mut states = self.states.write().await;
                states.insert(
                    filename.to_string(),
                    (ModelLoadState::Error, Some(user_facing_model_error(&err))),
                );
                Err(err)
            }
        }
    }

    pub async fn unload_model(&self, filename: &str) {
        let _load_guard = self.load_lock.lock().await;
        let mut loaded = self.loaded.write().await;
        let was_loaded = loaded.remove(filename).is_some();
        let mut states = self.states.write().await;
        states.insert(filename.to_string(), (ModelLoadState::Unloaded, None));
        if was_loaded {
            self.write_active_model(None);
        }
    }

    pub async fn health(&self, filename: &str) -> ModelHealthResponse {
        let loaded = self.loaded.read().await;
        let states = self.states.read().await;

        let loaded_model = loaded.get(filename);
        let (state, error) = states
            .get(filename)
            .cloned()
            .unwrap_or((ModelLoadState::Unloaded, None));

        ModelHealthResponse {
            filename: filename.to_string(),
            loaded: loaded_model
                .map(|model| model.supports_inference())
                .unwrap_or(false),
            state,
            architecture: loaded_model.and_then(|m| m.metadata.architecture.clone()),
            has_tokenizer_metadata: loaded_model
                .map(|m| m.metadata.has_tokenizer_metadata)
                .unwrap_or(false),
            error,
        }
    }

    /// Fail fast with the same errors [`Self::infer_stream`] would return
    /// (`NotLoaded`, or `InferenceFailed` for validation-only models), so
    /// callers can skip expensive preparation such as library retrieval.
    pub async fn ensure_inference_ready(&self, filename: &str) -> Result<(), ModelError> {
        let loaded = self.loaded.read().await;
        let Some(model) = loaded.get(filename) else {
            return Err(ModelError::NotLoaded(filename.to_string()));
        };
        match &model.runtime {
            ModelRuntime::ValidationOnly { reason } => Err(validation_only_error(reason.clone())),
            _ => Ok(()),
        }
    }

    pub async fn infer_stream(&self, filename: &str, request: InferRequest) -> Result<InferStream, ModelError> {
        let loaded = self.loaded.read().await;
        let Some(model) = loaded.get(filename) else {
            return Err(ModelError::NotLoaded(filename.to_string()));
        };

        let runtime = model.runtime.clone();
        let chat_template = model.chat_template.clone();
        let special_tokens = Arc::clone(&model.special_tokens);
        drop(loaded);

        let (tokenizer, prompt_format) = match &runtime {
            ModelRuntime::QuantizedQwen2 { tokenizer, .. } | ModelRuntime::QuantizedLfm2 { tokenizer, .. } => {
                (Arc::clone(tokenizer), PromptFormat::ChatMl)
            }
            ModelRuntime::QuantizedQwen3 {
                tokenizer,
                disable_thinking,
                ..
            } => (
                Arc::clone(tokenizer),
                if *disable_thinking {
                    PromptFormat::ChatMlNoThink
                } else {
                    PromptFormat::ChatMl
                },
            ),
            ModelRuntime::QuantizedGemma3 { tokenizer, .. } => (Arc::clone(tokenizer), PromptFormat::Gemma),
            ModelRuntime::QuantizedLlama { tokenizer, .. } => (Arc::clone(tokenizer), PromptFormat::Llama3),
            ModelRuntime::QuantizedPhi { tokenizer, .. } | ModelRuntime::QuantizedPhi3 { tokenizer, .. } => {
                (Arc::clone(tokenizer), PromptFormat::Phi3)
            }
            ModelRuntime::ValidationOnly { reason } => return Err(validation_only_error(reason.clone())),
        };

        let InferRequest {
            prompt,
            temperature,
            max_tokens,
            num_ctx,
            history,
            app_context,
            library,
        } = request;
        let input_budget = input_token_budget(num_ctx, max_tokens);
        let has_sources = library.as_ref().is_some_and(|passages| !passages.is_empty());
        let prompt = with_answer_language(&prompt, &history, has_sources);

        // Tokenizing the candidate prompts is CPU work; keep it off the async
        // workers like the inference itself.
        let fitted = tokio::task::spawn_blocking(move || {
            // Text from the user's files must not spell out this model's
            // special tokens (`<end_of_turn>`, `[INST]`, ...).
            let app_context = defuse_special_tokens(&app_context, &special_tokens);
            let library = library.map(|passages| {
                passages
                    .into_iter()
                    .map(|passage| Passage {
                        title: defuse_special_tokens(&passage.title, &special_tokens),
                        file: defuse_special_tokens(&passage.file, &special_tokens),
                        text: defuse_special_tokens(&passage.text, &special_tokens),
                        ..passage
                    })
                    .collect::<Vec<_>>()
            });
            let count = |text: &str| {
                tokenizer
                    .encode(text, true)
                    .map(|encoding| encoding.len())
                    .unwrap_or_else(|_| text.len() / 3 + 1)
            };
            let template_failed = std::cell::Cell::new(false);
            let fitted = fit_prompt(
                |hist, system_context| {
                    if let Some(template) = chat_template.as_deref().filter(|_| !template_failed.get()) {
                        match template.render(&system_block(system_context), hist, &prompt) {
                            Ok(text) => return text,
                            Err(error) => {
                                // E.g. a template that only accepts strictly
                                // alternating roles. Use the built-in format
                                // for the whole request.
                                warn!("chat template failed to render ({error}); using the built-in prompt format");
                                template_failed.set(true);
                            }
                        }
                    }
                    format_prompt(hist, &prompt, system_context, prompt_format)
                },
                count,
                &app_context,
                &history,
                library.as_deref(),
                input_budget,
            );
            if template_failed.get() {
                // Candidates rendered before the failure used the template;
                // render the chosen one again in the built-in format.
                return fit_prompt(
                    |hist, system_context| format_prompt(hist, &prompt, system_context, prompt_format),
                    count,
                    &app_context,
                    &history,
                    library.as_deref(),
                    input_budget,
                );
            }
            fitted
        })
        .await
        .map_err(|e| ModelError::Internal(format!("prompt preparation task failed: {}", e)))?;

        let sources = fitted.sources.map(|passages| {
            passages
                .iter()
                .enumerate()
                .map(|(index, passage)| passage.source_ref(index + 1))
                .collect::<Vec<_>>()
        });
        let formatted_prompt = fitted.text;
        let reasoning_prefilled = ends_in_open_think(&formatted_prompt);

        let (tx, rx) = mpsc::channel::<InferEvent>(32);

        match runtime {
            ModelRuntime::QuantizedQwen2 {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |model| model.clear_kv_cache(),
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedQwen3 {
                model,
                tokenizer,
                eos_token_ids,
                ..
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |model| model.clear_kv_cache(),
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedLfm2 {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    LFM2_PREFILL_CHUNK_TOKENS,
                    // No explicit reset needed: attention layers drop their
                    // KV cache when a forward starts at position 0, and the
                    // short-convolution state is overwritten by every
                    // multi-token forward (a chat prompt is never one token).
                    |_| {},
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedGemma3 {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |model| model.clear_kv_cache(),
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedLlama {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |model| model.clear_kv_cache(),
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedPhi {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |_| {},
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::QuantizedPhi3 {
                model,
                tokenizer,
                eos_token_ids,
            } => {
                spawn_quantized_inference(
                    model,
                    tokenizer,
                    eos_token_ids,
                    tx,
                    formatted_prompt,
                    reasoning_prefilled,
                    temperature,
                    max_tokens,
                    input_budget,
                    PREFILL_CHUNK_TOKENS,
                    |_| {},
                    |model, input, index_pos| model.forward(input, index_pos),
                );
            }
            ModelRuntime::ValidationOnly { reason } => {
                return Err(validation_only_error(reason));
            }
        }

        Ok(InferStream { sources, tokens: rx })
    }
}

fn validation_only_error(reason: Option<String>) -> ModelError {
    ModelError::InferenceFailed(
        reason.unwrap_or_else(|| "Inference is not implemented for this loaded model.".to_string()),
    )
}

/// Tracks prefill/decode timing for a single inference run and logs a
/// tokens-per-second summary when the run ends, regardless of which exit
/// path (success, error, or early stop) is taken.
struct InferenceTiming {
    prefill_started: Instant,
    prefill_tokens: usize,
    decode_started: Option<Instant>,
    decode_tokens: usize,
}

impl InferenceTiming {
    fn new() -> Self {
        Self {
            prefill_started: Instant::now(),
            prefill_tokens: 0,
            decode_started: None,
            decode_tokens: 0,
        }
    }

    /// Call once prompt prefill has finished, with the number of tokens that
    /// were prefilled (post context-window trimming).
    fn mark_prefill_done(&mut self, tokens: usize) {
        self.prefill_tokens = tokens;
        self.decode_started = Some(Instant::now());
    }
}

impl Drop for InferenceTiming {
    fn drop(&mut self) {
        let prefill_elapsed = match self.decode_started {
            Some(decode_started) => decode_started.duration_since(self.prefill_started),
            None => self.prefill_started.elapsed(),
        };
        let prefill_tok_s = tokens_per_second(self.prefill_tokens, prefill_elapsed);

        match self.decode_started {
            Some(decode_started) => {
                let decode_elapsed = decode_started.elapsed();
                let decode_tok_s = tokens_per_second(self.decode_tokens, decode_elapsed);
                info!(
                    "AI inference: prefill {} tok in {:.2?} ({:.1} tok/s), decode {} tok in {:.2?} ({:.1} tok/s)",
                    self.prefill_tokens,
                    prefill_elapsed,
                    prefill_tok_s,
                    self.decode_tokens,
                    decode_elapsed,
                    decode_tok_s,
                );
            }
            None => {
                info!(
                    "AI inference aborted during prompt prefill: {} tok in {:.2?} ({:.1} tok/s)",
                    self.prefill_tokens, prefill_elapsed, prefill_tok_s,
                );
            }
        }
    }
}

/// Accept only a bare `.gguf` filename: no directory components, no `..`,
/// so model operations can never reach outside the models/inbox folders.
fn validate_model_filename(filename: &str) -> Result<(), ModelError> {
    let is_bare_name = std::path::Path::new(filename)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name == filename)
        .unwrap_or(false);
    if !is_bare_name || filename.contains('\\') {
        return Err(ModelError::InvalidFilename(filename.to_string()));
    }
    if !filename.to_ascii_lowercase().ends_with(".gguf") {
        return Err(ModelError::InvalidExtension(filename.to_string()));
    }
    Ok(())
}

fn tokens_per_second(tokens: usize, elapsed: Duration) -> f64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 {
        0.0
    } else {
        tokens as f64 / secs
    }
}

/// One item of an inference stream.
#[derive(Clone, Debug, PartialEq)]
pub enum InferEvent {
    /// Another request holds the model; this one waits for it to finish.
    /// Sent at most once, before any token.
    Waiting,
    /// Streamed text (answer, reasoning tags, or an error message).
    Token(String),
    /// Generation stopped at `max_tokens` instead of the model ending its
    /// reply, so the answer is probably cut off. Sent last, at most once.
    LengthLimit,
}

/// How often a request waiting for the model checks whether its client is
/// still connected.
const MODEL_WAIT_POLL: Duration = Duration::from_millis(50);

/// True when the client dropped the stream (closed tab, lost connection).
/// Inference stops at the next prefill chunk or token so the model lock is
/// released for the next request instead of computing an answer nobody reads.
fn client_disconnected(tx: &mpsc::Sender<InferEvent>) -> bool {
    if tx.is_closed() {
        info!("client disconnected, inference cancelled");
        true
    } else {
        false
    }
}

/// Lock the model for one request. While another request holds it, the client
/// is told once ([`InferEvent::Waiting`]) and the wait ends early if the client
/// disconnects, so abandoned requests never queue up behind a busy model.
fn acquire_model<'a, M>(
    model: &'a std::sync::Mutex<M>,
    tx: &mpsc::Sender<InferEvent>,
) -> Option<std::sync::MutexGuard<'a, M>> {
    let mut notified = false;
    loop {
        match model.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                let _ = tx.blocking_send(InferEvent::Token("Model lock poisoned during inference.".to_string()));
                return None;
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                if !notified {
                    notified = true;
                    let _ = tx.blocking_send(InferEvent::Waiting);
                }
                if client_disconnected(tx) {
                    return None;
                }
                std::thread::sleep(MODEL_WAIT_POLL);
            }
        }
    }
}

fn spawn_quantized_inference<M, FReset, FForward>(
    model: Arc<std::sync::Mutex<M>>,
    tokenizer: Arc<Tokenizer>,
    eos_token_ids: Vec<u32>,
    tx: mpsc::Sender<InferEvent>,
    formatted_prompt: String,
    // The prompt ends inside an opened `<think>` block.
    reasoning_prefilled: bool,
    temperature: f64,
    max_tokens: usize,
    // Prompt token budget (num_ctx minus the reserved output room); the
    // tail-trim below is a last resort after `fit_prompt`.
    input_budget: usize,
    prefill_chunk_tokens: usize,
    reset_cache: FReset,
    forward: FForward,
) -> tokio::task::JoinHandle<()>
where
    M: Send + 'static,
    FReset: Fn(&mut M) + Send + 'static,
    FForward: Fn(&mut M, &Tensor, usize) -> candle_core::Result<Tensor> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let send_error = |message: String, tx: &mpsc::Sender<InferEvent>| {
            let _ = tx.blocking_send(InferEvent::Token(message));
        };

        let encoding = match tokenizer.encode(formatted_prompt, true) {
            Ok(encoding) => encoding,
            Err(error) => {
                send_error(format!("Tokenizer error: {error}"), &tx);
                return;
            }
        };

        let mut token_ids = trim_context_window(encoding.get_ids(), input_budget);
        if token_ids.is_empty() {
            send_error("Tokenizer produced no input tokens.".to_string(), &tx);
            return;
        }

        // Logged via Drop regardless of which return path is taken below, so
        // slow/failed runs still surface prefill and decode tok/s for
        // performance debugging (see AGENTS.md CPU optimization notes).
        let mut timing = InferenceTiming::new();

        let Some(mut model) = acquire_model(&model, &tx) else {
            return;
        };
        if client_disconnected(&tx) {
            return;
        }

        reset_cache(&mut model);

        let device = candle_core::Device::Cpu;
        let seed = 42;
        let mut sampler = LogitsProcessor::new(seed, Some(temperature), None);
        let mut index_pos = 0usize;
        let mut generated_ids: Vec<u32> = Vec::new();
        let mut emitted_len = 0usize;
        let mut last_logits = None;
        let mut think_filter = ThinkFilter::new(&tokenizer, reasoning_prefilled);
        let mut reasoning_ids: Vec<u32> = Vec::new();
        let mut reasoning_text = String::new();
        let mut answer_text = String::new();

        // Prefill the KV cache in chunks to avoid very large one-shot tensors/masks on long prompts.
        for chunk in token_ids.chunks(prefill_chunk_tokens.max(1)) {
            if client_disconnected(&tx) {
                return;
            }
            let input = match Tensor::new(chunk, &device).and_then(|tensor| tensor.unsqueeze(0)) {
                Ok(tensor) => tensor,
                Err(error) => {
                    send_error(format!("Tensor setup failed: {error}"), &tx);
                    return;
                }
            };

            let logits = match forward(&mut model, &input, index_pos) {
                Ok(logits) => logits,
                Err(error) => {
                    send_error(format!("Inference failed: {error}"), &tx);
                    return;
                }
            };

            last_logits = Some(match logits.squeeze(0) {
                Ok(logits) => logits,
                Err(_) => logits,
            });

            index_pos += chunk.len();
        }

        timing.mark_prefill_done(token_ids.len());

        let mut reached_length_limit = true;
        for _ in 0..max_tokens {
            // A delta is not sent for every token (reasoning tags, partial
            // UTF-8), so a failed send alone would notice a disconnect late.
            if client_disconnected(&tx) {
                return;
            }
            let Some(logits) = last_logits.take() else {
                send_error("Inference failed: no logits available after prompt prefill.".to_string(), &tx);
                return;
            };

            let next_token = match sampler.sample(&logits) {
                Ok(token) => token,
                Err(error) => {
                    send_error(format!("Sampling failed: {error}"), &tx);
                    return;
                }
            };

            if eos_token_ids.contains(&next_token) {
                reached_length_limit = false;
                break;
            }

            timing.decode_tokens += 1;
            token_ids.push(next_token);

            if is_repeating(&token_ids) {
                reached_length_limit = false;
                break;
            }

            let target = match think_filter.accept(next_token) {
                ThinkRoute::Reasoning => Some((&mut reasoning_ids, &mut reasoning_text)),
                ThinkRoute::Answer => Some((&mut generated_ids, &mut answer_text)),
                ThinkRoute::Tag => None,
            };
            if let Some((ids, text)) = target {
                ids.push(next_token);
                match tokenizer.decode(ids, true) {
                    Ok(decoded) => *text = decoded,
                    Err(error) => {
                        send_error(format!("Decode failed: {error}"), &tx);
                        return;
                    }
                }
            }

            let stop_at = first_role_marker_index(&answer_text);
            let stream_text = compose_stream_text(
                &think_filter,
                &reasoning_text,
                &answer_text[..stop_at.unwrap_or(answer_text.len())],
            );

            if stream_text.len() > emitted_len && stream_text.is_char_boundary(emitted_len) {
                let delta = &stream_text[emitted_len..];
                if tx.blocking_send(InferEvent::Token(delta.to_string())).is_err() {
                    info!("client disconnected, inference cancelled");
                    return;
                }
                emitted_len = stream_text.len();
            }

            if stop_at.is_some() {
                reached_length_limit = false;
                break;
            }

            let input = match Tensor::new(&[next_token], &device).and_then(|tensor| tensor.unsqueeze(0)) {
                Ok(tensor) => tensor,
                Err(error) => {
                    send_error(format!("Tensor setup failed: {error}"), &tx);
                    return;
                }
            };

            let logits = match forward(&mut model, &input, index_pos) {
                Ok(logits) => logits,
                Err(error) => {
                    send_error(format!("Inference failed: {error}"), &tx);
                    return;
                }
            };

            last_logits = Some(match logits.squeeze(0) {
                Ok(logits) => logits,
                Err(_) => logits,
            });
            index_pos += 1;
        }

        if think_filter.in_reasoning() {
            let _ = tx.blocking_send(InferEvent::Token(format!("</think>{REASONING_EXHAUSTED_NOTICE}")));
        } else if reached_length_limit {
            let _ = tx.blocking_send(InferEvent::LengthLimit);
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ThinkState {
    Start,
    Reasoning,
    Answer,
}

/// Where a generated token goes in the streamed reply.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ThinkRoute {
    Reasoning,
    Answer,
    /// A `<think>`/`</think>` token itself.
    Tag,
}

/// Tracks a leading `<think>…</think>` reasoning block by token id.
///
/// GGUF tokenizers mark `<think>`/`</think>` as special tokens, so
/// `decode(.., true)` drops the tags and the reasoning would read as part of
/// the answer. The stream re-adds them as text (see [`compose_stream_text`])
/// so the Assistant page can fold the reasoning into its Thinking block. A
/// block is only recognised at the start of the reply, where reasoning
/// models put it.
struct ThinkFilter {
    open: Option<u32>,
    close: Option<u32>,
    state: ThinkState,
    saw_reasoning: bool,
}

impl ThinkFilter {
    fn new(tokenizer: &Tokenizer, reasoning_prefilled: bool) -> Self {
        Self::from_ids(tokenizer.token_to_id("<think>"), tokenizer.token_to_id("</think>"))
            .with_prefilled_reasoning(reasoning_prefilled)
    }

    /// The prompt already opened the `<think>` block (the model's chat
    /// template does that for some reasoning models), so generation starts
    /// inside the reasoning.
    fn with_prefilled_reasoning(mut self, prefilled: bool) -> Self {
        if prefilled && self.close.is_some() {
            self.state = ThinkState::Reasoning;
            self.saw_reasoning = true;
        }
        self
    }

    fn from_ids(open: Option<u32>, close: Option<u32>) -> Self {
        Self {
            open,
            close,
            state: ThinkState::Start,
            saw_reasoning: false,
        }
    }

    fn accept(&mut self, token: u32) -> ThinkRoute {
        let is_open = self.open == Some(token);
        let is_close = self.close == Some(token);
        match self.state {
            ThinkState::Start if is_open && self.close.is_some() => {
                self.state = ThinkState::Reasoning;
                self.saw_reasoning = true;
                ThinkRoute::Tag
            }
            ThinkState::Reasoning if is_close => {
                self.state = ThinkState::Answer;
                ThinkRoute::Tag
            }
            ThinkState::Reasoning => ThinkRoute::Reasoning,
            _ => {
                self.state = ThinkState::Answer;
                // A stray tag is never part of the answer.
                if is_open || is_close {
                    ThinkRoute::Tag
                } else {
                    ThinkRoute::Answer
                }
            }
        }
    }

    fn in_reasoning(&self) -> bool {
        self.state == ThinkState::Reasoning
    }
}

/// The text streamed so far: the reasoning wrapped in literal `<think>` tags
/// (closed once the model closes it) followed by the answer. Grows only by
/// appending, so the caller can send the new suffix as the next delta.
fn compose_stream_text(filter: &ThinkFilter, reasoning: &str, answer: &str) -> String {
    if !filter.saw_reasoning {
        return answer.to_string();
    }
    let mut text = format!("<think>{reasoning}");
    if !filter.in_reasoning() {
        text.push_str("</think>");
        // The answer after a reasoning block starts with blank lines.
        text.push_str(answer.trim_start());
    }
    text
}

fn user_facing_model_error(error: &ModelError) -> String {
    let message = error.to_string();

    if message.contains("unknown dtype") {
        return "Unsupported GGUF tensor format in this model. It likely needs a newer runtime than the current Candle backend.".to_string();
    }

    if let Some(first_line) = message.lines().next() {
        return first_line.trim().to_string();
    }

    message
}

#[cfg(test)]
fn format_chat_prompt(history: &[(String, String)], prompt: &str, app_context: &str) -> String {
    format_prompt(history, prompt, app_context, PromptFormat::ChatMl)
}

/// Fyr's system prompt followed by the catalog and library context.
fn system_block(app_context: &str) -> String {
    if app_context.is_empty() {
        CHAT_SYSTEM_PROMPT.to_string()
    } else {
        format!("{}\n\n{}", CHAT_SYSTEM_PROMPT, app_context)
    }
}

fn format_prompt(
    history: &[(String, String)],
    prompt: &str,
    app_context: &str,
    prompt_format: PromptFormat,
) -> String {
    let system_block = system_block(app_context);

    match prompt_format {
        PromptFormat::ChatMl => format_chatml_prompt(history, prompt, &system_block),
        PromptFormat::ChatMlNoThink => {
            let mut output = format_chatml_prompt(history, prompt, &system_block);
            output.push_str("<think>\n\n</think>\n\n");
            output
        }
        PromptFormat::Llama3 => format_llama3_prompt(history, prompt, &system_block),
        PromptFormat::Phi3 => format_phi3_prompt(history, prompt, &system_block),
        PromptFormat::Gemma => format_gemma_prompt(history, prompt, &system_block),
    }
}

fn format_chatml_prompt(history: &[(String, String)], prompt: &str, system_block: &str) -> String {
    let mut output = format!(
        "<|im_start|>system\n{}\n<|im_end|>\n",
        system_block
    );

    for (role, text) in history {
        let role_tag = match role.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        output.push_str(&format!(
            "<|im_start|>{}\n{}\n<|im_end|>\n",
            role_tag,
            text.trim()
        ));
    }

    output.push_str(&format!(
        "<|im_start|>user\n{}\n<|im_end|>\n<|im_start|>assistant\n",
        prompt.trim()
    ));

    output
}

fn format_llama3_prompt(history: &[(String, String)], prompt: &str, system_block: &str) -> String {
    let mut output = String::from("<|begin_of_text|>");
    output.push_str(&format!(
        "<|start_header_id|>system<|end_header_id|>\n\n{}<|eot_id|>",
        system_block
    ));

    for (role, text) in history {
        let role_tag = match role.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        output.push_str(&format!(
            "<|start_header_id|>{}<|end_header_id|>\n\n{}<|eot_id|>",
            role_tag,
            text.trim()
        ));
    }

    output.push_str(&format!(
        "<|start_header_id|>user<|end_header_id|>\n\n{}<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n",
        prompt.trim()
    ));

    output
}

fn format_phi3_prompt(history: &[(String, String)], prompt: &str, system_block: &str) -> String {
    let mut output = format!("<|system|>\n{}\n<|end|>\n", system_block);

    for (role, text) in history {
        let role_tag = match role.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        output.push_str(&format!("<|{}|>\n{}\n<|end|>\n", role_tag, text.trim()));
    }

    output.push_str(&format!(
        "<|user|>\n{}\n<|end|>\n<|assistant|>\n",
        prompt.trim()
    ));

    output
}

/// Gemma's chat format: the system block opens the first user turn, as
/// Gemma's own template does. The tokenizer adds `<bos>` itself.
fn format_gemma_prompt(history: &[(String, String)], prompt: &str, system_block: &str) -> String {
    let system = system_block.trim();
    let mut pending_system = !system.is_empty();
    let mut output = String::new();
    let turns = history
        .iter()
        .map(|(role, text)| (if role == "assistant" { "model" } else { "user" }, text.as_str()))
        .chain(std::iter::once(("user", prompt)));
    for (role, text) in turns {
        let text = text.trim();
        if role == "user" && pending_system {
            pending_system = false;
            output.push_str(&format!("<start_of_turn>user\n{system}\n\n{text}<end_of_turn>\n"));
        } else {
            output.push_str(&format!("<start_of_turn>{role}\n{text}<end_of_turn>\n"));
        }
    }
    output.push_str("<start_of_turn>model\n");
    output
}

fn first_role_marker_index(text: &str) -> Option<usize> {
    // Text-style role prefixes that are only valid at line start
    const LINE_MARKERS: [&str; 8] = [
        "ASSISTENT:",
        "ANVÄNDARE:",
        "ASSISTANT:",
        "USER:",
        "\nASSISTENT:",
        "\nANVÄNDARE:",
        "\nASSISTANT:",
        "\nUSER:",
    ];
    // ChatML control tokens – stop at any position in the output
    const CONTROL_MARKERS: [&str; 10] = [
        "<start_of_turn>",
        "<end_of_turn>",
        "<|im_start|>",
        "<|im_end|>",
        "<|start_header_id|>",
        "<|end_header_id|>",
        "<|eot_id|>",
        "<|user|>",
        "<|assistant|>",
        "<|end|>",
    ];

    let line_stop = LINE_MARKERS
        .iter()
        .filter_map(|marker| {
            text.match_indices(marker).find_map(|(index, _)| {
                if index == 0 || text.as_bytes().get(index.saturating_sub(1)) == Some(&b'\n') {
                    Some(index)
                } else {
                    None
                }
            })
        })
        .min();

    let chatml_stop = CONTROL_MARKERS
        .iter()
        .filter_map(|marker| text.find(marker))
        .min();

    match (line_stop, chatml_stop) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// Return true if the tail of `tokens` shows a repetition loop.
///
/// Specifically: if the last `WINDOW` tokens are identical to the `WINDOW`
/// tokens immediately before them, the model is stuck repeating itself.
fn is_repeating(tokens: &[u32]) -> bool {
    const WINDOW: usize = 32;
    if tokens.len() < WINDOW * 2 {
        return false;
    }
    let n = tokens.len();
    tokens[n - WINDOW * 2..n - WINDOW] == tokens[n - WINDOW..]
}

fn trim_context_window(tokens: &[u32], num_ctx: usize) -> Vec<u32> {
    if tokens.len() <= num_ctx {
        return tokens.to_vec();
    }

    tokens[tokens.len() - num_ctx..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::{
        first_role_marker_index, format_chat_prompt, format_prompt, is_repeating,
        trim_context_window, validate_model_filename, compose_stream_text, PromptFormat, ThinkFilter,
        ThinkRoute,
    };
    use crate::ai::error::ModelError;
    use crate::ai::types::ModelLoadState;

    // --- format_chat_prompt ---

    #[test]
    fn validate_model_filename_accepts_bare_gguf_names() {
        assert!(validate_model_filename("qwen2.5-1.5b-instruct-q4_k_m.gguf").is_ok());
        assert!(validate_model_filename("Model.GGUF").is_ok());
    }

    #[test]
    fn validate_model_filename_rejects_path_components() {
        for name in ["../escape.gguf", "nested/model.gguf", "..\\escape.gguf", "/abs/model.gguf", "..", ""] {
            assert!(
                matches!(validate_model_filename(name), Err(ModelError::InvalidFilename(_))),
                "expected {name:?} to be rejected as an invalid filename"
            );
        }
    }

    #[test]
    fn validate_model_filename_rejects_non_gguf() {
        assert!(matches!(
            validate_model_filename("notes.txt"),
            Err(ModelError::InvalidExtension(_))
        ));
    }

    #[test]
    fn format_chat_prompt_single_turn_has_no_history() {
        let result = format_chat_prompt(&[], "Hello?", "");
        assert!(result.contains("<|im_start|>user\nHello?\n<|im_end|>"));
        assert!(result.ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn format_chat_prompt_includes_history_turns() {
        let history = vec![
            ("user".to_string(), "Hi".to_string()),
            ("assistant".to_string(), "Hello!".to_string()),
        ];
        let result = format_chat_prompt(&history, "How are you?", "");
        assert!(result.contains("<|im_start|>user\nHi\n<|im_end|>"));
        assert!(result.contains("<|im_start|>assistant\nHello!\n<|im_end|>"));
        assert!(result.contains("<|im_start|>user\nHow are you?\n<|im_end|>"));
        assert!(result.ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn format_chat_prompt_unknown_role_defaults_to_user() {
        let history = vec![("system".to_string(), "ignored".to_string())];
        let result = format_chat_prompt(&history, "Hello", "");
        assert!(result.contains("<|im_start|>user\nignored\n<|im_end|>"));
    }

    #[test]
    fn format_chat_prompt_embeds_app_context_in_system_block() {
        let ctx = "Current local content library:\n- Maps (1): world.pmtiles";
        let result = format_chat_prompt(&[], "What maps are loaded?", ctx);
        assert!(result.contains(ctx));
        assert!(result.starts_with("<|im_start|>system\n"));
        assert!(result.ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn format_chat_prompt_empty_app_context_omits_extra_newline() {
        let without = format_chat_prompt(&[], "Hi", "");
        let with_ctx = format_chat_prompt(&[], "Hi", "Context: something");
        // With context must be longer
        assert!(with_ctx.len() > without.len());
        // Without context should not contain double-newline separator
        assert!(!without.contains("\n\nCurrent"));
    }

    #[test]
    fn format_llama_prompt_uses_llama3_headers() {
        let result = format_prompt(&[], "Hello", "", PromptFormat::Llama3);
        assert!(result.starts_with("<|begin_of_text|><|start_header_id|>system<|end_header_id|>"));
        assert!(result.contains("<|start_header_id|>user<|end_header_id|>\n\nHello<|eot_id|>"));
        assert!(result.ends_with("<|start_header_id|>assistant<|end_header_id|>\n\n"));
    }

    #[test]
    fn format_phi_prompt_uses_phi_chat_tags() {
        let history = vec![("assistant".to_string(), "Hi back".to_string())];
        let result = format_prompt(&history, "Hello", "", PromptFormat::Phi3);
        assert!(result.starts_with("<|system|>\n"));
        assert!(result.contains("<|assistant|>\nHi back\n<|end|>"));
        assert!(result.ends_with("<|assistant|>\n"));
    }

    #[test]
    fn format_gemma_prompt_merges_system_into_first_user_turn() {
        let history = vec![
            ("user".to_string(), "Hi".to_string()),
            ("assistant".to_string(), "Hello!".to_string()),
        ];
        let result = format_prompt(&history, "Thanks", "", PromptFormat::Gemma);
        assert!(result.starts_with("<start_of_turn>user\nYou are Fyr Assistant"));
        assert!(result.contains("\n\nHi<end_of_turn>\n<start_of_turn>model\nHello!<end_of_turn>\n"));
        assert!(result.ends_with("<start_of_turn>user\nThanks<end_of_turn>\n<start_of_turn>model\n"));
        assert_eq!(result.matches("You are Fyr Assistant").count(), 1);
        assert!(!result.contains("system"));
    }

    #[test]
    fn format_chatml_no_think_prefills_empty_think_block() {
        let history = vec![("assistant".to_string(), "Earlier answer".to_string())];
        let result = format_prompt(&history, "Hello", "", PromptFormat::ChatMlNoThink);
        assert!(result.starts_with("<|im_start|>system\n"));
        assert!(result.contains("<|im_start|>assistant\nEarlier answer\n<|im_end|>"));
        assert!(result.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
        let plain = format_prompt(&history, "Hello", "", PromptFormat::ChatMl);
        assert!(!plain.contains("<think>"));
    }

    // --- ThinkFilter ---

    const OPEN: u32 = 900;
    const CLOSE: u32 = 901;

    fn routes(filter: &mut ThinkFilter, tokens: &[u32]) -> Vec<ThinkRoute> {
        tokens.iter().map(|t| filter.accept(*t)).collect()
    }

    #[test]
    fn think_filter_routes_leading_reasoning_block() {
        use ThinkRoute::*;
        let mut filter = ThinkFilter::from_ids(Some(OPEN), Some(CLOSE));
        assert_eq!(
            routes(&mut filter, &[OPEN, 1, 2, CLOSE, 3]),
            vec![Tag, Reasoning, Reasoning, Tag, Answer]
        );
        assert!(!filter.in_reasoning());
        assert_eq!(
            compose_stream_text(&filter, "plan", "\n\nHello"),
            "<think>plan</think>Hello"
        );
    }

    #[test]
    fn think_filter_streams_open_block_while_reasoning() {
        let mut filter = ThinkFilter::from_ids(Some(OPEN), Some(CLOSE));
        routes(&mut filter, &[OPEN, 1]);
        assert!(filter.in_reasoning());
        assert_eq!(compose_stream_text(&filter, "partial", ""), "<think>partial");
    }

    #[test]
    fn think_filter_passes_plain_answers_and_drops_stray_tags() {
        use ThinkRoute::*;
        let mut filter = ThinkFilter::from_ids(Some(OPEN), Some(CLOSE));
        assert_eq!(routes(&mut filter, &[1, OPEN, 2, CLOSE]), vec![Answer, Tag, Answer, Tag]);
        assert_eq!(compose_stream_text(&filter, "", "  Hi"), "  Hi");
    }

    #[test]
    fn think_filter_starts_in_reasoning_when_template_opened_the_block() {
        let mut filter = ThinkFilter::from_ids(Some(10), Some(11)).with_prefilled_reasoning(true);
        assert!(filter.in_reasoning());
        assert_eq!(
            routes(&mut filter, &[1, 2, 11, 3]),
            vec![ThinkRoute::Reasoning, ThinkRoute::Reasoning, ThinkRoute::Tag, ThinkRoute::Answer]
        );
        assert_eq!(compose_stream_text(&filter, "plan", "\n\nHello"), "<think>plan</think>Hello");
        let inert = ThinkFilter::from_ids(None, None).with_prefilled_reasoning(true);
        assert!(!inert.in_reasoning(), "no closing token, nothing to fold");
    }

    #[test]
    fn think_filter_is_inert_without_think_tokens() {
        let mut filter = ThinkFilter::from_ids(None, None);
        assert!(routes(&mut filter, &[OPEN, 1, CLOSE]).iter().all(|r| *r == ThinkRoute::Answer));
    }

    // --- first_role_marker_index ---

    #[test]
    fn role_marker_detects_user_at_start_of_line() {
        let text = "Hello\nUSER: oops";
        assert_eq!(first_role_marker_index(text), Some(6));
    }

    #[test]
    fn role_marker_ignores_inline_user() {
        // "USER:" not at a line boundary should be ignored
        let text = "Some text USER: more text";
        assert_eq!(first_role_marker_index(text), None);
    }

    #[test]
    fn role_marker_detects_chatml_anywhere() {
        let text = "Hello<|im_end|>World";
        assert_eq!(first_role_marker_index(text), Some(5));
    }

    #[test]
    fn role_marker_detects_im_start_anywhere() {
        let text = "Partial response<|im_start|>user";
        assert_eq!(first_role_marker_index(text), Some(16));
    }

    #[test]
    fn role_marker_detects_llama_control_tokens() {
        let text = "Visible text<|eot_id|><|start_header_id|>assistant";
        assert_eq!(first_role_marker_index(text), Some(12));
    }

    #[test]
    fn role_marker_detects_phi_control_tokens() {
        let text = "Visible text<|assistant|>";
        assert_eq!(first_role_marker_index(text), Some(12));
    }

    #[test]
    fn role_marker_returns_none_for_clean_text() {
        assert_eq!(first_role_marker_index("Just a normal response."), None);
    }

    // --- is_repeating ---

    #[test]
    fn repetition_not_detected_when_short() {
        let tokens: Vec<u32> = (0..10).collect();
        assert!(!is_repeating(&tokens));
    }

    #[test]
    fn repetition_detected_when_window_repeats() {
        let mut tokens: Vec<u32> = (0..32).collect();
        let repeat: Vec<u32> = tokens.clone();
        tokens.extend_from_slice(&repeat);
        assert!(is_repeating(&tokens));
    }

    #[test]
    fn repetition_not_detected_for_varied_tokens() {
        let tokens: Vec<u32> = (0..64).collect();
        assert!(!is_repeating(&tokens));
    }

    // --- prompt assembly with library sources ---

    fn sample_sources() -> Vec<crate::ai::retrieval::Passage> {
        vec![
            crate::ai::retrieval::Passage {
                title: "Gustav Vasa".into(),
                file: "wikipedia_sv.zim".into(),
                zim_path: Some("Gustav_Vasa".into()),
                query: String::new(),
                text: "Gustav Vasa var kung av Sverige 1523–1560.".into(),
                score: 2.0,
            },
            crate::ai::retrieval::Passage {
                title: "Survival Guide › Water".into(),
                file: "survival.md".into(),
                zim_path: None,
                query: "boil water".into(),
                text: "Boil water for one minute.".into(),
                score: 1.0,
            },
        ]
    }

    #[test]
    fn prompt_with_sources_numbers_them_in_every_template() {
        let sources = sample_sources();
        for format in [
            PromptFormat::ChatMl,
            PromptFormat::ChatMlNoThink,
            PromptFormat::Llama3,
            PromptFormat::Phi3,
            PromptFormat::Gemma,
        ] {
            let context = crate::ai::prompt::compose_system_context("Catalog", Some(&sources));
            let prompt = format_prompt(&[], "Vem var Gustav Vasa?", &context, format);
            let system_end = prompt.find("Vem var Gustav Vasa?").unwrap();
            let system = &prompt[..system_end];
            assert!(system.contains("[1] Gustav Vasa — wikipedia_sv.zim\nGustav Vasa var kung"));
            assert!(system.contains("[2] Survival Guide › Water — survival.md"));
            assert!(system.contains("square brackets"));
            assert!(system.contains("Catalog"));
        }
    }

    #[test]
    fn fit_prompt_with_real_template_keeps_question_and_sources() {
        let sources = sample_sources();
        let count = |text: &str| text.split_whitespace().count();
        let fitted = crate::ai::prompt::fit_prompt(
            |hist, ctx| format_prompt(hist, "Who was Gustav Vasa?", ctx, PromptFormat::ChatMl),
            count,
            "",
            &[("user".to_string(), "earlier question".to_string())],
            Some(&sources),
            4096,
        );
        assert_eq!(fitted.sources.as_ref().map(Vec::len), Some(2));
        assert_eq!(fitted.history_used, 1);
        assert!(fitted.text.ends_with("<|im_start|>assistant\n"));
        assert!(fitted.text.contains("[2] Survival Guide"));
        let refs: Vec<_> = fitted.sources.unwrap().iter().enumerate().map(|(i, p)| p.source_ref(i + 1)).collect();
        assert_eq!(refs[0].link, "/books?file=wikipedia_sv.zim&path=Gustav_Vasa");
        assert_eq!(refs[1].link, "/books?file=survival.md&q=boil%20water");
    }

    #[tokio::test]
    async fn unloaded_model_reports_not_loaded_before_any_work() {
        let dir = std::env::temp_dir().join(format!("fyr-manager-tests-{}", uuid::Uuid::new_v4()));
        let manager = super::ModelManager::new(std::sync::Arc::new(types::Config::default_with_data_dir(&dir)));
        assert!(matches!(
            manager.ensure_inference_ready("missing.gguf").await,
            Err(ModelError::NotLoaded(_))
        ));
        let request = super::InferRequest {
            prompt: "hi".into(),
            temperature: 0.2,
            max_tokens: 16,
            num_ctx: 512,
            history: Vec::new(),
            app_context: String::new(),
            library: Some(sample_sources()),
        };
        assert!(matches!(
            manager.infer_stream("missing.gguf", request).await,
            Err(ModelError::NotLoaded(_))
        ));
    }

    #[tokio::test]
    async fn restore_drops_marker_for_missing_or_broken_model() {
        let dir = std::env::temp_dir().join(format!("fyr-manager-tests-{}", uuid::Uuid::new_v4()));
        let config = types::Config::default_with_data_dir(&dir);
        std::fs::create_dir_all(config.models_dir()).unwrap();
        let marker = dir.join(super::ACTIVE_MODEL_FILENAME);
        let manager = super::ModelManager::new(std::sync::Arc::new(config.clone()));

        // Nothing recorded: nothing happens.
        manager.restore_active_model().await;
        assert!(!marker.exists());

        // The recorded model was deleted.
        std::fs::write(&marker, "gone.gguf\n").unwrap();
        manager.restore_active_model().await;
        assert!(!marker.exists());

        // Not a plain filename.
        std::fs::write(&marker, "../escape.gguf\n").unwrap();
        manager.restore_active_model().await;
        assert!(!marker.exists());

        // The model fails to load (here: not a GGUF file). The marker stays
        // removed, so a model that cannot load is not retried on every start.
        std::fs::write(config.models_dir().join("broken.gguf"), b"not a gguf").unwrap();
        std::fs::write(&marker, "broken.gguf\n").unwrap();
        manager.restore_active_model().await;
        assert!(!marker.exists());
        assert!(matches!(manager.health("broken.gguf").await.state, ModelLoadState::Error));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_context_window_keeps_tail_when_prompt_exceeds_limit() {
        let tokens: Vec<u32> = (0..10).collect();
        assert_eq!(trim_context_window(&tokens, 4), vec![6, 7, 8, 9]);
    }

    #[test]
    fn trim_context_window_keeps_full_prompt_when_under_limit() {
        let tokens: Vec<u32> = (0..4).collect();
        assert_eq!(trim_context_window(&tokens, 8), tokens);
    }

    // --- Client disconnect cancels inference (#100) ---

    mod cancellation {
        use super::super::{spawn_quantized_inference, InferEvent};
        use candle_core::Tensor;
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        use tokenizers::models::wordlevel::WordLevel;
        use tokenizers::pre_tokenizers::whitespace::Whitespace;
        use tokenizers::Tokenizer;
        use tokio::sync::mpsc;

        struct Dummy;

        fn tokenizer() -> Arc<Tokenizer> {
            let vocab: HashMap<String, u32> =
                [("a", 0), ("b", 1), ("<unk>", 2)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let model = WordLevel::builder().vocab(vocab.into_iter().collect()).unk_token("<unk>".to_string()).build().unwrap();
            let mut tokenizer = Tokenizer::new(model);
            tokenizer.with_pre_tokenizer(Some(Whitespace {}));
            Arc::new(tokenizer)
        }

        /// Runs inference on a dummy model whose forward call number `pause_at`
        /// waits for `go`; returns the forward call counter.
        fn run(
            model: Arc<Mutex<Dummy>>,
            tx: mpsc::Sender<InferEvent>,
            prompt_tokens: usize,
            chunk: usize,
            pause_at: usize,
            go: std::sync::mpsc::Receiver<()>,
        ) -> (Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
            let calls = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&calls);
            let go = Mutex::new(go);
            let prompt = vec!["a"; prompt_tokens].join(" ");
            let handle = spawn_quantized_inference(
                model,
                tokenizer(),
                vec![],
                tx,
                prompt,
                false,
                0.0,
                64,
                4096,
                chunk,
                |_| {},
                move |_, _, _| {
                    let call = counter.fetch_add(1, Ordering::SeqCst) + 1;
                    if call == pause_at {
                        let _ = go.lock().unwrap().recv();
                    }
                    Tensor::zeros((1, 3), candle_core::DType::F32, &candle_core::Device::Cpu)
                },
            );
            (calls, handle)
        }

        #[tokio::test]
        async fn closed_stream_never_runs_the_model() {
            let (tx, rx) = mpsc::channel(32);
            drop(rx);
            let (_go_tx, go) = std::sync::mpsc::channel();
            let (calls, handle) = run(Arc::new(Mutex::new(Dummy)), tx, 4, 1, 0, go);
            handle.await.unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        }

        #[tokio::test]
        async fn disconnect_during_prefill_stops_at_next_chunk() {
            let (tx, rx) = mpsc::channel(32);
            let (go_tx, go) = std::sync::mpsc::channel();
            // Eight prompt tokens in chunks of one; the second chunk pauses.
            let (calls, handle) = run(Arc::new(Mutex::new(Dummy)), tx, 8, 1, 2, go);
            while calls.load(Ordering::SeqCst) < 2 {
                tokio::task::yield_now().await;
            }
            drop(rx);
            go_tx.send(()).unwrap();
            handle.await.unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }

        #[tokio::test]
        async fn disconnect_during_decode_stops_at_next_token() {
            let (tx, mut rx) = mpsc::channel(32);
            let (go_tx, go) = std::sync::mpsc::channel();
            // One prefill call, then the first decode forward pauses.
            let (calls, handle) = run(Arc::new(Mutex::new(Dummy)), tx, 2, 512, 2, go);
            assert_eq!(rx.recv().await, Some(InferEvent::Token("a".to_string())));
            while calls.load(Ordering::SeqCst) < 2 {
                tokio::task::yield_now().await;
            }
            drop(rx);
            go_tx.send(()).unwrap();
            handle.await.unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }

        #[tokio::test]
        async fn waiting_request_reports_busy_model_and_gives_up_when_client_leaves() {
            let model = Arc::new(Mutex::new(Dummy));
            let busy = Arc::clone(&model);
            let (locked_tx, locked_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
            let holder = std::thread::spawn(move || {
                let _guard = busy.lock().unwrap();
                locked_tx.send(()).unwrap();
                let _ = release_rx.recv();
            });
            locked_rx.recv().unwrap();

            let (tx, mut rx) = mpsc::channel(32);
            let (_go_tx, go) = std::sync::mpsc::channel();
            let (calls, handle) = run(Arc::clone(&model), tx, 4, 1, 0, go);
            assert_eq!(rx.recv().await, Some(InferEvent::Waiting));
            drop(rx);
            // The abandoned request leaves the queue without waiting for the lock.
            handle.await.unwrap();
            release_tx.send(()).unwrap();
            holder.join().unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert!(model.try_lock().is_ok());
        }
    }
}
