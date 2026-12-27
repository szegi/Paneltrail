//! The window on this computer: where to point the other device, what code to type, who reads,
//! and which folders are shared. The server runs for as long as it is open.

use super::access::Access;
use super::network::{home_addresses, qr_image};
use super::panels::Guiding;
use super::server::{Reached, Server};
use crate::history::History;
use crate::lang::tr;
use crate::library::{LibrarySettings, Order};
use egui::RichText;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// This computer may join another network while the window is open.
const LOOK_AGAIN: Duration = Duration::from_secs(5);
/// After this long without any device something is probably in the way.
const HELP_AFTER: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Window {
    open: bool,
    running: Option<Running>,
    error: Option<String>,
    qr: Option<(String, egui::TextureHandle)>,
}

struct Running {
    server: Arc<Server>,
    access: Access,
    homes: Vec<Ipv4Addr>,
    looked: Instant,
    since: Instant,
    reached: Receiver<Reached>,
    shared: Arrangement,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.server.stop();
    }
}

/// The settings that change what devices see.
#[derive(Clone, PartialEq)]
struct Arrangement {
    folders: Vec<PathBuf>,
    order: Order,
    by_folder: bool,
    stacks: bool,
    join_names: bool,
    model_names: bool,
}

impl Arrangement {
    fn of(shared: &LibrarySettings) -> Self {
        Self {
            folders: shared.folders.clone(),
            order: shared.order,
            by_folder: shared.by_folder,
            stacks: shared.stacks,
            join_names: shared.join_names,
            model_names: shared.model_names,
        }
    }
}

impl Window {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether comics can be read elsewhere now.
    pub fn is_sharing(&self) -> bool {
        self.running.is_some()
    }

    /// Opens the window. Nothing is shared before the reader says so in it.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Closes the window and ends the server.
    pub fn close(&mut self) {
        self.open = false;
        self.running = None;
        self.error = None;
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        library: &LibrarySettings,
        history: &History,
        guiding: &Guiding,
    ) {
        // First, as it holds the port.
        self.running = None;
        self.error = None;
        let access = Access::load();
        access.save();
        let homes = home_addresses();
        let (send, reached) = channel();
        let woken = ctx.clone();
        let wake = move || woken.request_repaint();
        match Server::start(
            &homes,
            access.clone(),
            history.clone(),
            guiding.clone(),
            send,
            wake,
        ) {
            Ok(server) => {
                let shared = library.shared();
                let arrangement = Arrangement::of(&shared);
                server.share(shared);
                self.running = Some(Running {
                    server,
                    access,
                    homes,
                    looked: Instant::now(),
                    since: Instant::now(),
                    reached,
                    shared: arrangement,
                });
            }
            Err(message) => self.error = Some(message),
        }
    }

    /// The pages reached on other devices since the last call.
    pub fn places(&self) -> Vec<Reached> {
        let running = self.running.as_ref();
        running.map_or_else(Vec::new, |r| r.reached.try_iter().collect())
    }

    /// Tells the devices what was read here.
    pub fn follow(&mut self, history: &History, incognito: bool, guiding: &Guiding) {
        if let Some(running) = &self.running {
            running.server.follow(history, incognito, guiding);
        }
    }

