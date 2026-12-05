//! Quantized Gemma 3 text model for CPU inference.
//!
//! Adapted from `candle_transformers::models::quantized_gemma3` (Candle,
//! MIT OR Apache-2.0, Copyright (c) the Candle authors), with fixes Fyr
//! needs and that Candle 0.11.1 does not have:
//!
//! - the MLP uses GELU (tanh approximation), as Gemma does, instead of SiLU;
//! - attention masks use absolute positions, so a prompt can be prefilled in
//!   chunks (Candle's mask for `index_pos > 0` hid all earlier tokens and
//!   mixed dtypes);
//! - sliding-window layers keep only their window in the KV cache, so the
//!   window also holds while generating;
//! - linear RoPE scaling (`rope.scaling.factor`, Gemma 3 4B and larger) is
//!   applied to the global-attention layers;
//! - the attention scale follows llama.cpp (27B uses `n_embd / n_head`);
//! - RoPE tables are shared by all layers and grow with the sequence instead
//!   of being allocated for 128K positions per layer (several GB);
//! - token embeddings are read row by row from the memory-mapped GGUF
//!   instead of being dequantized to f32 up front (262K × hidden floats).

use candle_core::quantized::{ggml_file, gguf_file, GgmlDType, QMatMul};
use candle_core::{DType, Device, IndexOp, Module, Result, Tensor};
use candle_transformers::quantized_nn::RmsNorm;
use memmap2::Mmap;
use std::sync::Arc;

const DEFAULT_SLIDING_WINDOW_PATTERN: usize = 6;
const DEFAULT_ROPE_FREQUENCY: f32 = 1_000_000.;
const DEFAULT_ROPE_FREQUENCY_SLIDING: f32 = 10_000.;
/// RoPE tables grow in steps of this many positions.
const ROPE_GROWTH: usize = 1024;

/// Token embedding rows read straight from the memory-mapped GGUF.
#[derive(Clone)]
struct TokenEmbeddings {
    mmap: Arc<Mmap>,
    offset: usize,
    row_bytes: usize,
    dtype: GgmlDType,
    vocab: usize,
    hidden: usize,
}

impl TokenEmbeddings {
    fn new(
        mmap: Arc<Mmap>,
        content: &gguf_file::Content,
        hidden: usize,
    ) -> Result<Self> {
        let info = content
            .tensor_infos
            .get("token_embd.weight")
            .ok_or_else(|| candle_core::Error::Msg("cannot find token_embd.weight".into()))?;
        let dims = info.shape.dims();
        if dims.len() != 2 || dims[1] != hidden {
            candle_core::bail!("unexpected token_embd.weight shape {dims:?} for hidden size {hidden}");
        }
        let vocab = dims[0];
        let dtype = info.ggml_dtype;
        if !hidden.is_multiple_of(dtype.block_size()) {
            candle_core::bail!("hidden size {hidden} is not a multiple of the {dtype:?} block size");
        }
        let row_bytes = hidden / dtype.block_size() * dtype.type_size();
        let offset = (content.tensor_data_offset + info.offset) as usize;
        if offset + row_bytes * vocab > mmap.len() {
            candle_core::bail!("token_embd.weight extends past the end of the file");
        }
        Ok(Self {
            mmap,
            offset,
            row_bytes,
            dtype,
            vocab,
            hidden,
        })
    }

    /// Embeddings for `ids` as a `(ids.len(), hidden)` f32 tensor.
    fn forward(&self, ids: &[u32], device: &Device) -> Result<Tensor> {
        let mut rows = Vec::with_capacity(ids.len());
        for &id in ids {
            let id = id as usize;
            if id >= self.vocab {
                candle_core::bail!("token id {id} is outside the vocabulary ({})", self.vocab);
            }
            let start = self.offset + id * self.row_bytes;
            let raw = &self.mmap[start..start + self.row_bytes];
            let row = ggml_file::qtensor_from_ggml(self.dtype, raw, vec![self.hidden], device)?
                .dequantize(device)?;
            rows.push(row);
        }
        Tensor::stack(&rows, 0)
    }
}

