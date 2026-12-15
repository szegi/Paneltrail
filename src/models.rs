//! Downloadable models from Hugging Face, stored next to the executable (portable, like `config/`).

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const HUB_BASE_URL: &str = "https://huggingface.co";
const CHUNK: usize = 256 * 1024;

/// The checksums Hugging Face gives for the files below, by the name they get here; the same
/// form as that of `sha256sum`.
const CHECKSUMS: &str = include_str!("models.sha256");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelPack {
    pub repo: &'static str,
    pub file: &'static str,
    pub local_name: &'static str,
    pub bytes: u64,
}

impl ModelPack {
    pub fn url(&self) -> String {
        format!("{HUB_BASE_URL}/{}/resolve/main/{}", self.repo, self.file)
    }

    pub fn path(&self) -> PathBuf {
        models_dir().join(self.local_name)
    }

    pub fn is_installed(&self) -> bool {
        fs::metadata(self.path()).is_ok_and(|m| m.len() == self.bytes)
    }

    /// What the file has to hash to, in hexadecimal.
    pub fn sha256(&self) -> &'static str {
        CHECKSUMS
            .lines()
            .filter_map(|line| line.split_once("  "))
            .find(|(_, name)| *name == self.local_name)
            .map_or("", |(sum, _)| sum)
    }

    #[cfg_attr(not(feature = "onnx"), allow(dead_code))]
    pub fn megabytes(&self) -> u64 {
        self.bytes.div_ceil(1_000_000)
    }
}

/// YOLOv8n fine-tuned on comic panels (`cedarrapidsboy/inkwell-panel-models`).
pub const INKWELL: ModelPack = ModelPack {
    repo: "cedarrapidsboy/inkwell-panel-models",
    file: "best.onnx",
    local_name: "inkwell-panels-yolov8n.onnx",
    bytes: 12_256_396,
};

/// RF-DETR Medium trained on manga panels (`forkger/manga-panel-rfdetr`, Apache-2.0).
pub const RF_DETR_MEDIUM: ModelPack = ModelPack {
    repo: "forkger/manga-panel-rfdetr",
    file: "manga-panel-rfdetr-med-576.onnx",
    local_name: "manga-panel-rfdetr-med-576.onnx",
    bytes: 120_592_688,
};

/// YOLO26n trained on Manga109 panels, ONNX export at 1024
/// (`mednasserallah/manga-panel-detector-yolo26n-onnx`, Apache-2.0).
pub const YOLO26_MANGA: ModelPack = ModelPack {
    repo: "mednasserallah/manga-panel-detector-yolo26n-onnx",
    file: "manga_panel_detector_fp32_1024.onnx",
    local_name: "manga-panel-yolo26n-1024.onnx",
    bytes: 10_068_534,
};

/// YOLOv13n panels + speech bubbles trained on bande dessinée (`Gunnm92/comic-panel-bubble-detection-yolo13n`, Apache-2.0).
pub const YOLO13_PANELS_BUBBLES: ModelPack = ModelPack {
    repo: "Gunnm92/comic-panel-bubble-detection-yolo13n",
    file: "onnx/yolo13n_panel-bubble_det_1024_op18.onnx",
    local_name: "comic-panel-bubble-yolo13n-1024.onnx",
    bytes: 10_484_927,
};

/// RT-DETRv2 panel detector (`binglehaepi/panel-rtdetr`, licence not stated).
pub const RT_DETR_PANELS: ModelPack = ModelPack {
    repo: "binglehaepi/panel-rtdetr",
    file: "model.onnx",
    local_name: "panel-rtdetr-v2-960.onnx",
    bytes: 81_552_680,
};

/// YOLOv8m trained on Manga109 frames, faces, bodies and text (`jongkook90/yolov8_comicbook`, licence not stated).
pub const YOLOV8_MANGA109: ModelPack = ModelPack {
    repo: "jongkook90/yolov8_comicbook",
    file: "train/weights/best.onnx",
    local_name: "manga109-yolov8m.onnx",
    bytes: 103_596_340,
};

