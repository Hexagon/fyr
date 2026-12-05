//! Renders a model's own chat template (`tokenizer.chat_template` in the
//! GGUF) with MiniJinja, so models whose prompt format Fyr does not hard-code
//! still get the turns they were trained on.
//!
//! Templates are Jinja programs supplied by the model file. MiniJinja is a
//! sandbox (no I/O), and rendering is capped by a fuel limit, so a hostile
//! template can at worst fail to render. Every template is checked with a
//! probe conversation when the model loads; one that fails, or that drops
//! the conversation's text, is not used and Fyr falls back to its built-in
//! format for the architecture.

use minijinja::syntax::SyntaxConfig;
use minijinja::{context, Environment, Error, ErrorKind, Value};

/// Upper bound on template work per render (MiniJinja fuel units).
const RENDER_FUEL: u64 = 2_000_000;
/// Templates larger than this are not compiled.
const MAX_TEMPLATE_BYTES: usize = 64 * 1024;

const PROBE_SYSTEM: &str = "fyr-probe-system-5c1e";
const PROBE_USER: &str = "fyr-probe-user-a9d2";
const PROBE_ASSISTANT: &str = "fyr-probe-assistant-37b0";
const PROBE_FOLLOWUP: &str = "fyr-probe-followup-e4f8";

pub struct ChatTemplate {
    env: Environment<'static>,
    bos_token: String,
    eos_token: String,
    /// Strip a leading `bos_token` from the output because the tokenizer
    /// adds BOS itself.
    strip_bos: bool,
    /// The template ignores system messages: the system block is put in
    /// front of the first user message instead.
    merge_system: bool,
}

impl ChatTemplate {
    /// Compile and verify `source`. Returns `None` when the template cannot
    /// be used (with the reason, for the log).
    pub fn new(
        source: &str,
        bos_token: Option<String>,
        eos_token: Option<String>,
        tokenizer_adds_bos: bool,
    ) -> Result<Self, String> {
        if source.len() > MAX_TEMPLATE_BYTES {
            return Err(format!("template is larger than {MAX_TEMPLATE_BYTES} bytes"));
        }
        let mut env = Environment::new();
        // Hugging Face renders chat templates with these Jinja settings.
        env.set_syntax(
            SyntaxConfig::builder()
                .trim_blocks(true)
                .lstrip_blocks(true)
                .build()
                .map_err(|error| error.to_string())?,
        );
        env.set_fuel(Some(RENDER_FUEL));
        env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
        env.add_function("raise_exception", raise_exception);
        env.add_function("strftime_now", strftime_now);
        env.add_template_owned("chat", source.to_string())
            .map_err(|error| format!("template does not compile: {error}"))?;

        let bos_token = bos_token.unwrap_or_default();
        let mut template = Self {
            env,
            strip_bos: tokenizer_adds_bos && !bos_token.is_empty(),
            bos_token,
            eos_token: eos_token.unwrap_or_default(),
            merge_system: false,
        };

        // Some templates drop system messages, others reject them (Mistral
        // raises unless roles alternate user/assistant). Both get the system
        // block in front of the first user message instead.
        let first_error = match template.probe() {
            Ok(true) => return Ok(template),
            Ok(false) => None,
            Err(error) => Some(error),
        };
        template.merge_system = true;
        match template.probe() {
            Ok(true) => Ok(template),
            Ok(false) => Err("template drops parts of the conversation".to_string()),
            Err(error) => Err(format!(
                "probe conversation failed to render: {}",
                first_error.unwrap_or(error)
            )),
        }
    }

    /// Renders the probe conversation and checks that every message's text
    /// appears, in order.
    fn probe(&self) -> Result<bool, Error> {
        let history = [
            ("user".to_string(), PROBE_USER.to_string()),
            ("assistant".to_string(), PROBE_ASSISTANT.to_string()),
        ];
        let text = self.render(PROBE_SYSTEM, &history, PROBE_FOLLOWUP)?;
        let mut rest = text.as_str();
        for needle in [PROBE_SYSTEM, PROBE_USER, PROBE_ASSISTANT, PROBE_FOLLOWUP] {
            match rest.find(needle) {
                Some(index) => rest = &rest[index + needle.len()..],
                None => return Ok(false),
            }
        }
        // Nothing but the generation prompt may follow the last message.
        Ok(!rest.contains(PROBE_FOLLOWUP))
    }