/// cos/sin tables for one RoPE configuration, grown on demand.
struct Rotary {
    head_dim: usize,
    inv_freq: Vec<f32>,
    /// Positions are divided by this (linear RoPE scaling).
    scale: f32,
    cos: Tensor,
    sin: Tensor,
    len: usize,
}

impl Rotary {
    fn new(head_dim: usize, base: f32, scale: f32, device: &Device) -> Result<Self> {
        let inv_freq = (0..head_dim)
            .step_by(2)
            .map(|i| 1f32 / base.powf(i as f32 / head_dim as f32))
            .collect();
        let empty = Tensor::zeros((0, head_dim / 2), DType::F32, device)?;
        Ok(Self {
            head_dim,
            inv_freq,
            scale,
            cos: empty.clone(),
            sin: empty,
            len: 0,
        })
    }

    fn ensure(&mut self, positions: usize, device: &Device) -> Result<()> {
        if positions <= self.len {
            return Ok(());
        }
        let len = positions.div_ceil(ROPE_GROWTH) * ROPE_GROWTH;
        let half = self.head_dim / 2;
        let mut angles = Vec::with_capacity(len * half);
        for pos in 0..len {
            let pos = pos as f32 / self.scale;
            angles.extend(self.inv_freq.iter().map(|f| pos * f));
        }
        let angles = Tensor::from_vec(angles, (len, half), device)?;
        self.cos = angles.cos()?;
        self.sin = angles.sin()?;
        self.len = len;
        Ok(())
    }

    fn apply(&self, q: &Tensor, k: &Tensor, index_pos: usize) -> Result<(Tensor, Tensor)> {
        let (_b, _h, seq_len, _d) = q.dims4()?;
        let cos = self.cos.narrow(0, index_pos, seq_len)?;
        let sin = self.sin.narrow(0, index_pos, seq_len)?;
        let q = candle_nn::rotary_emb::rope(&q.contiguous()?, &cos, &sin)?;
        let k = candle_nn::rotary_emb::rope(&k.contiguous()?, &cos, &sin)?;
        Ok((q, k))
    }
}

#[derive(Clone)]
struct Mlp {
    gate: QMatMul,
    up: QMatMul,
    down: QMatMul,
}

impl Mlp {
    fn forward(&self, xs: &Tensor) -> Result<Tensor> {
        // Gemma's hidden activation is gelu_pytorch_tanh.
        let gate = self.gate.forward(xs)?.gelu()?;
        let up = self.up.forward(xs)?;
        self.down.forward(&(gate * up)?)
    }
}

#[derive(Clone)]
struct Layer {
    wq: QMatMul,
    wk: QMatMul,
    wv: QMatMul,
    wo: QMatMul,
    q_norm: RmsNorm,
    k_norm: RmsNorm,
    attn_norm: RmsNorm,
    post_attn_norm: RmsNorm,
    ffn_norm: RmsNorm,
    post_ffn_norm: RmsNorm,
    mlp: Mlp,
    n_head: usize,
    n_kv_head: usize,
    head_dim: usize,
    attn_scale: f64,
    /// `Some(window)` for sliding-window (local) layers.
    sliding_window: Option<usize>,
    /// Cached keys/values and the absolute position of the first cached key.
    kv_cache: Option<(Tensor, Tensor, usize)>,
}

/// Additive attention mask (`0` or `-inf`) for queries at
/// `index_pos..index_pos + seq_len` over keys at
/// `key_start..key_start + kv_len`, or `None` when nothing is masked.
fn attention_mask(
    seq_len: usize,
    index_pos: usize,
    key_start: usize,
    kv_len: usize,
    window: Option<usize>,
    device: &Device,
) -> Result<Option<Tensor>> {
    let mut any_masked = false;
    let mut mask = Vec::with_capacity(seq_len * kv_len);
    for qi in 0..seq_len {
        let qpos = index_pos + qi;
        for kj in 0..kv_len {
            let kpos = key_start + kj;
            let visible = kpos <= qpos && window.is_none_or(|w| qpos - kpos < w);
            if !visible {
                any_masked = true;
            }
            mask.push(if visible { 0f32 } else { f32::NEG_INFINITY });
        }
    }
    if !any_masked {
        return Ok(None);
    }
    Tensor::from_vec(mask, (1, 1, seq_len, kv_len), device).map(Some)
}

