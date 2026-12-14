//! Runs a small GGUF translation model in-process with llama.cpp.
//! One model stays loaded; switching engines swaps it.

use super::offline::Prompt;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const CONTEXT_TOKENS: u32 = 1024;
const SLACK_TOKENS: usize = 32;
const LONGEST_TRANSLATION_TOKENS: usize = 384;

fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut backend = LlamaBackend::init().map_err(|e| format!("llama.cpp failed: {e}"))?;
            backend.void_logs();
            Ok(backend)
        })
        .as_ref()
        .map_err(Clone::clone)
}

static LOADED: Mutex<Option<(PathBuf, LlamaModel)>> = Mutex::new(None);

/// Lets go of a model, whose file cannot be deleted while it is loaded.
pub fn unload(path: &Path) {
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if loaded.as_ref().is_some_and(|(p, _)| p == path) {
        *loaded = None;
    }
}

/// Generates the model's answer to `prompt`, greedy, sized for a translation of `source_chars`.
pub fn generate(path: &Path, prompt: &Prompt, source_chars: usize) -> Result<String, String> {
    let backend = backend()?;
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if loaded.as_ref().is_none_or(|(p, _)| p != path) {
        *loaded = None;
        let model = LlamaModel::load_from_file(backend, path, &LlamaModelParams::default())
            .map_err(|e| format!("Cannot load {}: {e}", path.display()))?;
        *loaded = Some((path.to_path_buf(), model));
    }
    let (_, model) = loaded.as_ref().expect("just loaded");

    let mut chat = Vec::new();
    if let Some(system) = &prompt.system {
        chat.push(
            LlamaChatMessage::new("system".into(), system.clone()).map_err(|e| e.to_string())?,
        );
    }
    chat.push(
        LlamaChatMessage::new("user".into(), prompt.user.clone()).map_err(|e| e.to_string())?,
    );
    let template = model
        .chat_template(None)
        .map_err(|e| format!("The model has no chat template: {e}"))?;
    let text = model
        .apply_chat_template(&template, &chat, true)
        .map_err(|e| format!("Cannot build the prompt: {e}"))?;

    let vocab = model.vocab();
    let mut tokens = vocab.tokenize(text.as_bytes(), false, true);
    if vocab.should_add_bos() && tokens.first() != Some(&vocab.bos()) {
        tokens.insert(0, vocab.bos());
    }
    let budget = (source_chars + SLACK_TOKENS)
        .min(LONGEST_TRANSLATION_TOKENS)
        .min((CONTEXT_TOKENS as usize).saturating_sub(tokens.len()));
    if budget == 0 {
        return Err("The balloon is too long for this model".into());
    }

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) as i32;
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT_TOKENS))
        .with_n_batch(CONTEXT_TOKENS)
        .with_n_threads(threads)
        .with_n_threads_batch(threads);
    let mut context = model
        .new_context(backend, params)
        .map_err(|e| format!("Cannot start llama.cpp: {e}"))?;

    let mut batch = LlamaBatch::new(CONTEXT_TOKENS as usize, 1);
    let last = tokens.len() - 1;
    for (i, token) in tokens.iter().enumerate() {
        batch
            .add(*token, i as i32, &[0], i == last)
            .map_err(|e| e.to_string())?;
    }
    context
        .decode(&mut batch)
        .map_err(|e| format!("llama.cpp failed: {e}"))?;

    let mut sampler = LlamaSampler::greedy();
    let mut output = Vec::new();
    let mut position = tokens.len() as i32;
    for _ in 0..budget {
        let token = sampler.sample(&context, batch.n_tokens() - 1);
        if vocab.is_eog(token) {
            break;
        }
        output.extend(vocab.token_to_piece(token, false, None));
        batch.clear();
        batch
            .add(token, position, &[0], true)
            .map_err(|e| e.to_string())?;
        position += 1;
        context
            .decode(&mut batch)
            .map_err(|e| format!("llama.cpp failed: {e}"))?;
    }
    Ok(String::from_utf8_lossy(&output).into_owned())
}