    /// The prompt for `history` (`(role, text)`, oldest first) followed by
    /// the user's `prompt`, ending with the assistant's generation prompt.
    pub fn render(
        &self,
        system: &str,
        history: &[(String, String)],
        prompt: &str,
    ) -> Result<String, Error> {
        let mut messages: Vec<Value> = Vec::with_capacity(history.len() + 2);
        let mut pending_system = self.merge_system && !system.trim().is_empty();
        if !self.merge_system && !system.trim().is_empty() {
            messages.push(context! { role => "system", content => system.trim() });
        }
        let turns = history
            .iter()
            .map(|(role, text)| (if role == "assistant" { "assistant" } else { "user" }, text.as_str()))
            .chain(std::iter::once(("user", prompt)));
        for (role, text) in turns {
            let text = text.trim();
            if role == "user" && pending_system {
                pending_system = false;
                let merged = format!("{}\n\n{text}", system.trim());
                messages.push(context! { role => role, content => merged });
            } else {
                messages.push(context! { role => role, content => text });
            }
        }

        let template = self.env.get_template("chat")?;
        let output = template.render(context! {
            messages => messages,
            add_generation_prompt => true,
            bos_token => &self.bos_token,
            eos_token => &self.eos_token,
            // Hybrid reasoning models (Qwen3) answer directly.
            enable_thinking => false,
        })?;
        if self.strip_bos {
            if let Some(rest) = output.strip_prefix(self.bos_token.as_str()) {
                return Ok(rest.to_string());
            }
        }
        Ok(output)
    }
}

fn raise_exception(message: String) -> Result<Value, Error> {
    Err(Error::new(ErrorKind::InvalidOperation, message))
}

fn strftime_now(format: String) -> Result<String, Error> {
    use std::fmt::Write;
    let mut out = String::new();
    write!(out, "{}", chrono::Local::now().format(&format))
        .map_err(|_| Error::new(ErrorKind::InvalidOperation, "invalid strftime format"))?;
    Ok(out)
}

