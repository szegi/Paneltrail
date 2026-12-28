// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings for translation and the models it needs: downloads and lists of models.

use crate::lang::tr;
use crate::ratings;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use super::CbzApp;
use super::settings_notes::with_note;
use super::translation_ways::{self, Way};
use crate::analysis::Downloadable;
use crate::translate::{self, Engine, Kind, ModelSource, Reader, TranslationSettings};

pub(super) enum ModelList {
    Loading,
    Ready(Vec<String>),
    Failed(String),
}

pub(super) type ModelListReply = (ModelSource, Result<Vec<String>, String>);

/// The models each service offers, and the channel the lists arrive by.
pub(super) struct ModelLists {
    pub(super) lists: HashMap<ModelSource, ModelList>,
    pub(super) tx: Sender<ModelListReply>,
    pub(super) rx: Receiver<ModelListReply>,
}

impl Default for ModelLists {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            lists: HashMap::new(),
            tx,
            rx,
        }
    }
}

pub(super) enum DownloadState {
    Running { received: u64, total: u64 },
    Failed(String),
}

impl CbzApp {
    /// Download buttons for the offline translator chosen in Settings.
    fn draw_offline_translator_downloads(&mut self, ui: &mut egui::Ui) {
        use crate::translate::offline::OfflinePack;
        let engine = self.settings.translation.engine;
        if !engine.is_offline() {
            return;
        }
        let packs: Vec<OfflinePack> = match engine.single_pack() {
            Some(pack) => vec![pack],
            None => OfflinePack::all_opus().collect(),
        };
        let note = match engine {
            Engine::OpusMt => {
                "OPUS-MT: one small model per language pair, the fastest and the most literal. Other pairs \
                 go through English (Polish to German uses pl-en, then en-de)."
            }
            Engine::Nllb => {
                "NLLB-200 (Meta, non-commercial licence): 200 languages in any direction."
            }
            Engine::M2m100 => "M2M100 (Meta, MIT): 100 languages in any direction.",
            Engine::EuroLlm => {
                "EuroLLM: a small LLM for the EU languages, run with the built-in llama.cpp."
            }
            Engine::Gemma3Local => {
                "Gemma 3 1B: Google's smallest Gemma, any language, built-in llama.cpp. Google's \
                 Gemma terms of use apply."
            }
            Engine::Lfm2Small | Engine::Lfm2 => {
                "LFM2 (Liquid AI, LFM Open License: free below 10 million USD revenue): tiny models \
                 that run on any PC, built-in llama.cpp. The 350M one is only good for short lines."
            }
            Engine::SmolLm2Small | Engine::SmolLm2 => {
                "SmolLM2 (Hugging Face, Apache-2.0): tiny general models, built-in llama.cpp. They \
                 know English best; the 360M one is a last resort for very weak PCs."
            }
            Engine::Phi4Mini => {
                "Phi-4-mini 3.8B (Microsoft, MIT): the largest offline model here; needs about 3 GB \
                 of memory and is slow on a CPU."
            }
            _ => "Hy-MT2 (Tencent): a translation model for 33 languages, built-in llama.cpp.",
        };
        ui.label(egui::RichText::new(tr(note)).small());
        egui::Grid::new("offline_translators")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for pack in packs {
                    ui.label(tr(pack.label()));
                    let item = Downloadable::Translator(pack);
                    if item.is_installed() {
                        ui.label(egui::RichText::new(tr("Downloaded")).small().weak());
                    } else {
                        self.draw_download_button(ui, item);
                    }
                    ui.end_row();
                }
            });
    }

    pub(super) fn draw_download_button(&mut self, ui: &mut egui::Ui, item: Downloadable) {
        let megabytes = item.megabytes();
        match self.downloads.states.get(&item) {
            Some(DownloadState::Running { received, total }) => {
                ui.add(
                    egui::ProgressBar::new(*received as f32 / (*total).max(1) as f32)
                        .text(tr(format!("Downloading {megabytes} MB...")))
                        .animate(true),
                );
            }
            _ if crate::lock::is_locked() => {
                ui.label(tr(super::locking::LOCKED));
            }
            state => {
                if let Some(DownloadState::Failed(message)) = state {
                    ui.colored_label(ui.visuals().error_fg_color, tr(message));
                }
                let sources: Vec<String> = item.packs().iter().map(|p| p.url()).collect();
                if ui
                    .button(tr(format!("Download ({megabytes} MB)")))
                    .on_hover_text(tr(sources.join("\n")))
                    .clicked()
                {
                    self.start_download(item);
                }
            }
        }
    }

    pub(super) fn start_download(&mut self, item: Downloadable) {
        if crate::lock::is_locked() {
            self.chrome.notice = Some(super::locking::LOCKED.into());
            return;
        }
        self.downloads.states.insert(
            item,
            DownloadState::Running {
                received: 0,
                total: item.bytes(),
            },
        );
        self.analyzer.download(item);
    }

    pub(super) fn draw_model_list(&mut self, ui: &mut egui::Ui) {
        let running = |state: &DownloadState| matches!(state, DownloadState::Running { .. });
        let busy = self.downloads.states.values().any(running);
        if let Some(item) = self.downloads.manager.show(ui, &self.settings, busy) {
            self.start_download(item);
        }
        let active: Vec<Downloadable> = self.downloads.states.keys().copied().collect();
        for item in active {
            self.draw_download_button(ui, item);
        }
    }

    /// The language, one question, and what the answer needs. All else is under "Details".
    pub(super) fn draw_translation_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.translation.clone();
        let mut fetch = None;
        ui.label(tr("Translate into:"));
        target_language(ui, &mut self.settings.translation.target_language);
        ui.add_space(8.0);
        crate::theme::strong(ui, tr("How to translate?"));
        let way = Way::of(&self.settings.translation);
        for choice in Way::ALL {
            let radio = ui.radio(way == Some(choice), tr(choice.label()));
            if radio.clicked() {
                self.choose_way(Some(choice));
            }
            ui.indent(("way", choice as u8), |ui| {
                ui.label(egui::RichText::new(tr(choice.about())).small().weak());
                if way == Some(choice) {
                    if choice != Way::OwnKey {
                        translator_rating(ui, &self.settings.translation);
                    }
                    self.draw_way(ui, choice, &mut fetch);
                }
            });
        }
        if way.is_none() {
            // Marked, but only the details lead to it.
            let _marked = ui.radio(true, tr("Own set-up"));
            let t = &self.settings.translation;
            ui.indent("own_way", |ui| {
                let parts = format!("{} + {}", tr(t.reader.label()), tr(t.engine.label()));
                ui.label(egui::RichText::new(parts).small().weak());
            });
        }
        ui.add_space(4.0);
        // Open by itself where there is something to see that the answers do not tell.
        egui::CollapsingHeader::new(tr("Details"))
            .id_salt(("translation_details", way.is_none()))
            .default_open(way.is_none())
            .show(ui, |ui| self.draw_translation_details(ui, &mut fetch));

        let now = &self.settings.translation;
        let lists = &mut self.downloads.lists.lists;
        // An answer to another key or address says nothing of this one.
        if now.openai_base_url != before.openai_base_url || now.keys.openai != before.keys.openai {
            lists.remove(&ModelSource::OpenAiCompatible);
        }
        if now.keys.claude != before.keys.claude {
            lists.remove(&ModelSource::Claude);
        }
        if now.keys.gemini != before.keys.gemini {
            lists.remove(&ModelSource::Gemini);
        }
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
    }

    /// What the chosen answer needs: one download, or a key.
    fn draw_way(&mut self, ui: &mut egui::Ui, way: Way, fetch: &mut Option<ModelSource>) {
        if way == Way::OwnKey {
            let t = &mut self.settings.translation;
            translation_ways::draw_own_key(ui, t, &self.downloads.lists.lists, fetch);
            return;
        }
        let mut needed = translation_ways::needed(&self.settings.translation);
        needed.retain(|item| !item.is_installed());
        if needed.is_empty() {
            ui.label(format!("✔ {}", tr("Ready")));
        } else if !self.draw_needed(ui, &needed) {
            self.draw_download_all(ui, &needed);
        }
    }

    /// Reader and translator on their own, their models, keys, downloads and licences.
    fn draw_translation_details(&mut self, ui: &mut egui::Ui, fetch: &mut Option<ModelSource>) {
        let t = &mut self.settings.translation;
        let lists = &self.downloads.lists.lists;
        reader_rows(ui, t, lists, fetch);
        engine_rows(ui, t, lists, fetch);
        server_rows(ui, t);
        if t.engine.is_free_web() {
            free_web_note(ui, t.engine);
        }
        if t.reader == Reader::LocalManga {
            self.draw_offline_reader_downloads(ui);
        }
        self.draw_offline_translator_downloads(ui);
        with_note(
            ui,
            "Free and local: Ollama with gemma3 or qwen2.5vl as the reader (or the offline \
                 reader) and any of the offline translators, which handle \
                 many languages. The Refresh \
                 button lists the models your key or server offers. Translations are cached per comic, \
                 so each page is only sent once. Keys are kept in your own user folder, not beside the program.",
            |ui| {
                ui.label(egui::RichText::new(tr("Tips for models and keys")).weak());
            },
        );
    }

    /// Download buttons for the offline reader and its Japanese add-on.
    fn draw_offline_reader_downloads(&mut self, ui: &mut egui::Ui) {
        for (item, name, note) in [
            (
                Downloadable::OfflineReader,
                "Offline reader",
                "Polish, English, German, French and other Latin-script languages, Russian, \
                 Ukrainian, Korean and Chinese (PaddleOCR).",
            ),
            (
                Downloadable::MangaReader,
                "Japanese add-on",
                "Only needed for comics in Japanese (Manga OCR).",
            ),
        ] {
            let installed = item.is_installed();
            let mut about = tr(name);
            if installed {
                about += &format!(" ({})", tr("downloaded"));
            }
            with_note(ui, note, |ui| ui.label(about));
            if !installed {
                self.draw_download_button(ui, item);
            }
        }
    }
}