/// RF-DETR-Seg 2XLarge comic layout: frames, balloons, narration, SFX
/// (`meangrinch/rfdetr-seg-2xlarge-comic-layout`, non-commercial licence).
pub const RF_DETR_SEG_LAYOUT: ModelPack = ModelPack {
    repo: "meangrinch/rfdetr-seg-2xlarge-comic-layout",
    file: "onnx/rfdetr-seg-2xlarge-comic-layout.onnx",
    local_name: "rfdetr-seg-2xlarge-comic-layout.onnx",
    bytes: 146_164_114,
};

/// RT-DETRv2 speech-balloon and text detector (`ogkalu/comic-text-and-bubble-detector`, Apache-2.0).
pub const COMIC_TEXT_DETECTOR: ModelPack = ModelPack {
    repo: "ogkalu/comic-text-and-bubble-detector",
    file: "detector_int8.onnx",
    local_name: "comic-text-and-bubble-detector-int8.onnx",
    bytes: 43_838_857,
};

/// Manga OCR 2025 (Japanese, vertical and horizontal text), ONNX export (`l0wgear/manga-ocr-2025-onnx`).
pub const MANGA_OCR_ENCODER: ModelPack = ModelPack {
    repo: "l0wgear/manga-ocr-2025-onnx",
    file: "encoder_model.onnx",
    local_name: "manga-ocr-2025-encoder.onnx",
    bytes: 22_356_885,
};

pub const MANGA_OCR_DECODER: ModelPack = ModelPack {
    repo: "l0wgear/manga-ocr-2025-onnx",
    file: "decoder_model.onnx",
    local_name: "manga-ocr-2025-decoder.onnx",
    bytes: 118_053_454,
};

pub const MANGA_OCR_VOCAB: ModelPack = ModelPack {
    repo: "l0wgear/manga-ocr-2025-onnx",
    file: "vocab.txt",
    local_name: "manga-ocr-2025-vocab.txt",
    bytes: 24_072,
};

/// PaddleOCR v5 mobile (`PaddlePaddle/*_onnx`, Apache-2.0): a line detector and one recogniser per
/// script, each with its character list in `inference.yml`.
macro_rules! paddle {
    ($repo:literal, $file:literal, $local:literal, $bytes:expr) => {
        ModelPack {
            repo: concat!("PaddlePaddle/", $repo),
            file: $file,
            local_name: concat!("ppocrv5/", $local),
            bytes: $bytes,
        }
    };
}

pub const PADDLE_LINES: ModelPack = paddle!(
    "PP-OCRv5_mobile_det_onnx",
    "inference.onnx",
    "lines.onnx",
    4_826_518
);
pub const PADDLE_LATIN: ModelPack = paddle!(
    "latin_PP-OCRv5_mobile_rec_onnx",
    "inference.onnx",
    "latin.onnx",
    8_042_023
);
pub const PADDLE_LATIN_CONFIG: ModelPack = paddle!(
    "latin_PP-OCRv5_mobile_rec_onnx",
    "inference.yml",
    "latin.yml",
    6_817
);
pub const PADDLE_CYRILLIC: ModelPack = paddle!(
    "cyrillic_PP-OCRv5_mobile_rec_onnx",
    "inference.onnx",
    "cyrillic.onnx",
    8_048_799
);
pub const PADDLE_CYRILLIC_CONFIG: ModelPack = paddle!(
    "cyrillic_PP-OCRv5_mobile_rec_onnx",
    "inference.yml",
    "cyrillic.yml",
    6_991
);
pub const PADDLE_KOREAN: ModelPack = paddle!(
    "korean_PP-OCRv5_mobile_rec_onnx",
    "inference.onnx",
    "korean.onnx",
    13_418_787
);
pub const PADDLE_KOREAN_CONFIG: ModelPack = paddle!(
    "korean_PP-OCRv5_mobile_rec_onnx",
    "inference.yml",
    "korean.yml",
    96_039
);
pub const PADDLE_CHINESE: ModelPack = paddle!(
    "PP-OCRv5_mobile_rec_onnx",
    "inference.onnx",
    "chinese.onnx",
    16_534_782
);
pub const PADDLE_CHINESE_CONFIG: ModelPack = paddle!(
    "PP-OCRv5_mobile_rec_onnx",
    "inference.yml",
    "chinese.yml",
    148_345
);
pub const PADDLE_ARABIC: ModelPack = paddle!(
    "arabic_PP-OCRv5_mobile_rec_onnx",
    "inference.onnx",
    "arabic.onnx",
    7_998_947
);
pub const PADDLE_ARABIC_CONFIG: ModelPack = paddle!(
    "arabic_PP-OCRv5_mobile_rec_onnx",
    "inference.yml",
    "arabic.yml",
    6_165
);