    /// Draws the window unless it stands `aside` for another. Sharing goes on meanwhile.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        library: &mut LibrarySettings,
        history: &History,
        guiding: &Guiding,
        aside: bool,
    ) {
        self.keep_up(ctx, library, history, guiding);
        if aside {
            return;
        }
        let mut open = self.open;
        let mut start = false;
        let (mut stop, mut closed) = (false, false);
        // Beside the page, and below the toolbars.
        let room = crate::theme::room(ctx);
        let corner = room.right_top() + egui::vec2(-390.0, 16.0);
        egui::Window::new(tr("Read on another device"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .constrain_to(room)
            .default_pos(corner)
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.set_width(340.0);
                let crossed = crate::theme::wide_cross(ui);
                // The code to scan and the folders are more than a low window has room for.
                let height = (room.height() - 100.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        if let Some(message) = &self.error {
                            ui.colored_label(ui.visuals().error_fg_color, message);
                            start = crate::theme::primary(ui, tr("Try again")).clicked();
                            ui.separator();
                        } else if self.is_sharing() {
                            self.draw_address(ui);
                            self.draw_devices(ui);
                            stop = ui.button(tr("Stop sharing")).clicked();
                            ui.separator();
                        } else {
                            ui.label(tr(
                                "Read the comics of your library on a phone, a tablet or a TV in your \
                                 home network.",
                            ));
                            ui.add_space(4.0);
                        }
                        draw_folders(ui, library);
                        ui.add_space(4.0);
                        if !self.is_sharing() && self.error.is_none() && !library.folders.is_empty() {
                            let button = crate::theme::primary(ui, tr("Share in the home network"));
                            start |= button.clicked();
                            ui.add_space(4.0);
                        }
                        ui.small(tr(
                            "Only for your home network: the connection is not encrypted. \
                             Closing this window ends it.",
                        ));
                    });
                closed = crossed;
            });
        if stop {
            self.running = None;
        }
        if !open || closed {
            self.close();
        } else if start {
            self.start(ctx, library, history, guiding);
        }
    }

    /// Follows changes of the network and of the library, and notices when the server ended.
    fn keep_up(
        &mut self,
        ctx: &egui::Context,
        library: &LibrarySettings,
        history: &History,
        guiding: &Guiding,
    ) {
        ctx.request_repaint_after(LOOK_AGAIN);
        let Some(running) = &mut self.running else {
            return;
        };
        if running.server.is_stopped() {
            self.running = None;
            self.error = Some("Nobody read for half an hour, so sharing has ended.".into());
            return;
        }
        let shared = library.shared();
        let arrangement = Arrangement::of(&shared);
        if running.shared != arrangement {
            running.shared = arrangement;
            running.server.share(shared);
        }
        if running.looked.elapsed() > LOOK_AGAIN {
            running.looked = Instant::now();
            if home_addresses() != running.homes {
                self.start(ctx, library, history, guiding);
            }
        }
    }

    fn draw_address(&mut self, ui: &mut egui::Ui) {
        let Some(running) = &mut self.running else {
            return;
        };
        let mut addresses = running.server.addresses().iter();
        let Some(address) = addresses.next().map(|a| format!("http://{a}")) else {
            return;
        };
        let others: Vec<String> = addresses.map(|a| format!("http://{a}")).collect();
        // The key travels behind the #, which browsers keep to themselves.
        let link = format!("{address}/#k={}", running.access.key);
        if self.qr.as_ref().is_none_or(|(of, _)| *of != link) {
            self.qr = qr_image(&link).map(|image| {
                let options = egui::TextureOptions::NEAREST;
                (link, ui.ctx().load_texture("lan_qr", image, options))
            });
        }
        ui.vertical_centered(|ui| {
            ui.label(tr("Point the camera of a phone or tablet here:"));
            ui.add_space(4.0);
            if let Some((_, texture)) = &self.qr {
                ui.add(egui::Image::new(texture).fit_to_exact_size(egui::Vec2::splat(180.0)));
            }
            ui.add_space(6.0);
            ui.label(tr(
                "Or open this address in the browser of a TV or e-reader:",
            ));
            let address = RichText::new(address)
                .size(20.0)
                .family(crate::theme::semibold());
            ui.add(egui::Label::new(address).selectable(true));
            if !others.is_empty() {
                ui.weak(tr(format!("or {}", others.join(", "))));
            }
            ui.add_space(4.0);
            let code = running.access.code.clone();
            ui.horizontal(|ui| {
                ui.label(tr("and type the code"));
                let (first, last) = code.split_at(code.len() / 2);
                let code = RichText::new(tr(format!("{first} {last}"))).size(24.0);
                ui.label(code.strong().monospace());
                if ui
                    .button(tr("New code"))
                    .on_hover_text(tr(
                        "Every device has to give the new code before it reads on",
                    ))
                    .clicked()
                {
                    running.access = running.server.renew();
                }
            });
        });
    }

    fn draw_devices(&self, ui: &mut egui::Ui) {
        let Some(running) = &self.running else {
            return;
        };
        ui.separator();
        let devices = running.server.devices();
        for (name, comic) in &devices {
            match comic {
                Some(comic) => ui.label(tr(format!("{name}: {comic}"))),
                None => ui.label(tr(format!("{name}: in the library"))),
            };
        }
        if !devices.is_empty() {
            return;
        }
        ui.weak(tr("No device is reading yet."));
        if running.since.elapsed() < HELP_AFTER {
            return;
        }
        ui.label(tr(
            "Does the page not open? The device has to be in the same network as this \
             computer, and not in a guest network.",
        ));
        if cfg!(windows) {
            ui.label(tr(
                "The Windows firewall may also be in the way: allow Paneltrail for private \
                 networks under Windows Security → Firewall → Allow an app.",
            ));
        }
    }
}

fn draw_folders(ui: &mut egui::Ui, library: &mut LibrarySettings) {
    if library.folders.is_empty() {
        ui.label(tr("Add folders to the library first."));
        return;
    }
    ui.label(tr("Devices see these folders:"));
    let LibrarySettings {
        folders, private, ..
    } = library;
    let scroll = egui::ScrollArea::vertical()
        .max_height(130.0)
        .min_scrolled_height(130.0);
    scroll.show(ui, |ui| {
        for folder in folders.iter() {
            let mut shared = !private.contains(folder);
            let text = folder.display().to_string();
            if ui.checkbox(&mut shared, text).changed() {
                private.retain(|known| known != folder);
                if !shared {
                    private.push(folder.clone());
                }
            }
        }
    });
}