/// The language to translate into.
fn target_language(ui: &mut egui::Ui, language: &mut String) {
    egui::ComboBox::from_id_salt("target_language")
        .width(ui.available_width())
        .selected_text(tr(&*language))
        .show_ui(ui, |ui| {
            for (name, _, _) in translate::LANGUAGES {
                if translate::READ_ONLY_LANGUAGES.contains(name) {
                    continue;
                }
                ui.selectable_value(language, name.to_string(), tr(*name));
            }
        });
}

/// A list as wide as the page of the settings. What stands in brackets after the name is told
/// below, where there is room for all of it.
fn wide_choice(ui: &mut egui::Ui, id: &str, label: &str, draw: impl FnOnce(&mut egui::Ui)) {
    let label = tr(label);
    let (name, about) = translation_ways::name_and_about(&label);
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .truncate()
        .selected_text(name)
        .show_ui(ui, draw);
    if !about.is_empty() {
        ui.label(egui::RichText::new(about).small().weak());
    }
}

/// A line of a list of models, with how good and fast it is below its name.
fn rated(ui: &mut egui::Ui, on: bool, name: String, rating: String) -> egui::Response {
    let colors = crate::theme::of(ui.visuals());
    let (ink, quiet) = if on {
        (colors.on_chosen, colors.on_chosen)
    } else {
        (colors.text, colors.quiet)
    };
    let mut text = egui::text::LayoutJob::default();
    let mut add = |text_of: &str, size, color| {
        let font = egui::FontId::proportional(size);
        text.append(text_of, 0.0, egui::TextFormat::simple(font, color));
    };
    add(&name, 14.0, ink);
    add(&format!("\n{rating}"), 12.0, quiet);
    ui.add(egui::Button::selectable(on, text))
}

