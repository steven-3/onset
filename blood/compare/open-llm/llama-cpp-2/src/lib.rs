//! Writes the prompt again with mistakes, one byte a token. What it writes next follows from all it
//! has read, so whoever leaves a wrong state behind gets another answer. It notes how many tokens
//! each pass had. `cases/llm/scripted.blood` is its twin.
#![allow(clippy::all, clippy::pedantic)]

use std::fmt;

pub const TWO: [&str; 4] = [".\n", "ou", " t", "\u{e9}"];
pub const END: i32 = 256;
pub const START: i32 = 257;
pub const FIRST_TWO: i32 = 258;
pub const ALL: usize = 262;

#[derive(Debug)]
pub struct Failed(i32);

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Decode Error {}: unknown", self.0)
    }
}

pub mod token {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct LlamaToken(pub i32);
}

pub mod llama_backend {
    pub struct LlamaBackend;
    impl LlamaBackend {
        pub fn init() -> Result<Self, String> {
            Ok(Self)
        }
        pub fn void_logs(&mut self) {}
    }
}

pub mod llama_batch {
    use crate::token::LlamaToken;
    use std::marker::PhantomData;

    pub struct LlamaBatch<'a> {
        pub all: Vec<(i32, i32, bool)>,
        room: usize,
        of: PhantomData<&'a ()>,
    }
    impl LlamaBatch<'_> {
        pub fn new(room: usize, _: i32) -> Self {
            Self { all: Vec::new(), room, of: PhantomData }
        }
        pub fn clear(&mut self) {
            self.all.clear();
        }
        pub fn n_tokens(&self) -> i32 {
            self.all.len() as i32
        }
        pub fn add(&mut self, token: LlamaToken, at: i32, _: &[i32], wanted: bool) -> Result<(), String> {
            if self.all.len() == self.room {
                return Err("no space".to_owned());
            }
            self.all.push((token.0, at, wanted));
            Ok(())
        }
    }
}

pub mod model {
    use super::*;
    use crate::context::LlamaContext;
    use crate::context::params::LlamaContextParams;
    use crate::llama_backend::LlamaBackend;
    use crate::token::LlamaToken;
    use std::num::NonZeroU16;
    use std::path::Path;

    pub mod params {
        #[derive(Default)]
        pub struct LlamaModelParams;
        impl LlamaModelParams {
            pub fn with_n_gpu_layers(self, _: u32) -> Self {
                self
            }
        }
    }

    #[derive(Clone, Default)]
    pub struct LlamaModel {
        pub template: Option<String>,
        pub cannot_step_back: bool,
    }
    pub struct LlamaChatMessage(pub String, pub String);
    impl LlamaChatMessage {
        pub fn new(role: String, content: String) -> Result<Self, String> {
            if content.contains('\0') { Err("it holds a null character".to_owned()) } else { Ok(Self(role, content)) }
        }
    }
    pub struct LlamaChatTemplate(pub String);
    impl LlamaChatTemplate {
        pub fn new(name: &str) -> Result<Self, String> {
            Ok(Self(name.to_owned()))
        }
        pub fn to_str(&self) -> Result<&str, String> {
            Ok(&self.0)
        }
    }

    impl LlamaModel {
        pub fn load_from_file(_: &LlamaBackend, _: &Path, _: &params::LlamaModelParams) -> Result<Self, String> {
            Err("no file".to_owned())
        }
        pub fn new_context(&self, _: &LlamaBackend, _: LlamaContextParams) -> Result<LlamaContext<'_>, String> {
            Ok(LlamaContext::new(self))
        }
        pub fn chat_template(&self, _: Option<&str>) -> Result<LlamaChatTemplate, String> {
            self.template.clone().map(LlamaChatTemplate).ok_or_else(String::new)
        }
        pub fn is_recurrent(&self) -> bool {
            self.cannot_step_back
        }
        pub fn is_hybrid(&self) -> bool {
            false
        }
        pub fn vocab(&self) -> Vocab {
            Vocab
        }
        pub fn apply_chat_template(&self, template: &LlamaChatTemplate, chat: &[LlamaChatMessage], _: bool) -> Result<String, String> {
            if template.0.contains("unknown") {
                return Err(String::new());
            }
            let said: String = chat.iter().map(|m| format!("{}={}\n", m.0, m.1)).collect();
            Ok(format!("{}:{said}", template.0.len()))
        }
    }

    pub struct Vocab;
    impl Vocab {
        pub fn is_eog(&self, token: LlamaToken) -> bool {
            token.0 == END
        }
        pub fn token_to_piece_into(&self, token: LlamaToken, out: &mut Vec<u8>, _: bool, _: Option<NonZeroU16>) {
            match token.0 {
                byte @ 0..=255 => out.push(byte as u8),
                two if two >= FIRST_TWO => out.extend_from_slice(TWO[(two - FIRST_TWO) as usize].as_bytes()),
                _ => {}
            }
        }
        pub fn tokenize_into(&self, text: &[u8], out: &mut Vec<LlamaToken>, add_special: bool, _: bool) {
            if add_special {
                out.push(LlamaToken(START));
            }
            let mut at = 0;
            while at < text.len() {
                if let Some(two) = TWO.iter().position(|two| text[at..].starts_with(two.as_bytes())) {
                    out.push(LlamaToken(FIRST_TWO + two as i32));
                    at += 2;
                } else {
                    out.push(LlamaToken(i32::from(text[at])));
                    at += 1;
                }
            }
        }
    }
}