/// Everything the offline reader needs for all languages but Japanese.
pub const OFFLINE_READER: [ModelPack; 12] = [
    COMIC_TEXT_DETECTOR,
    PADDLE_LINES,
    PADDLE_LATIN,
    PADDLE_LATIN_CONFIG,
    PADDLE_CYRILLIC,
    PADDLE_CYRILLIC_CONFIG,
    PADDLE_KOREAN,
    PADDLE_KOREAN_CONFIG,
    PADDLE_CHINESE,
    PADDLE_CHINESE_CONFIG,
    PADDLE_ARABIC,
    PADDLE_ARABIC_CONFIG,
];

/// Everything the offline Japanese balloon reader needs.
pub const LOCAL_MANGA_READER: [ModelPack; 4] = [
    COMIC_TEXT_DETECTOR,
    MANGA_OCR_ENCODER,
    MANGA_OCR_DECODER,
    MANGA_OCR_VOCAB,
];

/// MobileSAM, for cutting objects out of a page (`Acly/MobileSAM`, MIT).
pub const MOBILE_SAM_ENCODER: ModelPack = ModelPack {
    repo: "Acly/MobileSAM",
    file: "mobile_sam_image_encoder.onnx",
    local_name: "mobile-sam-encoder.onnx",
    bytes: 28_157_093,
};

pub const MOBILE_SAM_DECODER: ModelPack = ModelPack {
    repo: "Acly/MobileSAM",
    file: "sam_mask_decoder_single.onnx",
    local_name: "mobile-sam-decoder-single.onnx",
    bytes: 16_501_323,
};

pub const SEGMENTER: [ModelPack; 2] = [MOBILE_SAM_ENCODER, MOBILE_SAM_DECODER];

/// Depth Anything V2 Small (`onnx-community/depth-anything-v2-small`, Apache-2.0): how near
/// everything in a picture is, for the depth effect.
pub const DEPTH_ANYTHING: ModelPack = ModelPack {
    repo: "onnx-community/depth-anything-v2-small",
    file: "onnx/model_quantized.onnx",
    local_name: "depth-anything-v2-small-int8.onnx",
    bytes: 27_258_801,
};

/// Real-ESRGAN `realesr-general-x4v3` (`thisismert/real-esrgan-onnx`, BSD-3-Clause): enlarges
/// small pages and removes their noise.
pub const UPSCALER: ModelPack = ModelPack {
    repo: "thisismert/real-esrgan-onnx",
    file: "onnx/realesr-general-x4v3_fp16.onnx",
    local_name: "realesr-general-x4v3-fp16.onnx",
    bytes: 2_444_976,
};

/// Manga Colorization v2 (`Faridzar/manga-colorization-v2-onnx`): colors for black-and-white
/// pages.
pub const COLORIZER: ModelPack = ModelPack {
    repo: "Faridzar/manga-colorization-v2-onnx",
    file: "manga-colorize-f16s.onnx",
    local_name: "manga-colorization-v2-fp16.onnx",
    bytes: 61_712_454,
};

/// EmbeddingGemma 2 (`onnx-community/embeddinggemma-2-ONNX`, Apache-2.0), only the part for text:
/// how near the names of two series are. The model, its weights and the tokenizer.
pub const SERIES_NAMES: [ModelPack; 3] = [
    ModelPack {
        repo: "onnx-community/embeddinggemma-2-ONNX",
        file: "onnx/model_q4.onnx",
        local_name: "embeddinggemma-2/model_q4.onnx",
        bytes: 490_742,
    },
    ModelPack {
        repo: "onnx-community/embeddinggemma-2-ONNX",
        file: "onnx/model_q4.onnx_data",
        local_name: "embeddinggemma-2/model_q4.onnx_data",
        bytes: 174_028_800,
    },
    ModelPack {
        repo: "onnx-community/embeddinggemma-2-ONNX",
        file: "tokenizer.json",
        local_name: "embeddinggemma-2/tokenizer.json",
        bytes: 32_170_510,
    },
];

