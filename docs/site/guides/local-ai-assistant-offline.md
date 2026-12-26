---
title: "Run a local AI assistant offline — no GPU required"
nav_order: 3
seo_title: "Offline Local AI Assistant on CPU (Raspberry Pi, No GPU) | Fyr"
description: "Run a private, offline AI chat assistant on a Raspberry Pi or any PC without a GPU: which GGUF models to pick for 4, 8 and 16 GB of RAM, where to download them, and how to load them in Fyr."
nav_title: "Local AI assistant"
lead: "Chat with Qwen3, LFM2, Gemma 3, Qwen2.5, Llama 3.2, or Phi-3.5 language models entirely on your own CPU — on a Raspberry Pi 5, a mini PC, or a desktop — with prompts that never leave your network."
published: 2026-10-26
totalTime: "PT30M"
updated: 2026-12-17
---

Fyr includes an **Assistant** page backed by a native Rust inference runtime (built on [Candle](https://github.com/huggingface/candle)) that runs quantized **GGUF** models on the CPU. There is no GPU requirement, no cloud API, and no separate model server to install: the model file sits in Fyr's data directory and replies stream into the browser token by token.

## How fast is CPU inference?

Inference uses the CPU's SIMD instructions: **NEON** on ARM (aarch64, including Raspberry Pi 4 and 5) and **AVX2/FMA** on x86_64. Speed depends mostly on model size and memory bandwidth, so small quantized models are the sweet spot for single-board computers. Fyr logs the prompt-processing and generation speed (tokens per second) of every run in its server log, so you can measure your own hardware instead of guessing.

## Pick a model for your RAM

These recommendations come from Fyr's curated model catalog, lightest first. All are instruct (chat) models in GGUF format with tokenizer metadata. *RAM while answering* is the working memory measured on an x86_64 CPU; leave room for the operating system on top.

| Your system | Model | Quantization | Download | RAM while answering |
| --- | --- | --- | --- | --- |
| 4 GB RAM (Raspberry Pi 4/5 4 GB, old laptops) | LFM2.5-1.2B-Instruct | Q4_K_M | ~0.7 GB | ~2.2 GB |
| 8 GB RAM (Raspberry Pi 5 8 GB, laptops, mini PCs) — recommended | Qwen3-1.7B | Q4_K_M | ~1.1 GB | ~3.7 GB |
| 8 GB RAM, alternative | LFM2-2.6B | Q4_K_M | ~1.6 GB | ~4.1 GB |
| 8 GB RAM, multilingual | Gemma 3 4B IT | Q4_K_M | ~2.5 GB | ~5.2 GB |
| 12–16 GB RAM | Qwen3-4B-Instruct-2507 | Q4_K_M | ~2.5 GB | ~7.2 GB |
| 16 GB+ RAM | Qwen2.5-7B-Instruct | Q4_K_M | ~4.7 GB | plan ~14 GB |
| 32 GB+ RAM | Qwen2.5-14B-Instruct | Q4_K_M | ~9.0 GB | plan ~27 GB |

The catalog also lists Qwen2.5-3B-Instruct (Q6_K, the previous default), Llama-3.2-3B-Instruct (about 5.9 GB of RAM) and Phi-3.5-mini-instruct (about 5.2 GB, strongest in English) as alternatives. On a 4-core x86_64 CPU, LFM2.5-1.2B writes about 24 tokens per second, Qwen3-1.7B about 17, and Gemma 3 4B and Qwen3-4B-Instruct-2507 about 8.

Rule of thumb: plan for roughly **three times the model file size** in RAM, because Fyr's CPU runtime repacks the weights into a faster layout and keeps the originals too. Larger models and higher-precision quantizations (Q8 vs. Q4) use more memory and run slower. If replies are slow, step down a tier.

Fyr's runtime currently supports the **Qwen2**, **Qwen3**, **LFM2** (Liquid AI LFM2/LFM2.5), **Gemma 3**, **Llama** (including Mistral and TinyLlama), and **Phi-2/Phi-3/Phi-3.5** GGUF architectures. Prompts use the chat template stored in the model file, so each model gets the format it was trained on. Hybrid Qwen3 models run with thinking switched off so answers start right away. Models with a reasoning mode that emit `<think>…</think>` blocks are shown with a collapsible *Thinking* section.

LFM2 models use the LFM Open License v1.0, which limits commercial use to organisations under USD 10M in annual revenue; Qwen3 models are Apache-2.0; Gemma 3 models use the Gemma Terms of Use.

## Step 1: Install Fyr {#install}

Use the hosted installer on the machine that will run the model:

```sh
curl -fsSL https://fyr.guide/install.sh | sh
```

Default Docker images are optimized for newer CPUs (AVX2 on x86_64, dotprod on ARM). On older hardware that fails with an *illegal instruction* error, use the legacy images via the installer's `--legacy` shortcut. All options are in the [installation guide](/#installation).

## Step 2: Download a GGUF model {#download}

Open **Content Manager → Models**. When the folder is empty, Fyr shows the curated recommendations from its catalog, and entries with a direct download link can be queued with one click. You can also download GGUF files yourself from [Hugging Face](https://huggingface.co/models?library=gguf&sort=trending) — for example `unsloth/Qwen3-1.7B-GGUF` or `LiquidAI/LFM2.5-1.2B-Instruct-GGUF` — and upload the `.gguf` file in Content Manager. Fyr checks the GGUF header and moves the file into its `models/` folder.

Some Llama downloads require accepting a license on Hugging Face first; in that case Content Manager links to the source page instead of downloading directly. Fyr loads single-file GGUF models only: split downloads (`-00001-of-00003.gguf`) will not work.

An existing installation keeps its own copy of the catalog (`curated-content.json` in the data folder) across upgrades. Delete that file and restart Fyr to get the current recommendations.

## Step 3: Load the model and chat {#chat}

Open **Assistant**, select the model in the Model Library, and send a prompt. Fyr loads the model automatically, shows a *Thinking* indicator right away, and streams the reply as it is generated. Fyr keeps one model in memory at a time and loads it again by itself after a restart or power cut, so the Assistant is ready without anyone opening the page first.

## Step 4: Choose a response mode {#tune}

Pick the mode under the prompt box. The assistant also sends the last six messages as context, so follow-up questions work.

| Mode | Settings | Use it for |
| --- | --- | --- |
| Precise | temperature 0.1, up to 512 tokens | Focused, factual answers |
| Balanced (default) | temperature 0.2, up to 512 tokens | Concise, reliable answers |
| Creative | temperature 0.7, up to 1024 tokens | Longer, more varied writing |

The context window defaults to 2,048 tokens and expands automatically to 8,192 on machines with more than 16 GB of RAM.

## Performance tips for Raspberry Pi and small PCs

- Start with Qwen3-1.7B (or LFM2.5-1.2B on 4 GB boards) and only move up a tier if you have the RAM and can accept slower replies.
- Fyr sizes its inference thread pool to the CPU cores available to the container; override it with `FYR_AI_THREADS=<n>` if the machine also has other work to do.
- Check the server startup log: it reports which CPU features the binary uses versus what the hardware supports. On ARM boards that support `dotprod` but run a build without it, a custom image built with `--build-arg RUST_TARGET_FEATURES=+dotprod` speeds up quantized inference.
- Building from source on the target machine with `RUSTFLAGS="-C target-cpu=native"` tunes the binary to that exact CPU (see *Advanced Setup* in the [installation guide](/#installation)).

## Troubleshooting

- **Upload rejected:** the file must be a `.gguf` with GGUF magic bytes and a plain file name.
- **Loads but will not generate:** confirm the architecture is Qwen2, Qwen3, LFM2, Gemma 3, Llama, or Phi-3, and that the GGUF includes tokenizer metadata.
- **Slow or out of memory:** choose a smaller model or quantization. Allow about three times the file size in RAM.

Full details are in the [AI Assistant section of the User Manual](/docs/user-manual/#3b-using-the-ai-assistant) and the [Candle integration notes in the Developer Manual](/docs/developer-manual/#11-ai-integration-with-candle).