/// What to expect of the chosen translator in the chosen language.
pub(super) fn translator_rating(ui: &mut egui::Ui, t: &TranslationSettings) {
    let rating = ratings::of_translator(t.engine, &t.source_language, &t.target_language);
    let text = format!("{}: {}", tr(t.target_language.as_str()), rating.text());
    let text = egui::RichText::new(text).family(crate::theme::semibold());
    ui.label(text.size(12.0)).on_hover_text(tr(
        "Tried on five balloons of an American comic from 1952, on a desktop computer with 16 \
         threads. Reading the page takes about 2 seconds more. An estimate was not tried.",
    ));
    let note = ratings::note_on_translator(t.engine, &t.source_language, &t.target_language);
    if !note.is_empty() {
        ui.label(egui::RichText::new(tr(note)).small().weak());
    }
}

/// The reader of balloons with its model.
fn reader_rows(
    ui: &mut egui::Ui,
    t: &mut TranslationSettings,
    lists: &HashMap<ModelSource, ModelList>,
    fetch: &mut Option<ModelSource>,
) {
    ui.label(tr("Read balloons with:"))
        .on_hover_text(tr("Finds each balloon and transcribes its text."));
    let before = t.reader;
    wide_choice(ui, "reader", before.label(), |ui| {
        for kind in Kind::ALL {
            let mut of_kind = Reader::ALL
                .into_iter()
                .filter(|r| r.kind() == kind)
                .peekable();
            if of_kind.peek().is_some() {
                crate::theme::strong(ui, tr(kind.label()));
            }
            for reader in of_kind {
                let rating = ratings::of_reader(reader).text();
                let on = t.reader == reader;
                if rated(ui, on, tr(reader.label()), rating).clicked() {
                    t.reader = reader;
                }
            }
        }
    });
    if before != t.reader {
        t.reader_model = t.reader.default_model().into();
        if t.reader == Reader::LocalManga && t.engine == Engine::SameAsReader {
            t.engine = Engine::OpenAiCompatible;
            t.engine_model = Engine::OpenAiCompatible.default_model().into();
        }
    }

    if let Some(source) = t.reader.model_source() {
        ui.label(tr("Reader model:"));
        if model_picker(
            ui,
            "reader_model",
            &mut t.reader_model,
            t.reader.suggested_models(),
            lists.get(&source),
        ) {
            *fetch = Some(source);
        }
    }
}

