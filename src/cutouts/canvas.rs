//! Drawing on the board's canvas: the paper, the objects and the buttons on them.

use super::{Background, Item, THUMB, open_path, save, save_temp, to_color_image};
use crate::dragout;

fn checkerboard(painter: &egui::Painter, rect: egui::Rect) {
    let cell = 12.0;
    painter.rect_filled(rect, 0.0, egui::Color32::from_gray(200));
    let mut y = rect.min.y;
    let mut row = 0;
    while y < rect.max.y {
        let mut x = rect.min.x + if row % 2 == 0 { 0.0 } else { cell };
        while x < rect.max.x {
            let r = egui::Rect::from_min_max(
                egui::pos2(x, y),
                egui::pos2((x + cell).min(rect.max.x), (y + cell).min(rect.max.y)),
            );
            painter.rect_filled(r, 0.0, egui::Color32::from_gray(160));
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

/// The empty canvas in its background color, with a thin border.
pub(super) fn paint_paper(painter: &egui::Painter, frame: egui::Rect, background: Background) {
    match background {
        Background::Transparent => checkerboard(painter, frame),
        Background::White => {
            painter.rect_filled(frame, 0.0, egui::Color32::WHITE);
        }
        Background::Black => {
            painter.rect_filled(frame, 0.0, egui::Color32::BLACK);
        }
    }
    painter.rect_stroke(
        frame,
        0.0,
        egui::Stroke::new(1.0, egui::Color32::GRAY),
        egui::StrokeKind::Outside,
    );
}

/// What was clicked on one object of the list.
#[derive(Default)]
pub(super) struct ItemClicks {
    pub(super) select: bool,
    pub(super) drag_out: bool,
    pub(super) message: Option<String>,
    pub(super) card: bool,
    pub(super) go_to: bool,
    pub(super) remove: bool,
}

/// One object of the list: its picture, size, and buttons.
pub(super) fn draw_item(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    item: &mut Item,
    selected: bool,
    card_hint: &str,
) -> ItemClicks {
    let mut clicks = ItemClicks::default();
    let frame = egui::Frame::group(ui.style()).fill(if selected {
        ui.visuals().selection.bg_fill.gamma_multiply(0.3)
    } else {
        egui::Color32::TRANSPARENT
    });
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let texture = item.texture(ctx).clone();
            let size = texture.size_vec2();
            let fit = (THUMB / size.x.max(size.y)).min(1.0);
            let response = ui.add(
                egui::Image::new((texture.id(), size * fit))
                    .sense(if dragout::WORKS {
                        egui::Sense::click_and_drag()
                    } else {
                        egui::Sense::click()
                    })
                    .bg_fill(egui::Color32::from_gray(60)),
            );
            if response.clicked() {
                clicks.select = true;
            }
            if response.drag_started_by(egui::PointerButton::Primary) {
                clicks.select = true;
                clicks.drag_out = true;
            }
            if dragout::WORKS && response.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            ui.vertical(|ui| {
                ui.label(format!("#{} · {}", item.id, item.origin()));
                ui.label(
                    egui::RichText::new(format!(
                        "{}×{} px",
                        item.cutout.image.width(),
                        item.cutout.image.height()
                    ))
                    .small()
                    .weak(),
                );
                ui.checkbox(&mut item.on_canvas, "On canvas");
                ui.horizontal(|ui| draw_item_buttons(ui, ctx, item, card_hint, &mut clicks));
            });
        });
    });
    clicks
}

fn draw_item_buttons(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    item: &Item,
    card_hint: &str,
    clicks: &mut ItemClicks,
) {
    if ui.small_button("Save…").clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name(format!("cutout-{}.png", item.id))
            .save_file()
    {
        clicks.message = Some(save(&item.cutout.image, &path));
    }
    if ui.small_button("Copy").clicked() {
        ctx.copy_image(to_color_image(&item.cutout.image));
        clicks.message = Some(format!("#{} copied.", item.id));
    }
    if ui
        .small_button("Edit")
        .on_hover_text("Open in your image editor")
        .clicked()
    {
        clicks.message = Some(
            match save_temp(&item.cutout.image, &format!("cutout-{}", item.id))
                .and_then(|p| open_path(&p))
            {
                Ok(()) => format!("#{} opened in your image editor.", item.id),
                Err(e) => e,
            },
        );
    }
    if ui.small_button("Card").on_hover_text(card_hint).clicked() {
        clicks.card = true;
    }
    if item.source.is_some()
        && ui
            .small_button("Go to")
            .on_hover_text(format!("Open the page it is from: {}", item.citation))
            .clicked()
    {
        clicks.go_to = true;
    }
    if ui.small_button("x").on_hover_text("Remove").clicked() {
        clicks.remove = true;
    }
}
