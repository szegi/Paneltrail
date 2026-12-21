//! The translation models to download: OPUS-MT pairs, NLLB-200, M2M100 and the GGUF translators
//! (EuroLLM, Gemma 3, Hy-MT2, LFM2, SmolLM2, Phi-4-mini).

use super::ModelPack;

/// OPUS-MT language pairs (Helsinki-NLP, CC-BY-4.0, Transformers.js exports by Xenova),
/// with Japanese to English for the offline manga reader.
pub const OPUS_MT: [(&str, &str, [ModelPack; 4]); 10] = [
    (
        "pl",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-pl-en",
            "opus-mt-pl-en",
            52095390,
            59402168,
            6118576,
            1376
        ),
    ),
    (
        "es",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-es-en",
            "opus-mt-es-en",
            52899742,
            60212804,
            6262682,
            1433
        ),
    ),
    (
        "de",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-de-en",
            "opus-mt-de-en",
            49366942,
            56652404,
            5498450,
            1376
        ),
    ),
    (
        "fr",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-fr-en",
            "opus-mt-fr-en",
            50090398,
            57381512,
            5637839,
            1411
        ),
    ),
    (
        "it",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-it-en",
            "opus-mt-it-en",
            60773278,
            68147852,
            7942314,
            1376
        ),
    ),
    (
        "ja",
        "en",
        seq2seq_pack!(
            "Xenova/opus-mt-ja-en",
            "opus-mt-ja-en",
            50705822,
            58001744,
            5991485,
            1376
        ),
    ),
    (
        "en",
        "es",
        seq2seq_pack!(
            "Xenova/opus-mt-en-es",
            "opus-mt-en-es",
            52899742,
            60212804,
            6262682,
            1468
        ),
    ),
    (
        "en",
        "de",
        seq2seq_pack!(
            "Xenova/opus-mt-en-de",
            "opus-mt-en-de",
            49366942,
            56652404,
            5498450,
            1411
        ),
    ),
    (
        "en",
        "fr",
        seq2seq_pack!(
            "Xenova/opus-mt-en-fr",
            "opus-mt-en-fr",
            50090398,
            57381512,
            5637839,
            1411
        ),
    ),
    (
        "en",
        "it",
        seq2seq_pack!(
            "Xenova/opus-mt-en-it",
            "opus-mt-en-it",
            60597150,
            67970348,
            7904597,
            1376
        ),
    ),
];

/// NLLB-200 distilled 600M (Meta, CC-BY-NC-4.0): 200 languages in one model.
pub const NLLB_200: [ModelPack; 4] = seq2seq_pack!(
    "Xenova/nllb-200-distilled-600M",
    "nllb-200-distilled-600m",
    419_120_483,
    475_505_771,
    17_331_224,
    873
);

/// M2M100 418M (Meta, MIT): 100 languages, any direction.
pub const M2M100: [ModelPack; 4] = seq2seq_pack!(
    "Xenova/m2m100_418M",
    "m2m100-418m",
    287_856_370,
    344_128_178,
    7_988_527,
    908
);

/// EuroLLM 1.7B Instruct, Q4_K_M (Unbabel and partners, Apache-2.0): the EU languages and more.
pub const EUROLLM_GGUF: ModelPack = ModelPack {
    repo: "QuantFactory/EuroLLM-1.7B-Instruct-GGUF",
    file: "EuroLLM-1.7B-Instruct.Q4_K_M.gguf",
    local_name: "eurollm-1.7b-instruct-q4km.gguf",
    bytes: 1_045_156_992,
};

/// Gemma 3 1B instruct, Q4_K_M (Google, Gemma terms of use).
pub const GEMMA3_1B_GGUF: ModelPack = ModelPack {
    repo: "ggml-org/gemma-3-1b-it-GGUF",
    file: "gemma-3-1b-it-Q4_K_M.gguf",
    local_name: "gemma-3-1b-it-q4km.gguf",
    bytes: 806_058_240,
};

/// Hunyuan-MT 2 1.8B, Q4_K_M (Tencent): a translation-only model for 33 languages.
pub const HY_MT2_GGUF: ModelPack = ModelPack {
    repo: "tencent/Hy-MT2-1.8B-GGUF",
    file: "Hy-MT2-1.8B-Q4_K_M.gguf",
    local_name: "hy-mt2-1.8b-q4km.gguf",
    bytes: 1_133_080_448,
};

/// LFM2 350M, Q4_K_M (Liquid AI, LFM Open License 1.0): an ultra-light model for phones and PCs.
pub const LFM2_350M_GGUF: ModelPack = ModelPack {
    repo: "LiquidAI/LFM2-350M-GGUF",
    file: "LFM2-350M-Q4_K_M.gguf",
    local_name: "lfm2-350m-q4km.gguf",
    bytes: 229_309_376,
};

/// LFM2 1.2B, Q4_K_M (Liquid AI, LFM Open License 1.0).
pub const LFM2_1B_GGUF: ModelPack = ModelPack {
    repo: "LiquidAI/LFM2-1.2B-GGUF",
    file: "LFM2-1.2B-Q4_K_M.gguf",
    local_name: "lfm2-1.2b-q4km.gguf",
    bytes: 730_893_248,
};

/// SmolLM2 360M instruct, Q8_0 (Hugging Face, Apache-2.0): the only quantization the project publishes.
pub const SMOLLM2_360M_GGUF: ModelPack = ModelPack {
    repo: "HuggingFaceTB/SmolLM2-360M-Instruct-GGUF",
    file: "smollm2-360m-instruct-q8_0.gguf",
    local_name: "smollm2-360m-instruct-q8.gguf",
    bytes: 386_404_992,
};

/// SmolLM2 1.7B instruct, Q4_K_M (Hugging Face, Apache-2.0).
pub const SMOLLM2_1B_GGUF: ModelPack = ModelPack {
    repo: "HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF",
    file: "smollm2-1.7b-instruct-q4_k_m.gguf",
    local_name: "smollm2-1.7b-instruct-q4km.gguf",
    bytes: 1_055_609_536,
};

/// Phi-4-mini instruct 3.8B, Q4_K_M (Microsoft, MIT; bartowski's quantization).
pub const PHI4_MINI_GGUF: ModelPack = ModelPack {
    repo: "bartowski/microsoft_Phi-4-mini-instruct-GGUF",
    file: "microsoft_Phi-4-mini-instruct-Q4_K_M.gguf",
    local_name: "phi-4-mini-instruct-q4km.gguf",
    bytes: 2_491_874_688,
};