/// The prompt ends inside an opened `<think>` block (the template starts the
/// model's reasoning for it, as DeepSeek-R1 distills and Qwen3 thinking
/// models do), so the first generated tokens are reasoning.
pub fn ends_in_open_think(prompt: &str) -> bool {
    let Some(open) = prompt.rfind("<think>") else {
        return false;
    };
    !prompt[open..].contains("</think>")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Abridged versions of real templates.
    const CHATML: &str = "{% for message in messages %}{{'<|im_start|>' + message['role'] + '\n' + message['content'] + '<|im_end|>' + '\n'}}{% endfor %}{% if add_generation_prompt %}{{ '<|im_start|>assistant\n' }}{% endif %}";

    const QWEN3_HYBRID: &str = r#"{%- for message in messages %}
{{- '<|im_start|>' + message.role + '\n' + message.content + '<|im_end|>' + '\n' }}
{%- endfor %}
{%- if add_generation_prompt %}
    {{- '<|im_start|>assistant\n' }}
    {%- if enable_thinking is defined and enable_thinking is false %}
        {{- '<think>\n\n</think>\n\n' }}
    {%- endif %}
{%- endif %}"#;

    const GEMMA3: &str = r#"{{ bos_token }}
{%- if messages[0]['role'] == 'system' -%}
    {%- set first_user_prefix = messages[0]['content'] + '

' -%}
    {%- set loop_messages = messages[1:] -%}
{%- else -%}
    {%- set first_user_prefix = "" -%}
    {%- set loop_messages = messages -%}
{%- endif -%}
{%- for message in loop_messages -%}
    {%- if (message['role'] == 'user') != (loop.index0 % 2 == 0) -%}
        {{ raise_exception("Conversation roles must alternate user/assistant/user/assistant/...") }}
    {%- endif -%}
    {%- if (message['role'] == 'assistant') -%}
        {%- set role = "model" -%}
    {%- else -%}
        {%- set role = message['role'] -%}
    {%- endif -%}
    {{ '<start_of_turn>' + role + '
' + (first_user_prefix if loop.first else "") }}
    {%- if message['content'] is string -%}
        {{ message['content'] | trim }}
    {%- endif -%}
    {{ '<end_of_turn>
' }}
{%- endfor -%}
{%- if add_generation_prompt -%}
    {{'<start_of_turn>model
'}}
{%- endif -%}"#;

    /// Phi-3 style template that silently drops system messages.
    const NO_SYSTEM: &str = "{% for message in messages %}{% if message['role'] == 'user' %}{{'<|user|>\n' + message['content'] + '<|end|>\n'}}{% elif message['role'] == 'assistant' %}{{'<|assistant|>\n' + message['content'] + '<|end|>\n'}}{% endif %}{% endfor %}{% if add_generation_prompt %}{{ '<|assistant|>\n' }}{% endif %}";

    const R1_DISTILL: &str = "{{ bos_token }}{% for message in messages %}{% if message['role'] == 'system' %}{{ message['content'] }}{% elif message['role'] == 'user' %}{{ '<｜User｜>' + message['content'] }}{% else %}{{ '<｜Assistant｜>' + message['content'].split('</think>')[-1].strip() + '<｜end▁of▁sentence｜>' }}{% endif %}{% endfor %}{% if add_generation_prompt %}{{ '<｜Assistant｜><think>\n' }}{% endif %}";

    fn history() -> Vec<(String, String)> {
        vec![
            ("user".to_string(), "Hi".to_string()),
            ("assistant".to_string(), "Hello!".to_string()),
        ]
    }

    #[test]
    fn chatml_template_renders_like_built_in_format() {
        let template = ChatTemplate::new(CHATML, None, None, false).unwrap();
        let text = template.render("System text", &history(), "Thanks").unwrap();
        assert_eq!(
            text,
            "<|im_start|>system\nSystem text<|im_end|>\n<|im_start|>user\nHi<|im_end|>\n<|im_start|>assistant\nHello!<|im_end|>\n<|im_start|>user\nThanks<|im_end|>\n<|im_start|>assistant\n"
        );
    }

    #[test]
    fn hybrid_qwen3_template_turns_thinking_off() {
        let template = ChatTemplate::new(QWEN3_HYBRID, None, None, false).unwrap();
        let text = template.render("S", &[], "Q").unwrap();
        assert!(text.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"), "{text:?}");
        assert!(!ends_in_open_think(&text));
    }

    #[test]
    fn gemma_template_merges_system_and_strips_duplicate_bos() {
        let template =
            ChatTemplate::new(GEMMA3, Some("<bos>".into()), Some("<eos>".into()), true).unwrap();
        let text = template.render("System text", &history(), "Thanks").unwrap();
        assert_eq!(
            text,
            "<start_of_turn>user\nSystem text\n\nHi<end_of_turn>\n<start_of_turn>model\nHello!<end_of_turn>\n<start_of_turn>user\nThanks<end_of_turn>\n<start_of_turn>model\n"
        );
        let keep_bos = ChatTemplate::new(GEMMA3, Some("<bos>".into()), None, false).unwrap();
        assert!(keep_bos.render("S", &[], "Q").unwrap().starts_with("<bos><start_of_turn>"));
    }

    #[test]
    fn template_that_raises_on_bad_roles_reports_an_error() {
        let template = ChatTemplate::new(GEMMA3, Some("<bos>".into()), None, true).unwrap();
        let broken = vec![
            ("user".to_string(), "a".to_string()),
            ("user".to_string(), "b".to_string()),
        ];
        let error = template.render("S", &broken, "c").unwrap_err();
        assert!(error.to_string().contains("roles must alternate"), "{error}");
    }

    #[test]
    fn template_without_system_role_gets_system_in_first_user_turn() {
        let template = ChatTemplate::new(NO_SYSTEM, None, None, false).unwrap();
        let text = template.render("System text", &history(), "Thanks").unwrap();
        assert!(text.starts_with("<|user|>\nSystem text\n\nHi<|end|>"), "{text:?}");
        assert!(text.ends_with("<|user|>\nThanks<|end|>\n<|assistant|>\n"));
    }

    /// Mistral-style template that rejects anything but alternating
    /// user/assistant messages.
    const STRICT_ROLES: &str = "{{ bos_token }}{% for message in messages %}{% if (message['role'] == 'user') != (loop.index0 % 2 == 0) %}{{ raise_exception('Conversation roles must alternate user/assistant/user/assistant/...') }}{% endif %}{% if message['role'] == 'user' %}{{ '[INST] ' + message['content'] + ' [/INST]' }}{% else %}{{ message['content'] + eos_token }}{% endif %}{% endfor %}";

    #[test]
    fn template_rejecting_system_role_gets_system_in_first_user_turn() {
        let template = ChatTemplate::new(STRICT_ROLES, Some("<s>".into()), Some("</s>".into()), true).unwrap();
        let text = template.render("System text", &history(), "Thanks").unwrap();
        assert_eq!(text, "[INST] System text\n\nHi [/INST]Hello!</s>[INST] Thanks [/INST]");
    }

    #[test]
    fn reasoning_template_leaves_think_block_open() {
        let template = ChatTemplate::new(R1_DISTILL, Some("<｜begin▁of▁sentence｜>".into()), None, true).unwrap();
        let text = template.render("S", &history(), "Q").unwrap();
        assert!(ends_in_open_think(&text), "{text:?}");
        assert!(text.starts_with('S'), "duplicate BOS stripped: {text:?}");
    }

    #[test]
    fn unusable_templates_are_rejected() {
        assert!(ChatTemplate::new("{% for %}", None, None, false).is_err());
        assert!(ChatTemplate::new("Hello", None, None, false).is_err());
        assert!(ChatTemplate::new("{{ raise_exception('no') }}", None, None, false).is_err());
        let endless = "{% for i in range(100000) %}{% for j in range(100000) %}x{% endfor %}{% endfor %}";
        assert!(ChatTemplate::new(endless, None, None, false).is_err(), "fuel limit stops runaway templates");
    }

    #[test]
    fn open_think_detection() {
        assert!(ends_in_open_think("<|im_start|>assistant\n<think>\n"));
        assert!(!ends_in_open_think("<think>\n\n</think>\n\n"));
        assert!(!ends_in_open_think("plain"));
    }
}