/// The four files of a Transformers.js seq2seq export (quantized encoder, merged decoder with
/// KV cache, tokenizer and config), stored in their own folder under `models/`.
macro_rules! seq2seq_pack {
    ($repo:literal, $dir:literal, $encoder:expr, $decoder:expr, $tokenizer:expr, $config:expr) => {
        [
            ModelPack {
                repo: $repo,
                file: "onnx/encoder_model_quantized.onnx",
                local_name: concat!($dir, "/encoder.onnx"),
                bytes: $encoder,
            },
            ModelPack {
                repo: $repo,
                file: "onnx/decoder_model_merged_quantized.onnx",
                local_name: concat!($dir, "/decoder.onnx"),
                bytes: $decoder,
            },
            ModelPack {
                repo: $repo,
                file: "tokenizer.json",
                local_name: concat!($dir, "/tokenizer.json"),
                bytes: $tokenizer,
            },
            ModelPack {
                repo: $repo,
                file: "config.json",
                local_name: concat!($dir, "/config.json"),
                bytes: $config,
            },
        ]
    };
}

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

pub fn total_megabytes(packs: &[ModelPack]) -> u64 {
    packs
        .iter()
        .map(|p| p.bytes)
        .sum::<u64>()
        .div_ceil(1_000_000)
}

/// `models` in the folder for data, or `PANELTRAIL_MODELS_DIR` when set (to share models between builds).
pub fn models_dir() -> PathBuf {
    // The second name is from before the program was renamed.
    let dir = ["PANELTRAIL_MODELS_DIR", "KOMAZ_MODELS_DIR"]
        .iter()
        .find_map(std::env::var_os);
    if let Some(dir) = dir {
        return PathBuf::from(dir);
    }
    crate::state::data_dir().join("models")
}

fn hexadecimal(hash: Sha256) -> String {
    let sum = hash.finalize();
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The checksum of a file, or `None` when `go_on`, which is told how many more bytes were read,
/// says to stop.
pub fn sha256_of(
    path: &Path,
    mut go_on: impl FnMut(u64) -> bool,
) -> std::io::Result<Option<String>> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 4 * 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(Some(hexadecimal(hash)));
        }
        hash.update(&buffer[..read]);
        if !go_on(read as u64) {
            return Ok(None);
        }
    }
}

/// Lets go of a model file, which could not be deleted otherwise.
pub fn unload(path: &Path) {
    #[cfg(feature = "llama")]
    crate::translate::llm::unload(path);
    #[cfg(not(feature = "llama"))]
    let _ = path;
}

/// Downloads a pack into `models/`, reporting `(received, total)` as it goes.
/// Writes to a `.part` file first so an interrupted download never looks installed.
pub fn download(pack: ModelPack, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf, String> {
    let target = pack.path();
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create models folder: {e}"))?;
    }
    let response = crate::http::agent()
        .get(&pack.url())
        .config()
        // The agent's limit is for the whole exchange, far too short for a model of a gigabyte
        // on a slow line. Here only a stalled connection ends the download.
        .timeout_global(None)
        .timeout_connect(Some(std::time::Duration::from_secs(30)))
        .timeout_per_read(Some(std::time::Duration::from_secs(60)))
        .build()
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download failed: HTTP {}", response.status()));
    }
    let mut reader = response
        .into_body()
        .into_with_config()
        .limit(pack.bytes * 2)
        .reader();

    let partial = target.with_extension("part");
    let mut file = fs::File::create(&partial).map_err(|e| format!("Cannot write model: {e}"))?;
    let mut buffer = vec![0u8; CHUNK];
    let mut received = 0u64;
    let mut hash = Sha256::new();
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("Cannot write model: {e}"))?;
        hash.update(&buffer[..read]);
        received += read as u64;
        progress(received, pack.bytes);
    }
    drop(file);
    if received != pack.bytes {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "Downloaded {received} bytes, expected {}",
            pack.bytes
        ));
    }
    if hexadecimal(hash) != pack.sha256() {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "{} is not the file that was expected (its checksum differs), so it was not kept",
            pack.local_name
        ));
    }
    fs::rename(&partial, &target).map_err(|e| format!("Cannot install model: {e}"))?;
    Ok(target)
}