/// The translator, the comic's language when it needs one, and the translation model.
fn engine_rows(
    ui: &mut egui::Ui,
    t: &mut TranslationSettings,
    lists: &HashMap<ModelSource, ModelList>,
    fetch: &mut Option<ModelSource>,
) {
    ui.label(tr("Translate with:"));
    let before = t.engine;
    wide_choice(ui, "engine", before.label(), |ui| {
        let reads_only = t.reader == Reader::LocalManga;
        for kind in Kind::ALL {
            if kind == Kind::SameAsReader && reads_only {
                continue;
            }
            crate::theme::strong(ui, tr(kind.label()));
            for engine in Engine::ALL.into_iter().filter(|e| e.kind() == kind) {
                let rating = ratings::of_translator(engine, &t.source_language, &t.target_language);
                let on = t.engine == engine;
                if rated(ui, on, tr(engine.label()), rating.text()).clicked() {
                    t.engine = engine;
                }
            }
        }
    });
    if before != t.engine {
        t.engine_model = t.engine.default_model().into();
    }
    translator_rating(ui, t);

    if t.needs_source_language() {
        ui.label(tr("Comic language:")).on_hover_text(tr(
            "The offline reader and translators use it. Set it if detection gets it wrong.",
        ));
        let auto = "Detect automatically";
        let selected = if translate::iso_code(&t.source_language).is_some() {
            t.source_language.clone()
        } else {
            auto.to_string()
        };
        egui::ComboBox::from_id_salt("source_language")
            .width(ui.available_width())
            .selected_text(tr(selected))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut t.source_language, String::new(), tr(auto));
                for (name, _, _) in translate::LANGUAGES {
                    ui.selectable_value(&mut t.source_language, name.to_string(), tr(*name));
                }
            });
    }

    if let Some(source) = t.engine.model_source() {
        ui.label(tr("Translation model:"));
        if model_picker(
            ui,
            "engine_model",
            &mut t.engine_model,
            t.engine.suggested_models(),
            lists.get(&source),
        ) {
            *fetch = Some(source);
        }
    }
}

