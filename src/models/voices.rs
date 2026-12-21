//! The voices to download for reading balloons aloud.

use super::ModelPack;

macro_rules! supertonic {
    ($file:literal, $local:literal, $bytes:expr) => {
        ModelPack {
            repo: "Supertone/supertonic-3",
            file: $file,
            local_name: concat!("supertonic-3/", $local),
            bytes: $bytes,
        }
    };
}

/// Supertonic 3 (Supertone, BigScience OpenRAIL-M): 31 languages, ten speakers.
pub const SUPERTONIC: [ModelPack; 16] = [
    supertonic!(
        "onnx/duration_predictor.onnx",
        "duration_predictor.onnx",
        3_700_147
    ),
    supertonic!("onnx/text_encoder.onnx", "text_encoder.onnx", 36_416_150),
    supertonic!(
        "onnx/vector_estimator.onnx",
        "vector_estimator.onnx",
        256_534_781
    ),
    supertonic!("onnx/vocoder.onnx", "vocoder.onnx", 101_424_195),
    supertonic!("onnx/tts.json", "tts.json", 8_253),
    supertonic!("onnx/unicode_indexer.json", "unicode_indexer.json", 277_676),
    supertonic!("voice_styles/F1.json", "F1.json", 292_046),
    supertonic!("voice_styles/F2.json", "F2.json", 292_423),
    supertonic!("voice_styles/F3.json", "F3.json", 290_794),
    supertonic!("voice_styles/F4.json", "F4.json", 291_808),
    supertonic!("voice_styles/F5.json", "F5.json", 291_479),
    supertonic!("voice_styles/M1.json", "M1.json", 291_748),
    supertonic!("voice_styles/M2.json", "M2.json", 292_055),
    supertonic!("voice_styles/M3.json", "M3.json", 290_198),
    supertonic!("voice_styles/M4.json", "M4.json", 291_522),
    supertonic!("voice_styles/M5.json", "M5.json", 291_469),
];

macro_rules! two_files {
    ($repo:literal, $model:literal, $dir:literal, $model_bytes:expr, $second:literal, $second_bytes:expr) => {
        [
            ModelPack {
                repo: $repo,
                file: $model,
                local_name: concat!($dir, "/model.onnx"),
                bytes: $model_bytes,
            },
            ModelPack {
                repo: $repo,
                file: $second,
                local_name: concat!($dir, "/", $second),
                bytes: $second_bytes,
            },
        ]
    };
}

/// MMS-TTS (Meta, CC-BY-NC-4.0): one model per language, letters in. Transformers.js exports by
/// Xenova and `payam1394`; only languages written without romanization.
pub const MMS_TTS: [(&str, [ModelPack; 2]); 16] = [
    (
        "en",
        two_files!(
            "Xenova/mms-tts-eng",
            "onnx/model.onnx",
            "mms-tts-eng",
            114_258_806,
            "vocab.json",
            413
        ),
    ),
    (
        "de",
        two_files!(
            "Xenova/mms-tts-deu",
            "onnx/model.onnx",
            "mms-tts-deu",
            114_264_182,
            "vocab.json",
            496
        ),
    ),
    (
        "fr",
        two_files!(
            "Xenova/mms-tts-fra",
            "onnx/model.onnx",
            "mms-tts-fra",
            114_263_414,
            "vocab.json",
            493
        ),
    ),
    (
        "es",
        two_files!(
            "Xenova/mms-tts-spa",
            "onnx/model.onnx",
            "mms-tts-spa",
            114_264_182,
            "vocab.json",
            497
        ),
    ),
    (
        "pt",
        two_files!(
            "Xenova/mms-tts-por",
            "onnx/model.onnx",
            "mms-tts-por",
            114_262_646,
            "vocab.json",
            480
        ),
    ),
    (
        "ru",
        two_files!(
            "Xenova/mms-tts-rus",
            "onnx/model.onnx",
            "mms-tts-rus",
            114_263_414,
            "vocab.json",
            511
        ),
    ),
    (
        "ar",
        two_files!(
            "Xenova/mms-tts-ara",
            "onnx/model.onnx",
            "mms-tts-ara",
            114_259_574,
            "vocab.json",
            460
        ),
    ),
    (
        "hi",
        two_files!(
            "Xenova/mms-tts-hin",
            "onnx/model.onnx",
            "mms-tts-hin",
            114_284_918,
            "vocab.json",
            907
        ),
    ),
    (
        "ro",
        two_files!(
            "Xenova/mms-tts-ron",
            "onnx/model.onnx",
            "mms-tts-ron",
            114_255_734,
            "vocab.json",
            374
        ),
    ),
    (
        "vi",
        two_files!(
            "Xenova/mms-tts-vie",
            "onnx/model.onnx",
            "mms-tts-vie",
            114_302_582,
            "vocab.json",
            1_152
        ),
    ),
    (
        "pl",
        two_files!(
            "payam1394/traxlate-mms-tts-pol",
            "onnx/model.onnx",
            "mms-tts-pol",
            114_232_613,
            "vocab.json",
            558
        ),
    ),
    (
        "uk",
        two_files!(
            "payam1394/traxlate-mms-tts-ukr",
            "onnx/model.onnx",
            "mms-tts-ukr",
            114_227_237,
            "vocab.json",
            500
        ),
    ),
    (
        "nl",
        two_files!(
            "payam1394/traxlate-mms-tts-nld",
            "onnx/model.onnx",
            "mms-tts-nld",
            114_228_773,
            "vocab.json",
            499
        ),
    ),
    (
        "tr",
        two_files!(
            "payam1394/traxlate-mms-tts-tur",
            "onnx/model.onnx",
            "mms-tts-tur",
            114_230_309,
            "vocab.json",
            521
        ),
    ),
    (
        "id",
        two_files!(
            "payam1394/traxlate-mms-tts-ind",
            "onnx/model.onnx",
            "mms-tts-ind",
            114_224_165,
            "vocab.json",
            417
        ),
    ),
    (
        "th",
        two_files!(
            "payam1394/traxlate-mms-tts-tha",
            "onnx/model.onnx",
            "mms-tts-tha",
            114_251_813,
            "vocab.json",
            975
        ),
    ),
];