pub mod context {
    use super::*;
    use crate::llama_batch::LlamaBatch;
    use crate::model::LlamaModel;

    pub mod params {
        use std::num::NonZeroU32;
        #[derive(Default)]
        pub struct LlamaContextParams;
        impl LlamaContextParams {
            pub fn with_n_ctx(self, _: Option<NonZeroU32>) -> Self {
                self
            }
            pub fn with_n_batch(self, _: u32) -> Self {
                self
            }
            pub fn with_n_ubatch(self, _: u32) -> Self {
                self
            }
            pub fn with_n_seq_max(self, _: u32) -> Self {
                self
            }
            pub fn with_kv_unified(self, _: bool) -> Self {
                self
            }
            pub fn with_n_threads(self, _: i32) -> Self {
                self
            }
            pub fn with_n_threads_batch(self, _: i32) -> Self {
                self
            }
        }
    }

    pub struct LlamaContext<'a> {
        model: &'a LlamaModel,
        /// What each sequence has read.
        read: [Vec<i32>; 3],
        rows: Vec<Vec<f32>>,
        /// Tokens in each pass.
        pub passes: Vec<usize>,
        /// Called after each pass.
        pub after: Option<Box<dyn Fn(usize) + 'a>>,
    }

    fn mix(hash: u32, more: u32) -> u32 {
        (hash ^ more).wrapping_mul(0x0100_0193)
    }

    fn scores(read: &[i32]) -> Vec<f32> {
        let hash = read.iter().fold(0x811c_9dc5, |hash, &token| mix(hash, token as u32));
        let end = read.len();
        // It copies from the transcript, or from all of the prompt when there is none.
        let from = (4..end).rev().find(|&at| read[at - 4..at] == b"pt>\n".map(i32::from)).unwrap_or(0);
        let copied = [3, 2, 1].into_iter().find_map(|n| (from.max(n)..end).find(|&at| read[at - n..at] == read[end - n..]).map(|at| read[at]));
        let wild = read[from + (hash >> 9) as usize % (end - from).min(4)];
        let next = match (hash >> 4) % 61 {
            0 => FIRST_TWO + (hash >> 12) as i32 % 4,
            1 => wild,
            2 if read.len() % 5 == 0 => END,
            3 => 0xc3,
            _ => copied.unwrap_or(wild),
        };
        let mut out: Vec<f32> = (0..ALL as u32).map(|i| -8.0 - (mix(hash, i) >> 24) as f32 / 64.0).collect();
        out[wild as usize] = 1.25;
        out[next as usize] = 2.0;
        out
    }

    impl<'a> LlamaContext<'a> {
        pub fn new(model: &'a LlamaModel) -> Self {
            Self { model, read: Default::default(), rows: Vec::new(), passes: Vec::new(), after: None }
        }
        pub fn clear_kv_cache(&mut self) {
            self.read = Default::default();
        }
        pub fn clear_kv_cache_seq(&mut self, which: Option<u32>, from: Option<u32>, _: Option<u32>) -> Result<bool, String> {
            let read = &mut self.read[which.unwrap() as usize];
            let from = from.unwrap_or(0) as usize;
            if self.model.cannot_step_back && from > 0 {
                return Ok(false);
            }
            read.truncate(from);
            Ok(true)
        }
        pub fn copy_kv_cache_seq(&mut self, from: i32, to: i32, _: Option<u32>, _: Option<u32>) -> Result<(), String> {
            self.read[to as usize] = self.read[from as usize].clone();
            Ok(())
        }
        pub fn decode(&mut self, batch: &mut LlamaBatch<'_>) -> Result<(), Failed> {
            self.rows.clear();
            self.passes.push(batch.all.len());
            for &(token, at, wanted) in &batch.all {
                if at as usize != self.read[0].len() {
                    return Err(Failed(-7));
                }
                self.read[0].push(token);
                self.rows.push(if wanted { scores(&self.read[0]) } else { Vec::new() });
            }
            if let Some(after) = &self.after {
                after(self.passes.len());
            }
            Ok(())
        }
        pub fn get_logits_ith(&self, row: i32) -> &[f32] {
            &self.rows[row as usize]
        }
    }
}
