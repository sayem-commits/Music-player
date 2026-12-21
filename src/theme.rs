use eframe::egui::{
    self,
    Color32,
    FontId,
    Pos2,
    Rect,
    RichText,
    Sense,
    Stroke,
};

pub const ACCENTS: [Color32; 8] = [
    Color32::from_rgb(0, 120, 212),
    Color32::from_rgb(112, 72, 232),
    Color32::from_rgb(0, 153, 128),
    Color32::from_rgb(214, 62, 112),
    Color32::from_rgb(215, 91, 0),
    Color32::from_rgb(47, 125, 50),
    Color32::from_rgb(190, 48, 60),
    Color32::from_rgb(25, 120, 160),
];

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub accent: Color32,
    pub selected: Color32,
}

impl Palette {
    pub fn new(dark: bool, accent: usize) -> Self {
        let accent = ACCENTS[
            accent.min(ACCENTS.len() - 1)
        ];

        if dark {
            Self {
                background: Color32::from_rgb(25, 25, 27),

                sidebar: Color32::from_rgb(31, 31, 34),

                surface: Color32::from_rgb(39, 39, 43),

                hover: Color32::from_rgb(51, 51, 56),

                border: Color32::from_rgb(57, 57, 62),

                text: Color32::from_rgb(245, 245, 247),

                secondary: Color32::from_rgb(173, 173, 183),

                accent,

                selected: Color32::from_rgb(48, 48, 54),
            }
        } else {
            Self {
                background: Color32::from_rgb(245, 246, 249),

                sidebar: Color32::from_rgb(235, 237, 242),

                surface: Color32::WHITE,

                hover: Color32::from_rgb(224, 227, 234),

                border: Color32::from_rgb(218, 221, 228),

                text: Color32::from_rgb(28, 30, 35),

                secondary: Color32::from_rgb(95, 99, 110),

                accent,

                selected: Color32::from_rgb(222, 228, 238),
            }
        }
    }
}

pub fn apply(
    ctx: &egui::Context,
    dark: bool,
    accent: usize,
) {
    let colors = Palette::new(dark, accent);

    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = colors.background;
    visuals.window_fill = colors.surface;

    visuals.faint_bg_color = colors.hover;
    visuals.extreme_bg_color = colors.sidebar;

    visuals.override_text_color = Some(colors.text);

    visuals.selection.bg_fill = colors.accent;

    visuals.selection.stroke = Stroke::new(
        1.0,
        Color32::WHITE,
    );

    visuals.window_rounding =
        egui::Rounding::same(12.0);

    visuals.widgets.inactive.bg_fill =
        colors.surface;

    visuals.widgets.inactive.weak_bg_fill =
        colors.hover;

    visuals.widgets.inactive.rounding =
        egui::Rounding::same(7.0);

    visuals.widgets.hovered.bg_fill =
        colors.accent;

    visuals.widgets.hovered.weak_bg_fill =
        colors.hover;

    visuals.widgets.hovered.rounding =
        egui::Rounding::same(7.0);

    visuals.widgets.active.bg_fill =
        colors.accent;

    visuals.widgets.active.rounding =
        egui::Rounding::same(7.0);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();

    style.spacing.item_spacing =
        egui::vec2(9.0, 8.0);

    style.spacing.button_padding =
        egui::vec2(13.0, 8.0);

    style.spacing.interact_size =
        egui::vec2(38.0, 28.0);

    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::proportional(27.0),
    );

    style.text_styles.insert(
        egui::TextStyle::Body,
        FontId::proportional(14.0),
    );

    style.text_styles.insert(
        egui::TextStyle::Button,
        FontId::proportional(14.0),
    );

    style.text_styles.insert(
        egui::TextStyle::Small,
        FontId::proportional(12.0),
    );

    ctx.set_style(style);
}

pub fn card(
    ui: &mut egui::Ui,
    colors: Palette,
    content: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::none()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0, colors.border))
        .rounding(13.0)
        .inner_margin(18.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            content(ui);
        });
}

pub fn heading(
    ui: &mut egui::Ui,
    title: &str,
    colors: Palette,
) {
    ui.label(
        RichText::new(title)
            .size(26.0)
            .strong()
            .color(colors.text),
    );

    ui.add_space(8.0);
}

pub fn section(
    ui: &mut egui::Ui,
    title: &str,
    colors: Palette,
) {
    ui.label(
        RichText::new(title)
            .size(17.0)
            .strong()
            .color(colors.text),
    );

    ui.add_space(10.0);
}

pub fn nav_button(
    ui: &mut egui::Ui,
    title: &str,
    selected: bool,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 42.0),
        Sense::click(),
    );

    let background = if selected {
        colors.selected
    } else if response.hovered() {
        colors.hover
    } else {
        Color32::TRANSPARENT
    };

    ui.painter().rect_filled(
        rect,
        8.0,
        background,
    );

    if selected {
        let indicator = Rect::from_center_size(
            Pos2::new(
                rect.left() + 3.0,
                rect.center().y,
            ),
            egui::vec2(3.5, 21.0),
        );

        ui.painter().rect_filled(
            indicator,
            3.0,
            colors.accent,
        );
    }

    ui.painter().text(
        Pos2::new(
            rect.left() + 16.0,
            rect.center().y,
        ),
        egui::Align2::LEFT_CENTER,
        title,
        FontId::proportional(15.0),
        colors.text,
    );

    if response.hovered() {
        ui.ctx().set_cursor_icon(
            egui::CursorIcon::PointingHand,
        );
    }

    response.clicked()
}