/// Coqui VITS (Coqui, BSD-3-Clause): one model per language, letters in, ONNX exports by the
/// sherpa-onnx project (`csukuangfj`).
pub const COQUI_VITS: [(&str, [ModelPack; 2]); 20] = [
    (
        "bg",
        two_files!(
            "csukuangfj/vits-coqui-bg-cv",
            "model.onnx",
            "vits-coqui-bg",
            71_024_122,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "cs",
        two_files!(
            "csukuangfj/vits-coqui-cs-cv",
            "model.onnx",
            "vits-coqui-cs",
            71_037_174,
            "tokens.txt",
            1_648
        ),
    ),
    (
        "da",
        two_files!(
            "csukuangfj/vits-coqui-da-cv",
            "model.onnx",
            "vits-coqui-da",
            71_042_551,
            "tokens.txt",
            1_746
        ),
    ),
    (
        "de",
        two_files!(
            "csukuangfj/vits-coqui-de-css10",
            "model.onnx",
            "vits-coqui-de",
            71_024_119,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "es",
        two_files!(
            "csukuangfj/vits-coqui-es-css10",
            "model.onnx",
            "vits-coqui-es",
            71_024_120,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "et",
        two_files!(
            "csukuangfj/vits-coqui-et-cv",
            "model.onnx",
            "vits-coqui-et",
            71_030_265,
            "tokens.txt",
            1_522
        ),
    ),
    (
        "fi",
        two_files!(
            "csukuangfj/vits-coqui-fi-css10",
            "model.onnx",
            "vits-coqui-fi",
            71_024_120,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "fr",
        two_files!(
            "csukuangfj/vits-coqui-fr-css10",
            "model.onnx",
            "vits-coqui-fr",
            71_024_119,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "hr",
        two_files!(
            "csukuangfj/vits-coqui-hr-cv",
            "model.onnx",
            "vits-coqui-hr",
            71_043_321,
            "tokens.txt",
            1_760
        ),
    ),
    (
        "hu",
        two_files!(
            "csukuangfj/vits-coqui-hu-css10",
            "model.onnx",
            "vits-coqui-hu",
            71_024_122,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "lt",
        two_files!(
            "csukuangfj/vits-coqui-lt-cv",
            "model.onnx",
            "vits-coqui-lt",
            71_032_571,
            "tokens.txt",
            1_564
        ),
    ),
    (
        "lv",
        two_files!(
            "csukuangfj/vits-coqui-lv-cv",
            "model.onnx",
            "vits-coqui-lv",
            71_029_496,
            "tokens.txt",
            1_508
        ),
    ),
    (
        "nl",
        two_files!(
            "csukuangfj/vits-coqui-nl-css10",
            "model.onnx",
            "vits-coqui-nl",
            71_024_118,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "pl",
        two_files!(
            "csukuangfj/vits-coqui-pl-mai_female",
            "model.onnx",
            "vits-coqui-pl",
            71_024_119,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "pt",
        two_files!(
            "csukuangfj/vits-coqui-pt-cv",
            "model.onnx",
            "vits-coqui-pt",
            71_024_123,
            "tokens.txt",
            1_410
        ),
    ),
    (
        "ro",
        two_files!(
            "csukuangfj/vits-coqui-ro-cv",
            "model.onnx",
            "vits-coqui-ro",
            71_027_961,
            "tokens.txt",
            1_480
        ),
    ),
    (
        "sk",
        two_files!(
            "csukuangfj/vits-coqui-sk-cv",
            "model.onnx",
            "vits-coqui-sk",
            71_039_479,
            "tokens.txt",
            1_690
        ),
    ),
    (
        "sl",
        two_files!(
            "csukuangfj/vits-coqui-sl-cv",
            "model.onnx",
            "vits-coqui-sl",
            71_026_426,
            "tokens.txt",
            1_452
        ),
    ),
    (
        "sv",
        two_files!(
            "csukuangfj/vits-coqui-sv-cv",
            "model.onnx",
            "vits-coqui-sv",
            71_030_264,
            "tokens.txt",
            1_522
        ),
    ),
    (
        "uk",
        two_files!(
            "csukuangfj/vits-coqui-uk-mai",
            "model.onnx",
            "vits-coqui-uk",
            70_965_753,
            "tokens.txt",
            526
        ),
    ),
];
