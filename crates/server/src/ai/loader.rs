use super::chat_template::ChatTemplate;
use super::error::ModelError;
use super::gemma3;
use super::types::ModelMetadata;
use candle_core::quantized::gguf_file;
use candle_core::quantized::gguf_file::Value;
use candle_core::quantized::tokenizer::TokenizerFromGguf;
use candle_transformers::models::quantized_lfm2;
use candle_transformers::models::quantized_llama;
use candle_transformers::models::quantized_phi;
use candle_transformers::models::quantized_phi3;
use candle_transformers::models::quantized_qwen2;
use candle_transformers::models::quantized_qwen3;
use memmap2::Mmap;
use std::collections::HashSet;
use std::fs::File;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use tokenizers::{
    decoders::sequence::Sequence as DecoderSequence,
    decoders::{byte_fallback::ByteFallback, fuse::Fuse, strip::Strip, DecoderWrapper},
    models::bpe::{BPE, Vocab},
    normalizers::{
        prepend::Prepend, replace::Replace, utils::Sequence as NormalizerSequence, NormalizerWrapper,
    },
    processors::PostProcessorWrapper,
    AddedToken, Tokenizer,
};

const PHI3_MAX_CONTEXT_LENGTH: u32 = 8192;

#[derive(Clone)]
pub struct LoadedModel {
    pub metadata: ModelMetadata,
    pub runtime: ModelRuntime,
    /// The GGUF's own chat template, when it renders correctly; otherwise
    /// the architecture's built-in prompt format is used.
    pub chat_template: Option<Arc<ChatTemplate>>,
    /// Special-token strings of the tokenizer. Library text containing one
    /// is defused before it goes into a prompt.
    pub special_tokens: Arc<Vec<String>>,
}