pub fn primary_button(
    ui: &mut egui::Ui,
    text: &str,
    colors: Palette,
) -> bool {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .color(Color32::WHITE)
                .strong(),
        )
        .fill(colors.accent)
        .rounding(8.0)
        .min_size(egui::vec2(110.0, 36.0)),
    )
    .clicked()
}

#[derive(Clone, Copy)]
pub enum TransportIcon {
    Play,
    Pause,
    Previous,
    Next,
}

pub fn transport_button(
    ui: &mut egui::Ui,
    icon: TransportIcon,
    primary: bool,
    colors: Palette,
) -> bool {
    let size = if primary {
        48.0
    } else {
        36.0
    };

    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(size, size),
        Sense::click(),
    );

    let center = rect.center();

    let background = if primary {
        colors.accent
    } else if response.hovered() {
        colors.hover
    } else {
        Color32::TRANSPARENT
    };

    let foreground = if primary {
        Color32::WHITE
    } else {
        colors.text
    };

    ui.painter().circle_filled(
        center,
        size / 2.0,
        background,
    );

    match icon {
        TransportIcon::Play => {
            ui.painter().add(
                egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(-5.0, -9.0),
                        center + egui::vec2(10.0, 0.0),
                        center + egui::vec2(-5.0, 9.0),
                    ],
                    foreground,
                    Stroke::NONE,
                ),
            );
        }

        TransportIcon::Pause => {
            for x in [-4.5, 4.5] {
                let bar = Rect::from_center_size(
                    center + egui::vec2(x, 0.0),
                    egui::vec2(5.0, 17.0),
                );

                ui.painter().rect_filled(
                    bar,
                    1.5,
                    foreground,
                );
            }
        }

        TransportIcon::Previous => {
            ui.painter().add(
                egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(6.0, -7.0),
                        center + egui::vec2(-5.0, 0.0),
                        center + egui::vec2(6.0, 7.0),
                    ],
                    foreground,
                    Stroke::NONE,
                ),
            );

            ui.painter().line_segment(
                [
                    center + egui::vec2(-7.0, -7.0),
                    center + egui::vec2(-7.0, 7.0),
                ],
                Stroke::new(2.5, foreground),
            );
        }

        TransportIcon::Next => {
            ui.painter().add(
                egui::Shape::convex_polygon(
                    vec![
                        center + egui::vec2(-6.0, -7.0),
                        center + egui::vec2(5.0, 0.0),
                        center + egui::vec2(-6.0, 7.0),
                    ],
                    foreground,
                    Stroke::NONE,
                ),
            );

            ui.painter().line_segment(
                [
                    center + egui::vec2(7.0, -7.0),
                    center + egui::vec2(7.0, 7.0),
                ],
                Stroke::new(2.5, foreground),
            );
        }
    }

    if response.hovered() {
        ui.ctx().set_cursor_icon(
            egui::CursorIcon::PointingHand,
        );
    }

    response.clicked()
}

pub fn artwork(
    ui: &mut egui::Ui,
    texture: Option<&egui::TextureHandle>,
    size: f32,
    colors: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(size, size),
        Sense::hover(),
    );

    ui.painter().rect_filled(
        rect,
        12.0,
        colors.hover,
    );

    if let Some(texture) = texture {
        let original = texture.size_vec2();

        let scale = (
            size / original.x.max(1.0)
        )
        .min(size / original.y.max(1.0));

        let image_rect = Rect::from_center_size(
            rect.center(),
            original * scale,
        );

        ui.painter().image(
            texture.id(),
            image_rect,
            Rect::from_min_max(
                Pos2::ZERO,
                Pos2::new(1.0, 1.0),
            ),
            Color32::WHITE,
        );

        return;
    }

    let center = rect.center();

    let radius = size * 0.35;

    ui.painter().circle_filled(
        center,
        radius,
        colors.accent,
    );

    ui.painter().circle_filled(
        center,
        radius * 0.66,
        colors.surface,
    );

    ui.painter().circle_filled(
        center,
        radius * 0.30,
        colors.accent,
    );

    ui.painter().circle_filled(
        center,
        radius * 0.10,
        colors.surface,
    );
}

pub fn accent_picker(
    ui: &mut egui::Ui,
    selected: &mut usize,
) -> bool {
    let mut changed = false;

    ui.horizontal_wrapped(|ui| {
        for (index, color) in ACCENTS.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(34.0, 34.0),
                Sense::click(),
            );

            ui.painter().circle_filled(
                rect.center(),
                14.0,
                *color,
            );

            if index == *selected {
                ui.painter().circle_stroke(
                    rect.center(),
                    10.0,
                    Stroke::new(2.0, Color32::WHITE),
                );
            }

            if response.clicked() {
                *selected = index;
                changed = true;
            }
        }
    });

    changed
}