/// Server addresses and API keys for the services chosen above.
pub(super) fn server_rows(ui: &mut egui::Ui, t: &mut TranslationSettings) {
    let uses = |r: Reader, e: Engine| t.reader == r || t.engine == e;
    if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
        ui.label(tr("Server URL:"));
        ui.vertical(|ui| {
            ui.add(egui::TextEdit::singleline(&mut t.openai_base_url).desired_width(260.0));
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(300.0);
                for (name, url) in translate::OPENAI_COMPATIBLE_PRESETS {
                    if ui.button(tr(*name)).on_hover_text(*url).clicked() {
                        t.openai_base_url = url.to_string();
                    }
                }
            });
        });
    }
    if t.engine == Engine::LibreTranslate {
        ui.label(tr("LibreTranslate URL:"));
        ui.add(egui::TextEdit::singleline(&mut t.libretranslate_url).desired_width(260.0));
    }
    let key_row = |ui: &mut egui::Ui, label: &str, key: &mut String, env: &str| {
        ui.label(tr(label));
        ui.add(
            egui::TextEdit::singleline(key)
                .password(true)
                .hint_text(tr(format!("or set {env}"))),
        );
    };
    if uses(Reader::Claude, Engine::Claude) {
        key_row(
            ui,
            "Anthropic API key:",
            &mut t.keys.claude,
            "ANTHROPIC_API_KEY",
        );
    }
    if uses(Reader::Gemini, Engine::Gemini) {
        key_row(ui, "Gemini API key:", &mut t.keys.gemini, "GEMINI_API_KEY");
    }
    if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
        key_row(
            ui,
            "Server API key:",
            &mut t.keys.openai,
            "OPENAI_API_KEY for api.openai.com",
        );
    }
    if t.engine == Engine::DeepL {
        key_row(ui, "DeepL API key:", &mut t.keys.deepl, "DEEPL_API_KEY");
    }
    if t.engine == Engine::GoogleCloud {
        key_row(
            ui,
            "Google Cloud API key:",
            &mut t.keys.google,
            "GOOGLE_TRANSLATE_API_KEY",
        );
    }
    if t.engine == Engine::LibreTranslate {
        key_row(
            ui,
            "LibreTranslate key (optional):",
            &mut t.keys.libretranslate,
            "LIBRETRANSLATE_API_KEY",
        );
    }
}

/// What a free web translator does with the text, and its limits.
fn free_web_note(ui: &mut egui::Ui, engine: Engine) {
    let note = if engine == Engine::MyMemory {
        "Sends the balloons' text to MyMemory, which translates about 5,000 characters a day \
             for free."
    } else {
        "Sends the balloons' text to the service the browser's page translation uses. It is \
             unofficial: it can stop working or refuse requests for a while."
    };
    ui.weak(tr(format!(
        "{note} To stay within its limits, only the page you read and the next one are translated."
    )));
}

/// A model name field with a pick list (fetched from the provider when available) and a
/// refresh button. Returns true when the user asks to fetch the provider's list.
pub(super) fn model_picker(
    ui: &mut egui::Ui,
    id: &str,
    model: &mut String,
    suggested: &[&str],
    fetched: Option<&ModelList>,
) -> bool {
    let mut fetch = false;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(model).desired_width(180.0));
            ui.menu_button(tr("..."), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let names: Vec<&str> = match fetched {
                            Some(ModelList::Ready(names)) => {
                                names.iter().map(String::as_str).collect()
                            }
                            _ => suggested.to_vec(),
                        };
                        for name in names {
                            if ui.selectable_label(model == name, tr(name)).clicked() {
                                *model = name.to_string();
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text(tr("Pick a model"));
            fetch = ui
                .button(tr("Refresh"))
                .on_hover_text(tr("Ask the provider which models are available"))
                .clicked();
        });
        match fetched {
            Some(ModelList::Loading) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new(tr("Fetching models...")).small());
                });
            }
            Some(ModelList::Ready(names)) => {
                ui.label(
                    egui::RichText::new(tr(format!("{} models available", names.len())))
                        .small()
                        .weak(),
                );
            }
            Some(ModelList::Failed(message)) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    egui::RichText::new(tr(message)).small(),
                );
            }
            None => {}
        }
    });
    fetch
}