#[derive(Clone)]
pub enum ModelRuntime {
    ValidationOnly { reason: Option<String> },
    QuantizedQwen2 {
        model: Arc<Mutex<quantized_qwen2::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
    QuantizedQwen3 {
        model: Arc<Mutex<quantized_qwen3::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
        /// Hybrid Qwen3 checkpoints think by default; their chat template
        /// reads `enable_thinking`. Fyr turns thinking off for those by
        /// prefilling an empty `<think></think>` block.
        disable_thinking: bool,
    },
    QuantizedLfm2 {
        model: Arc<Mutex<quantized_lfm2::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
    QuantizedGemma3 {
        model: Arc<Mutex<gemma3::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
    QuantizedLlama {
        model: Arc<Mutex<quantized_llama::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
    QuantizedPhi {
        model: Arc<Mutex<quantized_phi::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
    QuantizedPhi3 {
        model: Arc<Mutex<quantized_phi3::ModelWeights>>,
        tokenizer: Arc<Tokenizer>,
        eos_token_ids: Vec<u32>,
    },
}

impl ModelRuntime {
    pub fn tokenizer(&self) -> Option<&Arc<Tokenizer>> {
        match self {
            ModelRuntime::ValidationOnly { .. } => None,
            ModelRuntime::QuantizedQwen2 { tokenizer, .. }
            | ModelRuntime::QuantizedQwen3 { tokenizer, .. }
            | ModelRuntime::QuantizedLfm2 { tokenizer, .. }
            | ModelRuntime::QuantizedGemma3 { tokenizer, .. }
            | ModelRuntime::QuantizedLlama { tokenizer, .. }
            | ModelRuntime::QuantizedPhi { tokenizer, .. }
            | ModelRuntime::QuantizedPhi3 { tokenizer, .. } => Some(tokenizer),
        }
    }
}

impl LoadedModel {
    pub fn supports_inference(&self) -> bool {
        matches!(
            self.runtime,
            ModelRuntime::QuantizedQwen2 { .. }
                | ModelRuntime::QuantizedQwen3 { .. }
                | ModelRuntime::QuantizedLfm2 { .. }
                | ModelRuntime::QuantizedGemma3 { .. }
                | ModelRuntime::QuantizedLlama { .. }
                | ModelRuntime::QuantizedPhi { .. }
                | ModelRuntime::QuantizedPhi3 { .. }
        )
    }

    pub fn validation_reason(&self) -> Option<String> {
        match &self.runtime {
            ModelRuntime::ValidationOnly { reason } => reason.clone(),
            ModelRuntime::QuantizedQwen2 { .. }
            | ModelRuntime::QuantizedQwen3 { .. }
            | ModelRuntime::QuantizedLfm2 { .. }
            | ModelRuntime::QuantizedGemma3 { .. }
            | ModelRuntime::QuantizedLlama { .. }
            | ModelRuntime::QuantizedPhi { .. }
            | ModelRuntime::QuantizedPhi3 { .. } => None,
        }
    }
}

pub struct ModelLoader;

impl ModelLoader {
    pub fn load(path: &Path) -> Result<LoadedModel, ModelError> {
        if !path.exists() {
            return Err(ModelError::NotFound(path.display().to_string()));
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        if !ext.eq_ignore_ascii_case("gguf") {
            return Err(ModelError::InvalidExtension(path.display().to_string()));
        }

                        // Memory-map the GGUF file once and reuse the mapping for header
        // parsing and tensor loading below. This avoids reading multi-GB
        // model files into process memory up front, letting the OS page
        // weights in on demand and evict them under memory pressure
        // (important on constrained hardware such as a Raspberry Pi).
        let mmap = open_runtime_reader(path)?;
        if mmap.len() < 4 || mmap[..4] != *b"GGUF" {
            return Err(ModelError::InvalidMagic(path.display().to_string()));
        }

        let mut cursor = Cursor::new(&mmap[..]);
        let content = gguf_file::Content::read(&mut cursor)
            .map_err(|e| ModelError::GgufParse(e.to_string()))?;

        let architecture = content
            .metadata
            .get("general.architecture")
            .and_then(|v| v.to_string().ok())
            .map(|s| s.to_string());

        let has_tokenizer_metadata = content
            .metadata
            .keys()
            .any(|key| key.starts_with("tokenizer."));

        if !has_tokenizer_metadata {
            return Err(ModelError::MissingTokenizerMetadata(path.display().to_string()));
        }

                let size_bytes = mmap.len() as u64;
        let tensor_count = content.tensor_infos.len();

        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.gguf")
            .to_string();

        let template_source = chat_template(&content);
        let token_text = |key: &str| {
            let tokens = content.metadata.get("tokenizer.ggml.tokens")?.to_vec().ok()?;
            let id = gguf_value_to_u32(content.metadata.get(key)?).ok()?;
            tokens.get(id as usize)?.to_string().ok().cloned()
        };
        let bos_token = token_text("tokenizer.ggml.bos_token_id");
        let eos_token = token_text("tokenizer.ggml.eos_token_id");

        let runtime = match architecture.as_deref() {
            Some("qwen2") => load_quantized_qwen2_runtime(path, &mmap, content, &filename)?,
            Some("qwen3") => load_quantized_qwen3_runtime(path, &mmap, content, &filename)?,
            Some("lfm2") => load_quantized_lfm2_runtime(path, &mmap, content, &filename)?,
            Some("gemma3") => load_quantized_gemma3_runtime(path, &mmap, content, &filename)?,
            Some("llama") => load_quantized_llama_runtime(path, &mmap, content, &filename)?,
            Some("phi") => load_quantized_phi_runtime(path, &mmap, content, &filename)?,
            Some("phi3") => load_quantized_phi3_runtime(path, &mmap, content, &filename)?,
            _ => ModelRuntime::ValidationOnly {
                reason: Some("Inference is not implemented for this model architecture in Fyr yet. Supported architectures are qwen2, qwen3, lfm2, gemma3, llama, phi, and phi3.".to_string()),
            },
        };

        let metadata = ModelMetadata {
            filename,
            size_bytes,
            architecture,
            tensor_count,
            has_tokenizer_metadata,
        };

        let tokenizer = runtime.tokenizer().cloned();
        let chat_template = match (&tokenizer, template_source) {
            (Some(tokenizer), Some(source)) => {
                let adds_bos = tokenizer_adds_bos(tokenizer, bos_token.as_deref());
                match ChatTemplate::new(&source, bos_token, eos_token, adds_bos) {
                    Ok(template) => {
                        info!(model = %metadata.filename, "using the model's chat template");
                        Some(Arc::new(template))
                    }
                    Err(reason) => {
                        warn!(
                            model = %metadata.filename,
                            "not using the model's chat template ({reason}); using the built-in prompt format"
                        );
                        None
                    }
                }
            }
            _ => None,
        };
        let special_tokens = tokenizer
            .map(|tokenizer| special_token_strings(&tokenizer))
            .unwrap_or_default();

        Ok(LoadedModel {
            metadata,
            runtime,
            chat_template,
            special_tokens: Arc::new(special_tokens),
        })
    }
}

fn load_quantized_qwen2_runtime(
    path: &Path,
    mmap: &Mmap,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_qwen2::ModelWeights::from_gguf(content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedQwen2 {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

fn load_quantized_qwen3_runtime(
    path: &Path,
    mmap: &Mmap,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let disable_thinking = chat_template(&content)
        .map(|template| template_supports_thinking_toggle(&template))
        .unwrap_or(false);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_qwen3::ModelWeights::from_gguf(content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedQwen3 {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
        disable_thinking,
    })
}

fn load_quantized_lfm2_runtime(
    path: &Path,
    mmap: &Mmap,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_lfm2::ModelWeights::from_gguf(content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedLfm2 {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

fn load_quantized_gemma3_runtime(
    path: &Path,
    mmap: &Arc<Mmap>,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = gemma3::ModelWeights::from_gguf(Arc::clone(mmap), content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedGemma3 {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

/// Whether encoding text adds the BOS token by itself.
fn tokenizer_adds_bos(tokenizer: &Tokenizer, bos_token: Option<&str>) -> bool {
    let Some(bos_id) = bos_token.and_then(|token| tokenizer.token_to_id(token)) else {
        return false;
    };
    tokenizer
        .encode("a", true)
        .map(|encoding| encoding.get_ids().first() == Some(&bos_id))
        .unwrap_or(false)
}

/// Special tokens that could be spelled out in plain text (`<|im_end|>`,
/// `<end_of_turn>`, `[INST]`, ...).
fn special_token_strings(tokenizer: &Tokenizer) -> Vec<String> {
    let mut tokens: Vec<String> = tokenizer
        .get_added_tokens_decoder()
        .values()
        .filter(|token| token.special)
        .map(|token| token.content.clone())
        .filter(|content| {
            content.chars().count() >= 3
                && content.chars().any(|c| !c.is_alphanumeric() && !c.is_whitespace())
        })
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

fn chat_template(content: &gguf_file::Content) -> Option<String> {
    content
        .metadata
        .get("tokenizer.chat_template")
        .and_then(|value| value.to_string().ok())
        .cloned()
}

/// Hybrid (thinking/non-thinking) Qwen3 templates read `enable_thinking`;
/// instruct-only and thinking-only checkpoints do not.
fn template_supports_thinking_toggle(template: &str) -> bool {
    template.contains("enable_thinking")
}

fn metadata_eos_token_id(content: &gguf_file::Content) -> Option<u32> {
    content
        .metadata
        .get("tokenizer.ggml.eos_token_id")
        .and_then(|value| gguf_value_to_u32(value).ok())
}

fn load_quantized_llama_runtime(
    path: &Path,
    mmap: &Mmap,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_llama::ModelWeights::from_gguf(content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedLlama {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

fn load_quantized_phi_runtime(
    path: &Path,
    mmap: &Mmap,
    content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_phi::ModelWeights::from_gguf(content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedPhi {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

fn load_quantized_phi3_runtime(
    path: &Path,
    mmap: &Mmap,
    mut content: gguf_file::Content,
    filename: &str,
) -> Result<ModelRuntime, ModelError> {
    cap_phi3_context_length(&mut content);
    let tokenizer = load_tokenizer(path, &content, filename)?;
    let eos_id = metadata_eos_token_id(&content);
    let device = candle_core::Device::Cpu;
    let mut cursor = Cursor::new(&mmap[..]);
    let model = quantized_phi3::ModelWeights::from_gguf(false, content, &mut cursor, &device)
        .map_err(|e| ModelError::GgufParse(e.to_string()))?;

    Ok(ModelRuntime::QuantizedPhi3 {
        model: Arc::new(Mutex::new(model)),
        tokenizer: Arc::new(tokenizer.clone()),
        eos_token_ids: eos_token_ids(&tokenizer, eos_id),
    })
}

fn cap_phi3_context_length(content: &mut gguf_file::Content) {
    let key = "phi3.context_length";
    let capped = content.metadata.get(key).and_then(|value| match value {
        Value::U8(v) => Some((*v as u32).min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::I8(v) => Some((*v as i64).max(0) as u32).map(|v| v.min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::U16(v) => Some((*v as u32).min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::I16(v) => Some((*v as i64).max(0) as u32).map(|v| v.min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::U32(v) => Some((*v).min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::I32(v) => Some((*v as i64).max(0) as u32).map(|v| v.min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::U64(v) => Some((*v as u32).min(PHI3_MAX_CONTEXT_LENGTH)),
        Value::I64(v) => Some((*v).max(0) as u32).map(|v| v.min(PHI3_MAX_CONTEXT_LENGTH)),
        _ => None,
    });

    if let Some(max_len) = capped {
        content
            .metadata
            .insert(key.to_string(), Value::U32(max_len));
    }
}

fn load_tokenizer(
    model_path: &Path,
    content: &gguf_file::Content,
    filename: &str,
) -> Result<Tokenizer, ModelError> {
    if let Some(tokenizer) = load_sidecar_tokenizer(model_path) {
        return Ok(tokenizer);
    }

    match Tokenizer::from_gguf(content) {
        Ok(tokenizer) => Ok(tokenizer),
        Err(error) => {
            let model_kind = tokenizer_model_kind(content).unwrap_or_else(|| "unknown".to_string());
            if model_kind == "llama" {
                // Candle 0.11 only accepts `gpt2` here. `llama` is
                // SentencePiece (Llama 2, Mistral, Phi-3, Gemma), with or
                // without a merges list.
                return build_spm_tokenizer_from_gguf(content).map_err(|fallback_error| {
                    ModelError::InferenceFailed(format!(
                        "failed to build tokenizer from GGUF metadata for {filename}: {error}; llama-compat fallback failed: {fallback_error}"
                    ))
                });
            }

            Err(ModelError::InferenceFailed(format!(
                "failed to build tokenizer from GGUF metadata for {filename}: {error}"
            )))
        }
    }
}

fn load_sidecar_tokenizer(model_path: &Path) -> Option<Tokenizer> {
    let parent = model_path.parent()?;
    let stem = model_path.file_stem()?.to_string_lossy();

    let candidates = [
        parent.join(format!("{}.tokenizer.json", stem)),
        parent.join(format!("{}.json", stem)),
        parent.join("tokenizer.json"),
    ];

    for candidate in candidates {
        if !candidate.exists() {
            continue;
        }
        if let Ok(tokenizer) = Tokenizer::from_file(&candidate) {
            return Some(tokenizer);
        }
    }

    None
}

fn tokenizer_model_kind(content: &gguf_file::Content) -> Option<String> {
    content
        .metadata
        .get("tokenizer.ggml.model")
        .and_then(|value| value.to_string().ok())
        .map(|value| value.to_lowercase())
}

fn metadata_value<'a>(
    content: &'a gguf_file::Content,
    key: &str,
) -> Result<&'a gguf_file::Value, ModelError> {
    content.metadata.get(key).ok_or_else(|| {
        ModelError::InferenceFailed(format!("missing GGUF tokenizer metadata key `{key}`"))
    })
}

fn gguf_value_to_u32(value: &gguf_file::Value) -> Result<u32, ModelError> {
    use gguf_file::Value::*;
    match value {
        U8(v) => Ok(*v as u32),
        I8(v) => Ok(*v as u32),
        U16(v) => Ok(*v as u32),
        I16(v) => Ok(*v as u32),
        U32(v) => Ok(*v),
        I32(v) => Ok(*v as u32),
        U64(v) => Ok(*v as u32),
        I64(v) => Ok(*v as u32),
        _ => Err(ModelError::InferenceFailed(format!(
            "expected numeric tokenizer metadata value, got {value:?}"
        ))),
    }
}

fn gguf_value_to_f64(value: &gguf_file::Value) -> Result<f64, ModelError> {
    use gguf_file::Value::*;
    match value {
        F32(v) => Ok(*v as f64),
        F64(v) => Ok(*v),
        U8(v) => Ok(*v as f64),
        I8(v) => Ok(*v as f64),
        U16(v) => Ok(*v as f64),
        I16(v) => Ok(*v as f64),
        U32(v) => Ok(*v as f64),
        I32(v) => Ok(*v as f64),
        U64(v) => Ok(*v as f64),
        I64(v) => Ok(*v as f64),
        _ => Err(ModelError::InferenceFailed(format!(
            "expected numeric tokenizer score value, got {value:?}"
        ))),
    }
}

fn value_to_string_array(value: &gguf_file::Value, name: &str) -> Result<Vec<String>, ModelError> {
    let values = value.to_vec().map_err(|error| {
        ModelError::InferenceFailed(format!("`{name}` is not an array: {error}"))
    })?;

    values
        .iter()
        .map(|entry| {
            entry
                .to_string()
                .map(|value| value.to_string())
                .map_err(|error| {
                    ModelError::InferenceFailed(format!(
                        "`{name}` element is not a string ({entry:?}): {error}"
                    ))
                })
        })
        .collect()
}

fn merges_from_value(value: &gguf_file::Value) -> Result<Vec<(String, String)>, ModelError> {
    value_to_string_array(value, "tokenizer.ggml.merges")?
        .into_iter()
        .map(|merge| {
            merge.split_once(' ').map(|(left, right)| {
                (left.to_string(), right.to_string())
            }).ok_or_else(|| {
                ModelError::InferenceFailed(format!("invalid merge entry `{merge}`"))
            })
        })
        .collect()
}

fn template_processor(
    tokens: &[String],
    bos_id: Option<u32>,
    eos_id: Option<u32>,
    add_bos: bool,
    add_eos: bool,
) -> Option<PostProcessorWrapper> {
    if (!add_bos && !add_eos) || tokens.is_empty() {
        return None;
    }

    let bos = bos_id.and_then(|id| tokens.get(id as usize)).cloned();
    let eos = eos_id.and_then(|id| tokens.get(id as usize)).cloned();

    let mut specials = Vec::new();
    if add_bos {
        let id = bos_id?;
        let token = bos.clone()?;
        specials.push((token.clone(), id));
    }
    if add_eos {
        let id = eos_id?;
        let token = eos.clone()?;
        specials.push((token.clone(), id));
    }

    let mut single = Vec::new();
    if add_bos {
        single.push(bos.clone()?);
    }
    single.push("$0".to_string());
    if add_eos {
        single.push(eos.clone()?);
    }

    let mut pair = Vec::new();
    if add_bos {
        pair.push(format!("{}:0", bos.clone()?));
    }
    pair.push("$A:0".to_string());
    if add_eos {
        pair.push(format!("{}:0", eos.clone()?));
    }
    if add_bos {
        pair.push(format!("{}:1", bos.clone()?));
    }
    pair.push("$B:1".to_string());
    if add_eos {
        pair.push(format!("{}:1", eos.clone()?));
    }

    let processor = tokenizers::processors::template::TemplateProcessing::builder()
        .try_single(single)
        .ok()?
        .try_pair(pair)
        .ok()?
        .special_tokens(specials)
        .build()
        .ok()?;

    Some(PostProcessorWrapper::Template(processor))
}

/// SentencePiece (`tokenizer.ggml.model = "llama"`) vocabularies without a
/// merges list, such as Gemma, Llama 2 and Mistral. SentencePiece BPE merges
/// the adjacent pair whose merged piece scores highest, so the merges are
/// recovered from the vocabulary and its scores, the same way Hugging Face
/// converts these models (`generate_merges`) and llama.cpp tokenizes them.
fn build_spm_tokenizer_from_gguf(content: &gguf_file::Content) -> Result<Tokenizer, ModelError> {
    let tokens = value_to_string_array(
        metadata_value(content, "tokenizer.ggml.tokens")?,
        "tokenizer.ggml.tokens",
    )?;
    let scores: Vec<f64> = match metadata_value(content, "tokenizer.ggml.scores") {
        Ok(value) => value
            .to_vec()
            .map_err(|error| {
                ModelError::InferenceFailed(format!("`tokenizer.ggml.scores` is not an array: {error}"))
            })?
            .iter()
            .map(gguf_value_to_f64)
            .collect::<Result<_, _>>()?,
        // Without scores the vocabulary order is the merge priority.
        Err(_) => (0..tokens.len()).map(|id| -(id as f64)).collect(),
    };
    let token_types: Vec<u32> = match metadata_value(content, "tokenizer.ggml.token_type") {
        Ok(gguf_file::Value::Array(values)) => values
            .iter()
            .map(gguf_value_to_u32)
            .collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };

    let merges = match metadata_value(content, "tokenizer.ggml.merges") {
        Ok(value) => merges_from_value(value)?,
        Err(_) => spm_merges(&tokens, &scores),
    };
    let vocab: Vocab = tokens
        .iter()
        .enumerate()
        .map(|(index, token)| (token.clone(), index as u32))
        .collect();
    let mut builder = BPE::builder()
        .vocab_and_merges(vocab, merges)
        .fuse_unk(true)
        .byte_fallback(tokens.iter().any(|token| is_byte_token(token)));
    let unk_id = metadata_value(content, "tokenizer.ggml.unknown_token_id")
        .or_else(|_| metadata_value(content, "tokenizer.ggml.unk_token_id"))
        .and_then(gguf_value_to_u32)
        .ok();
    if let Some(token) = unk_id.and_then(|id| tokens.get(id as usize)) {
        builder = builder.unk_token(token.clone());
    }
    let bpe = builder
        .build()
        .map_err(|error| ModelError::InferenceFailed(error.to_string()))?;
    let mut tokenizer = Tokenizer::new(bpe);

    // SentencePiece encodes spaces as `▁` and, unless the model says
    // otherwise, prefixes the text with one (Gemma does not).
    let add_space_prefix = metadata_value(content, "tokenizer.ggml.add_space_prefix")
        .and_then(|value| {
            value
                .to_bool()
                .map_err(|error| ModelError::InferenceFailed(error.to_string()))
        })
        .unwrap_or(true);
    let replace = |from: &str, to: &str| {
        Replace::new(from, to).map_err(|error| ModelError::InferenceFailed(error.to_string()))
    };
    let mut normalizers: Vec<NormalizerWrapper> = Vec::new();
    if add_space_prefix {
        normalizers.push(Prepend::new("▁".to_string()).into());
    }
    normalizers.push(replace(" ", "▁")?.into());
    tokenizer
        .with_normalizer(Some(NormalizerSequence::new(normalizers)))
        .map_err(|error| ModelError::InferenceFailed(error.to_string()))?;
    let mut decoders: Vec<DecoderWrapper> = vec![
        replace("▁", " ")?.into(),
        ByteFallback::default().into(),
        Fuse::default().into(),
    ];
    if add_space_prefix {
        decoders.push(Strip::new(' ', 1, 0).into());
    }
    tokenizer.with_decoder(Some(DecoderSequence::new(decoders)));

    let add_bos = metadata_value(content, "tokenizer.ggml.add_bos_token")
        .and_then(|value| {
            value
                .to_bool()
                .map_err(|error| ModelError::InferenceFailed(error.to_string()))
        })
        .unwrap_or(true); // llama.cpp's default for SentencePiece
    let add_eos = metadata_value(content, "tokenizer.ggml.add_eos_token")
        .and_then(|value| {
            value
                .to_bool()
                .map_err(|error| ModelError::InferenceFailed(error.to_string()))
        })
        .unwrap_or(false);
    let bos_id = metadata_value(content, "tokenizer.ggml.bos_token_id")
        .and_then(gguf_value_to_u32)
        .ok();
    let eos_id = metadata_value(content, "tokenizer.ggml.eos_token_id")
        .and_then(gguf_value_to_u32)
        .ok();
    if let Some(template) = template_processor(&tokens, bos_id, eos_id, add_bos, add_eos) {
        tokenizer.with_post_processor(Some(template));
    }

    // Control tokens (type 3) are special and dropped when decoding.
    // User-defined tokens (type 4, e.g. Gemma's "\n\n" and HTML tags) are
    // matched whole in the input but are ordinary text when decoding.
    let mut special_ids: HashSet<u32> = token_types
        .iter()
        .enumerate()
        .filter(|(_, kind)| matches!(**kind, 2 | 3))
        .map(|(index, _)| index as u32)
        .collect();
    for key in [
        "tokenizer.ggml.bos_token_id",
        "tokenizer.ggml.eos_token_id",
        "tokenizer.ggml.pad_token_id",
        "tokenizer.ggml.padding_token_id",
        "tokenizer.ggml.unk_token_id",
        "tokenizer.ggml.unknown_token_id",
    ] {
        if let Ok(value) = metadata_value(content, key) {
            special_ids.insert(gguf_value_to_u32(value)?);
        }
    }
    let mut special_ids: Vec<u32> = special_ids.into_iter().collect();
    special_ids.sort_unstable();
    let special_tokens: Vec<AddedToken> = special_ids
        .into_iter()
        .filter_map(|id| tokens.get(id as usize))
        .map(|token| AddedToken::from(token.clone(), true))
        .collect();
    let user_tokens: Vec<AddedToken> = token_types
        .iter()
        .enumerate()
        .filter(|(_, kind)| **kind == 4)
        .filter_map(|(index, _)| tokens.get(index))
        .map(|token| AddedToken::from(token.clone(), false).normalized(false))
        .collect();
    tokenizer
        .add_special_tokens(special_tokens)
        .map_err(|error| ModelError::InferenceFailed(error.to_string()))?;
    tokenizer
        .add_tokens(user_tokens)
        .map_err(|error| ModelError::InferenceFailed(error.to_string()))?;

    Ok(tokenizer)
}

fn is_byte_token(token: &str) -> bool {
    token.len() == 6 && token.starts_with("<0x") && token.ends_with('>')
}

/// Merge rules for a SentencePiece BPE vocabulary: every split of a piece
/// into two pieces of the vocabulary, ranked by the merged piece's score
/// (then the longer left and right parts first), as Hugging Face's
/// `generate_merges` does.
fn spm_merges(tokens: &[String], scores: &[f64]) -> Vec<(String, String)> {
    let index: std::collections::HashMap<&str, usize> = tokens
        .iter()
        .enumerate()
        .map(|(id, token)| (token.as_str(), id))
        .collect();
    let mut merges: Vec<(usize, usize, f64)> = Vec::new();
    let mut local: Vec<(usize, usize)> = Vec::new();
    for (id, piece) in tokens.iter().enumerate() {
        local.clear();
        for (split, _) in piece.char_indices().skip(1) {
            if let (Some(&left), Some(&right)) =
                (index.get(&piece[..split]), index.get(&piece[split..]))
            {
                local.push((left, right));
            }
        }
        local.sort_unstable();
        let score = scores.get(id).copied().unwrap_or(0.0);
        merges.extend(local.iter().map(|&(left, right)| (left, right, score)));
    }
    let chars = |id: usize| tokens[id].chars().count();
    // Stable sort, highest priority first.
    merges.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| chars(b.0).cmp(&chars(a.0)))
            .then_with(|| chars(b.1).cmp(&chars(a.1)))
    });
    merges
        .into_iter()
        .map(|(left, right, _)| (tokens[left].clone(), tokens[right].clone()))
        .collect()
}

fn open_runtime_reader(path: &Path) -> Result<Arc<Mmap>, ModelError> {
    let file = File::open(path)
        .map_err(|e| ModelError::ImportFailed(format!("{} ({})", path.display(), e)))?;

    // SAFETY: the mapping is treated as read-only for its entire lifetime.
    // Fyr does not modify or truncate model files while they are loaded, so
    // the usual mmap caveat (undefined behavior if the backing file changes
    // size concurrently) does not apply in normal operation.
    unsafe { Mmap::map(&file) }
        .map(Arc::new)
        .map_err(|e| ModelError::ImportFailed(format!("{} ({})", path.display(), e)))
}

/// Stop tokens: the well-known end-of-turn markers the vocabulary has, plus
/// the GGUF's own `tokenizer.ggml.eos_token_id`.
fn eos_token_ids(tokenizer: &Tokenizer, metadata_eos: Option<u32>) -> Vec<u32> {
    let mut ids: Vec<u32> = [
        "<|im_end|>",
        "<|endoftext|>",
        "</s>",
        "<|eot_id|>",
        "<|end|>",
        "<end_of_turn>",
    ]
        .into_iter()
        .filter_map(|token| tokenizer.token_to_id(token))
        .collect();
    if let Some(id) = metadata_eos {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::template_supports_thinking_toggle;

    #[test]
    fn thinking_toggle_detected_only_for_hybrid_templates() {
        let hybrid = "{%- if enable_thinking is defined and enable_thinking is false %}{{- '<think>\\n\\n</think>\\n\\n' }}{%- endif %}";
        assert!(template_supports_thinking_toggle(hybrid));
        let instruct = "{%- for message in messages %}<|im_start|>{{ message.role }}{%- endfor %}";
        assert!(!template_supports_thinking_toggle(instruct));
    }
}

/// Checks against real model files, skipped unless the paths are set:
///
/// ```sh
/// FYR_TEST_SPM_GGUF=/path/model.gguf FYR_TEST_SPM_TOKENIZER=/path/tokenizer.json \
///   cargo test -p server --release spm_tokenizer_matches_reference -- --ignored --nocapture
/// ```
#[cfg(test)]
mod real_model_tests {
    use super::*;

    const SAMPLES: &[&str] = &[
        "Hello world",
        " leading space and  double  spaces ",
        "Gustav Vasa var kung av Sverige 1523–1560. Ölands södra udde, Åre, Malmö!",
        "Line one\n\nLine two\n\n\n\tTabbed   text\r\nWindows",
        "Numbers 1234567 and 3.14159, code: fn main() { println!(\"hi\"); }",
        "Emoji 🚀🔥 and CJK 東京は日本の首都です。 Привет мир",
        "<start_of_turn>user\nWhat is <b>bold</b>?<end_of_turn>\n<start_of_turn>model\n",
        "Ünïcödé ﬁ ligature, zero\u{200b}width, a\u{0301} combining",
        "   ",
        "",
    ];

    #[test]
    #[ignore]
    fn spm_tokenizer_matches_reference() {
        let (Ok(gguf), Ok(reference)) = (
            std::env::var("FYR_TEST_SPM_GGUF"),
            std::env::var("FYR_TEST_SPM_TOKENIZER"),
        ) else {
            eprintln!("FYR_TEST_SPM_GGUF / FYR_TEST_SPM_TOKENIZER not set; skipping");
            return;
        };
        let mmap = open_runtime_reader(Path::new(&gguf)).unwrap();
        let content = gguf_file::Content::read(&mut Cursor::new(&mmap[..])).unwrap();
        let started = std::time::Instant::now();
        let ours = build_spm_tokenizer_from_gguf(&content).unwrap();
        eprintln!("built tokenizer in {:?}", started.elapsed());
        let reference = Tokenizer::from_file(&reference).unwrap();

        let mut long = String::new();
        if let Ok(path) = std::env::var("FYR_TEST_SPM_TEXT") {
            long = std::fs::read_to_string(path).unwrap();
        }
        let mut mismatches = 0;
        for text in SAMPLES.iter().copied().chain(long.split("\n\n")) {
            let a = ours.encode(text, true).unwrap();
            let b = reference.encode(text, true).unwrap();
            if a.get_ids() != b.get_ids() {
                mismatches += 1;
                eprintln!("MISMATCH {text:?}\n ours: {:?}\n  ref: {:?}", a.get_tokens(), b.get_tokens());
            }
            let decoded = ours.decode(a.get_ids(), true).unwrap();
            let expected = reference.decode(b.get_ids(), true).unwrap();
            assert_eq!(decoded, expected, "decode differs for {text:?}");
        }
        assert_eq!(mismatches, 0);
    }
}

/// Runs a real Gemma 3 GGUF, skipped unless `FYR_TEST_GEMMA_GGUF` is set:
/// prints greedy continuations (for comparison with llama.cpp) and checks
/// that chunked prefill gives the same logits as a single pass.
#[cfg(test)]
mod real_gemma_tests {
    use super::*;
    use candle_core::Tensor;

    fn greedy(
        model: &mut gemma3::ModelWeights,
        tokenizer: &Tokenizer,
        eos: &[u32],
        prompt: &str,
        chunk: usize,
        steps: usize,
    ) -> (Vec<u32>, Vec<f32>) {
        let device = candle_core::Device::Cpu;
        let ids = tokenizer.encode(prompt, true).unwrap().get_ids().to_vec();
        eprintln!("prompt tokens: {}", ids.len());
        model.clear_kv_cache();
        let started = std::time::Instant::now();
        let mut pos = 0;
        let mut logits = None;
        for part in ids.chunks(chunk) {
            let input = Tensor::new(part, &device).unwrap().unsqueeze(0).unwrap();
            logits = Some(model.forward(&input, pos).unwrap().squeeze(0).unwrap());
            pos += part.len();
        }
        eprintln!("prefill {} tokens (chunk {chunk}) in {:?}", ids.len(), started.elapsed());
        let first_logits = logits.clone().unwrap().to_vec1::<f32>().unwrap();
        let started = std::time::Instant::now();
        let mut out = Vec::new();
        for _ in 0..steps {
            let next = logits
                .take()
                .unwrap()
                .argmax(0)
                .unwrap()
                .to_scalar::<u32>()
                .unwrap();
            if eos.contains(&next) {
                break;
            }
            out.push(next);
            let input = Tensor::new(&[next], &device).unwrap().unsqueeze(0).unwrap();
            logits = Some(model.forward(&input, pos).unwrap().squeeze(0).unwrap());
            pos += 1;
        }
        eprintln!("decode {} tokens in {:?}", out.len(), started.elapsed());
        (out, first_logits)
    }

    #[test]
    #[ignore]
    fn gemma3_generates_and_chunked_prefill_matches() {
        let Ok(path) = std::env::var("FYR_TEST_GEMMA_GGUF") else {
            eprintln!("FYR_TEST_GEMMA_GGUF not set; skipping");
            return;
        };
        let loaded = ModelLoader::load(Path::new(&path)).unwrap();
        let template = loaded.chat_template.as_ref().expect("Gemma's own template is usable");
        let history = vec![
            ("user".to_string(), "Hi".to_string()),
            ("assistant".to_string(), "Hello!".to_string()),
        ];
        assert_eq!(
            template.render("System text", &history, "Thanks").unwrap(),
            "<start_of_turn>user\nSystem text\n\nHi<end_of_turn>\n<start_of_turn>model\nHello!<end_of_turn>\n<start_of_turn>user\nThanks<end_of_turn>\n<start_of_turn>model\n"
        );
        assert!(loaded.special_tokens.iter().any(|token| token == "<end_of_turn>"));
        let ModelRuntime::QuantizedGemma3 {
            model,
            tokenizer,
            eos_token_ids,
        } = loaded.runtime
        else {
            panic!("not a Gemma 3 runtime");
        };
        let mut model = model.lock().unwrap();
        let steps = std::env::var("FYR_TEST_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);

        let prompt = "<start_of_turn>user\nWhat is the capital of Sweden? Answer in one sentence.<end_of_turn>\n<start_of_turn>model\n";
        let (ids, _) = greedy(&mut model, &tokenizer, &eos_token_ids, prompt, 256, steps);
        eprintln!("SHORT ids: {ids:?}\nSHORT text: {:?}", tokenizer.decode(&ids, true).unwrap());

        // A prompt longer than the 512-token sliding window, prefilled in one
        // pass and in 100-token chunks.
        let repeat = std::env::var("FYR_TEST_REPEAT").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
        let filler = "The quick brown fox jumps over the lazy dog near the river bank. ".repeat(repeat);
        let long = format!("<start_of_turn>user\n{filler}\nHow many times did the fox jump? Reply briefly.<end_of_turn>\n<start_of_turn>model\n");
        let (one_ids, one_logits) = greedy(&mut model, &tokenizer, &eos_token_ids, &long, 4096, steps);
        let (chunk_ids, chunk_logits) = greedy(&mut model, &tokenizer, &eos_token_ids, &long, 100, steps);
        eprintln!("LONG ids: {one_ids:?}\nLONG text: {:?}", tokenizer.decode(&one_ids, true).unwrap());
        eprintln!("CHUNKED ids: {chunk_ids:?}");
        let max_diff = one_logits
            .iter()
            .zip(&chunk_logits)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("max logit diff one-pass vs chunked: {max_diff}");
        if let Ok(dir) = std::env::var("FYR_TEST_DUMP_DIR") {
            let dump = |name: &str, values: &[f32]| {
                let text: Vec<String> = values.iter().map(|v| v.to_string()).collect();
                std::fs::write(format!("{dir}/{name}"), text.join("\n")).unwrap();
            };
            dump("one.txt", &one_logits);
            dump("chunked.txt", &chunk_logits);
        }
        // Candle picks different quantized matmul kernels for different
        // batch sizes, so logits are not bit-identical (Candle's own Llama
        // differs by ~0.6 here too); a masking error would change the
        // answer, not just shift logits.
        let argmax = |v: &[f32]| v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(argmax(&one_logits), argmax(&chunk_logits));
        assert!(max_diff < 5.0, "{max_diff}");
        assert_eq!(one_ids.first(), chunk_ids.first());
    }
}


/// Renders the chat template of every GGUF in `FYR_TEST_TEMPLATE_DIR`
/// (headers are enough: the first ~30 MB of each file).
#[cfg(test)]
mod real_template_tests {
    use super::*;

    #[test]
    #[ignore]
    fn gguf_chat_templates_render() {
        let Ok(dir) = std::env::var("FYR_TEST_TEMPLATE_DIR") else {
            eprintln!("FYR_TEST_TEMPLATE_DIR not set; skipping");
            return;
        };
        let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        paths.sort();
        let history = vec![
            ("user".to_string(), "Hi".to_string()),
            ("assistant".to_string(), "Hello!".to_string()),
        ];
        for path in paths {
            let mmap = open_runtime_reader(&path).unwrap();
            let content = gguf_file::Content::read(&mut Cursor::new(&mmap[..])).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let tokenizer = load_tokenizer(&path, &content, &name).unwrap();
            let token_text = |key: &str| {
                let tokens = content.metadata.get("tokenizer.ggml.tokens")?.to_vec().ok()?;
                let id = gguf_value_to_u32(content.metadata.get(key)?).ok()?;
                tokens.get(id as usize)?.to_string().ok().cloned()
            };
            let bos = token_text("tokenizer.ggml.bos_token_id");
            let adds_bos = tokenizer_adds_bos(&tokenizer, bos.as_deref());
            let Some(source) = chat_template(&content) else {
                eprintln!("==== {name}: no chat template");
                continue;
            };
            match ChatTemplate::new(&source, bos, token_text("tokenizer.ggml.eos_token_id"), adds_bos) {
                Ok(template) => {
                    let text = template.render("SYSTEM", &history, "Thanks").unwrap();
                    eprintln!(
                        "==== {name} (adds_bos={adds_bos}, open_think={})\n{text}",
                        super::super::chat_template::ends_in_open_think(&text)
                    );
                }
                Err(reason) => eprintln!("==== {name}: REJECTED {reason}"),
            }
        }
    }
}
