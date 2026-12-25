//! Drawing on the board's canvas: the paper, the objects and the buttons on them.

use super::{Background, Item, THUMB, open_path, save, save_temp, to_color_image};
use crate::dragout;
use crate::lang::tr;
use crate::naming;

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
        Background::Color([r, g, b]) => {
            painter.rect_filled(frame, 0.0, egui::Color32::from_rgb(r, g, b));
        }
    }
    painter.rect_stroke(
        frame,
        0.0,
        egui::Stroke::new(1.0, egui::Color32::GRAY),
        egui::StrokeKind::Outside,
    );
}

/// The corners of an object on the screen, clockwise from its own top left one. `corner` is
/// where the canvas begins.
fn corners(item: &Item, corner: egui::Pos2, zoom: f32) -> [egui::Pos2; 4] {
    let middle = corner + item.middle().to_vec2() * zoom;
    let half = item.size() * zoom / 2.0;
    let turn = egui::emath::Rot2::from_angle(item.angle.to_radians());
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| middle + turn * (half * egui::vec2(x, y)))
}

/// An object where it lies on the canvas, turned and flipped.
pub(super) fn paint_item(
    painter: &egui::Painter,
    item: &mut Item,
    corner: egui::Pos2,
    zoom: f32,
    selected: bool,
) {
    let corners = corners(item, corner, zoom);
    let mut mesh = egui::Mesh::with_texture(item.texture(painter.ctx()).id());
    let (left, right) = if item.flipped { (1.0, 0.0) } else { (0.0, 1.0) };
    let on_picture = [(left, 0.0), (right, 0.0), (right, 1.0), (left, 1.0)];
    for (pos, (x, y)) in corners.into_iter().zip(on_picture) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::pos2(x, y),
            color: egui::Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
    if selected {
        let line = egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 170, 40));
        painter.add(egui::Shape::closed_line(corners.to_vec(), line));
    }
}

/// What was clicked on one object of the list.
#[derive(Default)]
pub(super) struct ItemClicks {
    pub(super) select: bool,
    pub(super) drag_out: bool,
    pub(super) message: Option<String>,
    pub(super) written: Option<std::path::PathBuf>,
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
                    .uv(if item.flipped {
                        egui::Rect::from_min_max(egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0))
                    } else {
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
                    })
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
                ui.label(format!("#{} · {}", item.id, tr(item.origin())));
                ui.label(
                    egui::RichText::new(tr(format!(
                        "{}×{} px",
                        item.cutout.image.width(),
                        item.cutout.image.height()
                    )))
                    .small()
                    .weak(),
                );
                ui.checkbox(&mut item.on_canvas, tr("On canvas"));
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
    if ui.small_button(tr("Save…")).clicked()
        && let Some(path) = naming::ask(&item.title(), "png", &[("PNG image", &["png"])])
    {
        clicks.message = Some(save(&item.as_shown(), &path));
        clicks.written = Some(path);
    }
    if ui.small_button(tr("Copy")).clicked() {
        ctx.copy_image(to_color_image(&item.as_shown()));
        clicks.message = Some(format!("#{} copied.", item.id));
    }
    if ui
        .small_button(tr("Edit"))
        .on_hover_text(tr("Open in your image editor"))
        .clicked()
    {
        clicks.message = Some(
            match save_temp(&item.as_shown(), &format!("cutout-{}", item.id))
                .and_then(|p| open_path(&p))
            {
                Ok(()) => format!("#{} opened in your image editor.", item.id),
                Err(e) => e,
            },
        );
    }
    if ui
        .small_button(tr("Card"))
        .on_hover_text(tr(card_hint))
        .clicked()
    {
        clicks.card = true;
    }
    if item.source.is_some()
        && ui
            .small_button(tr("Go to"))
            .on_hover_text(tr(format!("Open the page it is from: {}", item.citation)))
            .clicked()
    {
        clicks.go_to = true;
    }
    if ui
        .small_button(tr("x"))
        .on_hover_text(tr("Remove"))
        .clicked()
    {
        clicks.remove = true;
    }
}

/// What was clicked in the row over the canvas.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Control {
    Front,
    Forward,
    Backward,
    Back,
    Double,
    Card,
    Hide,
    Pieces,
    Delete,
}

impl Control {
    const ALL: [(Self, &str, &str); 9] = [
        (Self::Front, "To front", "Over all others"),
        (Self::Forward, "Up", "Over the next one"),
        (Self::Backward, "Down", "Under the one before"),
        (Self::Back, "To back", "Under all others"),
        (Self::Double, "Duplicate", ""),
        (Self::Card, "Card", ""),
        (Self::Hide, "Hide", "It stays in the list"),
        (
            Self::Pieces,
            "Remove loose pieces",
            "Keeps only the largest connected piece",
        ),
        (Self::Delete, "Delete", "Delete key"),
    ];
}

/// The controls of the selected object: its size, turn and rim, and buttons.
pub(super) fn draw_look(ui: &mut egui::Ui, item: &mut Item, card_hint: &str) -> Option<Control> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(format!("#{}", item.id)));
        let mut scale = item.scale;
        let slider = egui::Slider::new(&mut scale, 0.02..=4.0);
        if ui.add(slider.logarithmic(true).text(tr("size"))).changed() {
            item.set_scale(scale);
        }
        let slider = egui::Slider::new(&mut item.angle, -180.0..=180.0);
        ui.add(slider.step_by(1.0).suffix("°").text(tr("turn")));
        if ui.small_button(tr("Flip")).clicked() {
            item.flipped = !item.flipped;
        }
        // A slider does not go to the next row by itself.
        if ui.available_size_before_wrap().x < 300.0 {
            ui.end_row();
        }
        let mut rim = item.rim;
        let slider = egui::Slider::new(&mut rim, 0.0..=0.08)
            .custom_formatter(|v, _| format!("{:.1}%", v * 100.0))
            .custom_parser(|text| Some(text.trim_end_matches('%').parse::<f64>().ok()? / 100.0));
        if ui.add(slider.text(tr("white outline"))).changed() {
            item.set_rim(rim);
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (control, label, about) in Control::ALL {
            let about = match control {
                Control::Card => card_hint.to_owned(),
                Control::Double => format!("{}+D", crate::hotkeys::CTRL),
                _ => about.to_owned(),
            };
            if ui
                .small_button(tr(label))
                .on_hover_text(tr(about))
                .clicked()
            {
                clicked = Some(control);
            }
        }
    });
    clicked
}