impl Layer {
    fn forward_attn(&mut self, x: &Tensor, index_pos: usize, rotary: &Rotary) -> Result<Tensor> {
        let (b_sz, seq_len, _) = x.dims3()?;
        let q = self
            .wq
            .forward(x)?
            .reshape((b_sz, seq_len, self.n_head, self.head_dim))?
            .transpose(1, 2)?;
        let k = self
            .wk
            .forward(x)?
            .reshape((b_sz, seq_len, self.n_kv_head, self.head_dim))?
            .transpose(1, 2)?;
        let v = self
            .wv
            .forward(x)?
            .reshape((b_sz, seq_len, self.n_kv_head, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;

        let q = self.q_norm.forward(&q.contiguous()?)?;
        let k = self.k_norm.forward(&k.contiguous()?)?;
        let (q, k) = rotary.apply(&q, &k, index_pos)?;

        let (mut k, mut v, mut key_start) = match self.kv_cache.take() {
            Some((k_cache, v_cache, start)) if index_pos > 0 => (
                Tensor::cat(&[&k_cache, &k], 2)?,
                Tensor::cat(&[&v_cache, &v], 2)?,
                start,
            ),
            _ => (k, v, index_pos),
        };

        // Local layers never look further back than their window: drop keys
        // the first query of this step cannot see. What is left is also all
        // that later steps need.
        if let Some(window) = self.sliding_window {
            let first_visible = (index_pos + 1).saturating_sub(window);
            if first_visible > key_start {
                let drop = first_visible - key_start;
                let keep = k.dim(2)? - drop;
                k = k.narrow(2, drop, keep)?.contiguous()?;
                v = v.narrow(2, drop, keep)?.contiguous()?;
                key_start = first_visible;
            }
        }
        self.kv_cache = Some((k.clone(), v.clone(), key_start));

        let kv_len = k.dim(2)?;
        let n_rep = self.n_head / self.n_kv_head;
        let k = candle_transformers::utils::repeat_kv(k, n_rep)?.contiguous()?;
        let v = candle_transformers::utils::repeat_kv(v, n_rep)?.contiguous()?;

        let mut attn = (q.matmul(&k.t()?)? * self.attn_scale)?;
        if let Some(mask) = attention_mask(
            seq_len,
            index_pos,
            key_start,
            kv_len,
            self.sliding_window,
            x.device(),
        )? {
            attn = attn.broadcast_add(&mask)?;
        }
        let attn = candle_nn::ops::softmax_last_dim(&attn)?;
        let out = attn
            .matmul(&v)?
            .transpose(1, 2)?
            .reshape((b_sz, seq_len, self.n_head * self.head_dim))?;
        self.wo.forward(&out)
    }
}

pub struct ModelWeights {
    embeddings: TokenEmbeddings,
    embedding_scale: f64,
    layers: Vec<Layer>,
    norm: RmsNorm,
    output: QMatMul,
    rotary_local: Rotary,
    rotary_global: Rotary,
    device: Device,
}

impl ModelWeights {
    pub fn from_gguf<R: std::io::Seek + std::io::Read>(
        mmap: Arc<Mmap>,
        content: gguf_file::Content,
        reader: &mut R,
        device: &Device,
    ) -> Result<Self> {
        let prefix = "gemma3";
        let md = |key: &str| {
            let key = format!("{prefix}.{key}");
            content
                .metadata
                .get(&key)
                .ok_or_else(|| candle_core::Error::Msg(format!("cannot find {key} in metadata")))
        };

        let head_count = md("attention.head_count")?.to_u32()? as usize;
        let head_count_kv = md("attention.head_count_kv")?.to_u32()? as usize;
        let block_count = md("block_count")?.to_u32()? as usize;
        let embedding_length = md("embedding_length")?.to_u32()? as usize;
        let key_length = md("attention.key_length")?.to_u32()? as usize;
        let rms_norm_eps = md("attention.layer_norm_rms_epsilon")?.to_f32()? as f64;
        let sliding_window = md("attention.sliding_window")?.to_u32()? as usize;
        let sliding_window_pattern = md("attention.sliding_window_type")
            .and_then(|v| Ok(v.to_u32()? as usize))
            .unwrap_or(DEFAULT_SLIDING_WINDOW_PATTERN)
            .max(1);
        let rope_freq_base = md("rope.freq_base")
            .and_then(|v| v.to_f32())
            .unwrap_or(DEFAULT_ROPE_FREQUENCY);
        let rope_freq_base_local = md("rope.local_freq_base")
            .and_then(|v| v.to_f32())
            .unwrap_or(DEFAULT_ROPE_FREQUENCY_SLIDING);
        let linear_scaling = md("rope.scaling.type")
            .ok()
            .and_then(|v| v.to_string().ok().cloned())
            .is_none_or(|kind| kind == "linear");
        let rope_scale = md("rope.scaling.factor")
            .and_then(|v| v.to_f32())
            .ok()
            .filter(|factor| linear_scaling && *factor > 0.0)
            .unwrap_or(1.0);
        if head_count_kv == 0 || !head_count.is_multiple_of(head_count_kv) {
            candle_core::bail!("invalid head counts {head_count}/{head_count_kv}");
        }

        // llama.cpp: Gemma 3 27B scales by n_embd / n_head, the others by the
        // key length (query_pre_attn_scalar in the reference config).
        let attn_scale = if block_count == 62 {
            1.0 / ((embedding_length / head_count) as f64).sqrt()
        } else {
            1.0 / (key_length as f64).sqrt()
        };

        let embeddings = TokenEmbeddings::new(mmap, &content, embedding_length)?;
        let norm = RmsNorm::from_qtensor(content.tensor(reader, "output_norm.weight", device)?, rms_norm_eps)?;
        let output = match content.tensor(reader, "output.weight", device) {
            Ok(tensor) => tensor,
            Err(_) => content.tensor(reader, "token_embd.weight", device)?,
        };

        let mut layers = Vec::with_capacity(block_count);
        for layer_idx in 0..block_count {
            let p = format!("blk.{layer_idx}");
            let mut qt = |name: &str| content.tensor(reader, &format!("{p}.{name}.weight"), device);
            let wq = QMatMul::from_qtensor(qt("attn_q")?)?;
            let wk = QMatMul::from_qtensor(qt("attn_k")?)?;
            let wv = QMatMul::from_qtensor(qt("attn_v")?)?;
            let wo = QMatMul::from_qtensor(qt("attn_output")?)?;
            let q_norm = RmsNorm::from_qtensor(qt("attn_q_norm")?, rms_norm_eps)?;
            let k_norm = RmsNorm::from_qtensor(qt("attn_k_norm")?, rms_norm_eps)?;
            let attn_norm = RmsNorm::from_qtensor(qt("attn_norm")?, rms_norm_eps)?;
            let post_attn_norm = RmsNorm::from_qtensor(qt("post_attention_norm")?, rms_norm_eps)?;
            let ffn_norm = RmsNorm::from_qtensor(qt("ffn_norm")?, rms_norm_eps)?;
            let post_ffn_norm = RmsNorm::from_qtensor(qt("post_ffw_norm")?, rms_norm_eps)?;
            let mlp = Mlp {
                gate: QMatMul::from_qtensor(qt("ffn_gate")?)?,
                up: QMatMul::from_qtensor(qt("ffn_up")?)?,
                down: QMatMul::from_qtensor(qt("ffn_down")?)?,
            };
            // Every `pattern`-th layer is global; the rest use the window.
            let is_sliding = (layer_idx + 1) % sliding_window_pattern != 0;
            layers.push(Layer {
                wq,
                wk,
                wv,
                wo,
                q_norm,
                k_norm,
                attn_norm,
                post_attn_norm,
                ffn_norm,
                post_ffn_norm,
                mlp,
                n_head: head_count,
                n_kv_head: head_count_kv,
                head_dim: key_length,
                attn_scale,
                sliding_window: is_sliding.then_some(sliding_window),
                kv_cache: None,
            });
        }

        Ok(Self {
            embeddings,
            embedding_scale: (embedding_length as f64).sqrt(),
            layers,
            norm,
            output: QMatMul::from_qtensor(output)?,
            rotary_local: Rotary::new(key_length, rope_freq_base_local, 1.0, device)?,
            rotary_global: Rotary::new(key_length, rope_freq_base, rope_scale, device)?,
            device: device.clone(),
        })
    }

    pub fn clear_kv_cache(&mut self) {
        for layer in &mut self.layers {
            layer.kv_cache = None;
        }
    }

    /// Logits for the last position of `x` (`(batch, seq_len)` token ids).
    pub fn forward(&mut self, x: &Tensor, index_pos: usize) -> Result<Tensor> {
        let (b_sz, seq_len) = x.dims2()?;
        if b_sz != 1 {
            candle_core::bail!("Gemma 3 runtime supports batch size 1 only");
        }
        let ids = x.flatten_all()?.to_vec1::<u32>()?;
        let end = index_pos + seq_len;
        self.rotary_local.ensure(end, &self.device)?;
        self.rotary_global.ensure(end, &self.device)?;

        let mut hidden = (self
            .embeddings
            .forward(&ids, &self.device)?
            .unsqueeze(0)?
            * self.embedding_scale)?;

        for layer in &mut self.layers {
            let rotary = if layer.sliding_window.is_some() {
                &self.rotary_local
            } else {
                &self.rotary_global
            };
            let residual = &hidden;
            let x = layer.attn_norm.forward(&hidden)?;
            let x = layer.forward_attn(&x, index_pos, rotary)?;
            let x = (layer.post_attn_norm.forward(&x)? + residual)?;

            let residual = &x;
            let y = layer.ffn_norm.forward(&x)?;
            let y = layer.mlp.forward(&y)?;
            hidden = (layer.post_ffn_norm.forward(&y)? + residual)?;
        }

        let last = hidden.i((.., seq_len - 1, ..))?;
        let last = self.norm.forward(&last)?;
        self.output.forward(&last)
    }
}

#[cfg(test)]
mod tests {
    use super::attention_mask;
    use candle_core::Device;

    fn visible(mask: Option<candle_core::Tensor>, rows: usize, cols: usize) -> Vec<Vec<bool>> {
        match mask {
            None => vec![vec![true; cols]; rows],
            Some(mask) => mask
                .squeeze(0)
                .unwrap()
                .squeeze(0)
                .unwrap()
                .to_vec2::<f32>()
                .unwrap()
                .into_iter()
                .map(|row| row.into_iter().map(|v| v == 0.0).collect())
                .collect(),
        }
    }

    #[test]
    fn causal_mask_for_first_chunk() {
        let mask = attention_mask(3, 0, 0, 3, None, &Device::Cpu).unwrap();
        assert_eq!(
            visible(mask, 3, 3),
            vec![
                vec![true, false, false],
                vec![true, true, false],
                vec![true, true, true]
            ]
        );
    }

    #[test]
    fn later_chunk_sees_all_cached_keys() {
        // Two cached keys (positions 0, 1), two new queries at 2 and 3.
        let mask = attention_mask(2, 2, 0, 4, None, &Device::Cpu).unwrap();
        assert_eq!(
            visible(mask, 2, 4),
            vec![vec![true, true, true, false], vec![true, true, true, true]]
        );
    }

    #[test]
    fn sliding_window_limits_lookback() {
        // Window 2: a query sees itself and the previous token only.
        let mask = attention_mask(3, 0, 0, 3, Some(2), &Device::Cpu).unwrap();
        assert_eq!(
            visible(mask, 3, 3),
            vec![
                vec![true, false, false],
                vec![true, true, false],
                vec![false, true, true]
            ]
        );
    }

    #[test]
    fn single_decode_step_needs_no_mask() {
        assert!(attention_mask(1, 7, 4, 4, Some(4), &Device::Cpu).unwrap().is_none());
        assert!(attention_mask(1, 7, 0, 8, None, &Device::Cpu).unwrap().is_none());
    }
}
