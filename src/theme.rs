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
    pub progress_track: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub accent: Color32,
    pub selected: Color32,
}

fn mix_color(from: Color32, to: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let inverse = 1.0 - amount;

    Color32::from_rgb(
        (from.r() as f32 * inverse + to.r() as f32 * amount).round() as u8,
        (from.g() as f32 * inverse + to.g() as f32 * amount).round() as u8,
        (from.b() as f32 * inverse + to.b() as f32 * amount).round() as u8,
    )
}

impl Palette {
    pub fn new(dark: bool, accent: usize) -> Self {
        let accent = ACCENTS[
            accent.min(ACCENTS.len() - 1)
        ];

        let selected = if dark {
            let soft_accent = mix_color(accent, Color32::WHITE, 0.22);
            mix_color(Color32::from_rgb(30, 33, 41), soft_accent, 0.40)
        } else {
            mix_color(Color32::WHITE, accent, 0.10)
        };

        if dark {
            Self {
                background: Color32::from_rgb(18, 19, 24),
                sidebar: Color32::from_rgb(24, 26, 32),
                surface: Color32::from_rgb(30, 33, 41),
                hover: Color32::from_rgb(45, 49, 60),
                border: Color32::from_rgb(54, 59, 72),
                progress_track: Color32::from_rgb(78, 84, 101),
                text: Color32::from_rgb(245, 246, 250),
                secondary: Color32::from_rgb(165, 171, 185),
                accent,
                selected,
            }
        } else {
            Self {
                background: Color32::from_rgb(244, 246, 250),
                sidebar: Color32::from_rgb(235, 238, 245),
                surface: Color32::WHITE,
                hover: Color32::from_rgb(228, 232, 241),
                border: Color32::from_rgb(212, 218, 230),
                progress_track: Color32::from_rgb(194, 202, 218),
                text: Color32::from_rgb(31, 35, 44),
                secondary: Color32::from_rgb(100, 108, 124),
                accent,
                selected,
            }
        }
    }
}

pub fn install_script_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "NotoSansBengali".to_owned(),
        egui::FontData::from_static(
            include_bytes!("../assets/fonts/NotoSansBengali.ttf"),
        ),
    );
    fonts.font_data.insert(
        "NotoSansDevanagari".to_owned(),
        egui::FontData::from_static(
            include_bytes!("../assets/fonts/NotoSansDevanagari.ttf"),
        ),
    );

    for family in [
        egui::FontFamily::Proportional,
        egui::FontFamily::Monospace,
    ] {
        let fallbacks = fonts.families
            .get_mut(&family)
            .expect("default egui font family must exist");
        fallbacks.push("NotoSansBengali".to_owned());
        fallbacks.push("NotoSansDevanagari".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn apply(
    ctx: &egui::Context,
    dark: bool,
    accent: usize,
    text_scale: f32,
) {
    let colors = Palette::new(dark, accent);
    ctx.set_zoom_factor(text_scale.clamp(0.85, 1.2));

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
        egui::Rounding::same(16.0);

    visuals.widgets.inactive.bg_fill =
        colors.surface;

    visuals.widgets.inactive.weak_bg_fill =
        colors.hover;

    visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0, colors.border);

    visuals.widgets.inactive.rounding =
        egui::Rounding::same(10.0);

    visuals.widgets.hovered.bg_fill =
        colors.accent;

    visuals.widgets.hovered.weak_bg_fill =
        colors.hover;

    visuals.widgets.hovered.rounding =
        egui::Rounding::same(10.0);

    visuals.widgets.active.bg_fill =
        colors.accent;

    visuals.widgets.active.rounding =
        egui::Rounding::same(10.0);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();

    style.animation_time = 0.14;

    style.spacing.item_spacing =
        egui::vec2(10.0, 8.0);

    style.spacing.button_padding =
        egui::vec2(14.0, 8.0);

    style.spacing.interact_size =
        egui::vec2(38.0, 30.0);

    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 9.0;
    style.spacing.scroll.floating_width = 5.0;
    style.spacing.scroll.foreground_color = true;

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
    card_with_margin(ui, colors, 20.0, content);
}

pub fn compact_card(
    ui: &mut egui::Ui,
    colors: Palette,
    content: impl FnOnce(&mut egui::Ui),
) {
    card_with_margin(ui, colors, 14.0, content);
}

fn card_with_margin(
    ui: &mut egui::Ui,
    colors: Palette,
    margin: f32,
    content: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::none()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0, colors.border))
        .rounding(16.0)
        .inner_margin(margin)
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

#[derive(Clone, Copy)]
pub enum NavIcon {
    Home,
    Library,
    Favorites,
    Queue,
    NowPlaying,
    AddMusic,
    Folder,
    Settings,
}

fn paint_nav_icon(
    painter: &egui::Painter,
    icon: NavIcon,
    center: Pos2,
    color: Color32,
) {
    let stroke = Stroke::new(1.8, color);

    match icon {
        NavIcon::Home => {
            painter.line_segment(
                [center + egui::vec2(-8.0, -1.0), center + egui::vec2(0.0, -8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(0.0, -8.0), center + egui::vec2(8.0, -1.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-6.0, -2.5), center + egui::vec2(-6.0, 7.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(6.0, -2.5), center + egui::vec2(6.0, 7.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-6.0, 7.0), center + egui::vec2(6.0, 7.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(0.0, 7.0), center + egui::vec2(0.0, 2.0)],
                stroke,
            );
        }

        NavIcon::Library => {
            painter.line_segment(
                [center + egui::vec2(-7.0, -8.0), center + egui::vec2(7.0, -8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-7.0, 8.0), center + egui::vec2(7.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-7.0, -8.0), center + egui::vec2(-7.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(7.0, -8.0), center + egui::vec2(7.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(0.0, -8.0), center + egui::vec2(0.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-4.0, -4.0), center + egui::vec2(-2.0, -4.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(2.0, -4.0), center + egui::vec2(4.0, -4.0)],
                stroke,
            );
        }

        NavIcon::Favorites => {
            painter.text(
                center + egui::vec2(0.0, -1.0),
                egui::Align2::CENTER_CENTER,
                "♡",
                FontId::proportional(21.0),
                color,
            );
        }

        NavIcon::Queue => {
            for y in [-5.0, 0.0, 5.0] {
                painter.circle_filled(
                    center + egui::vec2(-7.0, y),
                    1.4,
                    color,
                );
                painter.line_segment(
                    [center + egui::vec2(-3.0, y), center + egui::vec2(7.0, y)],
                    stroke,
                );
            }
        }

        NavIcon::NowPlaying => {
            for (x, height) in [(-6.0, 8.0), (-2.0, 15.0), (2.0, 11.0), (6.0, 6.0)] {
                painter.rect_filled(
                    Rect::from_center_size(
                        center + egui::vec2(x, 0.0),
                        egui::vec2(2.4, height),
                    ),
                    1.2,
                    color,
                );
            }
        }

        NavIcon::AddMusic => {
            painter.line_segment(
                [center + egui::vec2(-3.0, 5.0), center + egui::vec2(-3.0, -7.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(-3.0, -7.0), center + egui::vec2(4.0, -5.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(4.0, -5.0), center + egui::vec2(4.0, 2.0)],
                stroke,
            );
            painter.circle_filled(
                center + egui::vec2(-5.0, 6.0),
                2.5,
                color,
            );
            painter.circle_filled(
                center + egui::vec2(2.0, 3.0),
                2.5,
                color,
            );
            painter.line_segment(
                [center + egui::vec2(6.0, -8.0), center + egui::vec2(6.0, -3.0)],
                stroke,
            );
            painter.line_segment(
                [center + egui::vec2(3.5, -5.5), center + egui::vec2(8.5, -5.5)],
                stroke,
            );
        }

        NavIcon::Folder => {
            let points = [
                (-8.0, -5.0),
                (-2.5, -5.0),
                (0.0, -2.5),
                (8.0, -2.5),
                (7.0, 6.5),
                (-8.0, 6.5),
                (-8.0, -5.0),
            ];
            for pair in points.windows(2) {
                painter.line_segment(
                    [
                        center + egui::vec2(pair[0].0, pair[0].1),
                        center + egui::vec2(pair[1].0, pair[1].1),
                    ],
                    stroke,
                );
            }
        }

        NavIcon::Settings => {
            const DIRECTIONS: [(f32, f32); 8] = [
                (0.0, -1.0),
                (0.707, -0.707),
                (1.0, 0.0),
                (0.707, 0.707),
                (0.0, 1.0),
                (-0.707, 0.707),
                (-1.0, 0.0),
                (-0.707, -0.707),
            ];

            for (x, y) in DIRECTIONS {
                let direction = egui::vec2(x, y);
                painter.line_segment(
                    [center + direction * 5.2, center + direction * 8.0],
                    stroke,
                );
            }

            painter.circle_stroke(center, 5.0, stroke);
            painter.circle_stroke(center, 1.7, stroke);
        }
    }
}

pub fn nav_button(
    ui: &mut egui::Ui,
    icon: NavIcon,
    title: &str,
    selected: bool,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 44.0),
        Sense::click(),
    );

    let background = if selected {
        colors.selected
    } else if response.hovered() {
        colors.hover
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter();
    painter.rect_filled(rect, 12.0, background);

    if selected {
        let indicator = Rect::from_center_size(
            Pos2::new(rect.left() + 2.5, rect.center().y),
            egui::vec2(3.0, 18.0),
        );
        painter.rect_filled(indicator, 2.0, colors.accent);
    }

    let icon_color = if selected {
        colors.accent
    } else {
        colors.secondary
    };
    paint_nav_icon(painter, icon, rect.center(), icon_color);

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let clicked = response.clicked();
    let _ = response.on_hover_text(title);
    clicked
}

pub fn search_button(
    ui: &mut egui::Ui,
    active: bool,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(38.0, 36.0),
        Sense::click(),
    );
    let center = rect.center();
    let color = if active { colors.accent } else { colors.secondary };
    let background = if active || response.hovered() {
        colors.hover
    } else {
        Color32::TRANSPARENT
    };

    ui.painter().rect_filled(rect, 10.0, background);
    ui.painter().circle_stroke(
        center + egui::vec2(-2.0, -2.0),
        5.5,
        Stroke::new(1.8, color),
    );
    ui.painter().line_segment(
        [
            center + egui::vec2(2.0, 2.0),
            center + egui::vec2(7.0, 7.0),
        ],
        Stroke::new(1.8, color),
    );

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let clicked = response.clicked();
    let _ = response.on_hover_text(if active {
        "Search is open"
    } else {
        "Search songs, artists, or albums"
    });
    clicked
}

pub fn clear_search_button(
    ui: &mut egui::Ui,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(32.0, 36.0),
        Sense::click(),
    );
    let center = rect.center();
    let color = if response.hovered() { colors.text } else { colors.secondary };

    ui.painter().rect_filled(
        rect,
        9.0,
        if response.hovered() { colors.hover } else { Color32::TRANSPARENT },
    );
    ui.painter().line_segment(
        [center + egui::vec2(-4.0, -4.0), center + egui::vec2(4.0, 4.0)],
        Stroke::new(1.8, color),
    );
    ui.painter().line_segment(
        [center + egui::vec2(4.0, -4.0), center + egui::vec2(-4.0, 4.0)],
        Stroke::new(1.8, color),
    );

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let clicked = response.clicked();
    let _ = response.on_hover_text("Clear search and close");
    clicked
}

pub fn favorite_button(
    ui: &mut egui::Ui,
    favorite: bool,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(32.0, 32.0),
        Sense::click(),
    );

    let painter = ui.painter();
    if response.hovered() {
        painter.circle_filled(rect.center(), 15.0, colors.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if favorite { "♥" } else { "♡" },
        FontId::proportional(21.0),
        if favorite {
            Color32::from_rgb(244, 83, 129)
        } else {
            colors.secondary
        },
    );

    let clicked = response.clicked();
    let tooltip = if favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let _ = response.on_hover_text(tooltip);

    clicked
}

pub fn volume_button(
    ui: &mut egui::Ui,
    muted: bool,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(32.0, 32.0),
        Sense::click(),
    );
    let center = rect.center();
    let painter = ui.painter();
    let icon_color = if muted { colors.secondary } else { colors.text };

    if response.hovered() {
        painter.circle_filled(center, 15.0, colors.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    painter.rect_filled(
        Rect::from_center_size(
            center + egui::vec2(-6.0, 0.0),
            egui::vec2(4.0, 7.0),
        ),
        1.0,
        icon_color,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            center + egui::vec2(-4.0, -4.0),
            center + egui::vec2(3.0, -8.0),
            center + egui::vec2(3.0, 8.0),
            center + egui::vec2(-4.0, 4.0),
        ],
        icon_color,
        Stroke::NONE,
    ));

    if muted {
        painter.line_segment(
            [center + egui::vec2(5.0, -4.0), center + egui::vec2(10.0, 4.0)],
            Stroke::new(2.0, icon_color),
        );
        painter.line_segment(
            [center + egui::vec2(10.0, -4.0), center + egui::vec2(5.0, 4.0)],
            Stroke::new(2.0, icon_color),
        );
    } else {
        for (y1, y2) in [(-5.0, -3.0), (-2.0, 0.0), (1.0, 3.0), (3.0, 5.0)] {
            painter.line_segment(
                [center + egui::vec2(5.0, y1), center + egui::vec2(7.0, y2)],
                Stroke::new(1.6, icon_color),
            );
        }
    }

    let clicked = response.clicked();
    let _ = response.on_hover_text(if muted { "Unmute" } else { "Mute" });
    clicked
}

#[derive(Clone, Copy)]
pub enum ModeIcon {
    Shuffle,
    Repeat,
    RepeatOne,
}

fn paint_mode_icon(
    painter: &egui::Painter,
    icon: ModeIcon,
    center: Pos2,
    color: Color32,
) {
    let stroke = Stroke::new(2.2, color);
    let point = |offset: egui::Vec2| center + offset * 1.35;

    match icon {
        ModeIcon::Shuffle => {
            for (from, to) in [
                (egui::vec2(-7.0, -6.0), egui::vec2(-3.0, -6.0)),
                (egui::vec2(-3.0, -6.0), egui::vec2(4.0, 5.0)),
                (egui::vec2(4.0, 5.0), egui::vec2(7.0, 5.0)),
                (egui::vec2(-7.0, 6.0), egui::vec2(-3.0, 6.0)),
                (egui::vec2(-3.0, 6.0), egui::vec2(4.0, -5.0)),
                (egui::vec2(4.0, -5.0), egui::vec2(7.0, -5.0)),
            ] {
                painter.line_segment([point(from), point(to)], stroke);
            }
            painter.line_segment(
                [point(egui::vec2(7.0, 5.0)), point(egui::vec2(3.5, 2.0))],
                stroke,
            );
            painter.line_segment(
                [point(egui::vec2(7.0, 5.0)), point(egui::vec2(3.5, 8.0))],
                stroke,
            );
            painter.line_segment(
                [point(egui::vec2(7.0, -5.0)), point(egui::vec2(3.5, -8.0))],
                stroke,
            );
            painter.line_segment(
                [point(egui::vec2(7.0, -5.0)), point(egui::vec2(3.5, -2.0))],
                stroke,
            );
        }

        ModeIcon::Repeat | ModeIcon::RepeatOne => {
            for (from, to) in [
                (egui::vec2(-6.0, -4.0), egui::vec2(5.0, -4.0)),
                (egui::vec2(7.0, -4.0), egui::vec2(7.0, 4.0)),
                (egui::vec2(7.0, 4.0), egui::vec2(-5.0, 4.0)),
                (egui::vec2(-7.0, 4.0), egui::vec2(-7.0, -4.0)),
                (egui::vec2(5.0, -4.0), egui::vec2(2.0, -7.0)),
                (egui::vec2(5.0, -4.0), egui::vec2(2.0, -1.0)),
                (egui::vec2(-5.0, 4.0), egui::vec2(-2.0, 1.0)),
                (egui::vec2(-5.0, 4.0), egui::vec2(-2.0, 7.0)),
            ] {
                painter.line_segment([point(from), point(to)], stroke);
            }

            if matches!(icon, ModeIcon::RepeatOne) {
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "1",
                    FontId::proportional(12.0),
                    color,
                );
            }
        }
    }
}

pub fn volume_progress_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    width: f32,
    colors: Palette,
) -> bool {
    let previous = *value;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width.max(36.0), 24.0),
        Sense::click_and_drag(),
    );
    let track_rect = Rect::from_center_size(
        rect.center(),
        egui::vec2((rect.width() - 14.0).max(18.0), 6.0),
    );

    if response.clicked() {
        response.request_focus();
    }

    if response.dragged()
        || response.drag_stopped()
        || response.clicked()
    {
        if let Some(pointer) = response.interact_pointer_pos() {
            *value = ((pointer.x - track_rect.left())
                / track_rect.width().max(1.0))
                .clamp(0.0, 1.0);
        }
    }

    if response.has_focus() {
        let keyboard_value = ui.input(|input| {
            if input.key_pressed(egui::Key::Home) {
                Some(0.0)
            } else if input.key_pressed(egui::Key::End) {
                Some(1.0)
            } else {
                let step: f32 = if input.modifiers.shift {
                    0.1
                } else {
                    0.02
                };
                let mut change = 0.0_f32;

                if input.key_pressed(egui::Key::ArrowLeft)
                    || input.key_pressed(egui::Key::ArrowDown)
                {
                    change -= step;
                }
                if input.key_pressed(egui::Key::ArrowRight)
                    || input.key_pressed(egui::Key::ArrowUp)
                {
                    change += step;
                }

                (change != 0.0).then_some((*value + change).clamp(0.0, 1.0))
            }
        });

        if let Some(next) = keyboard_value {
            *value = next;
        }
    }

    *value = (*value).clamp(0.0, 1.0);

    let painter = ui.painter();
    let track_color = if response.hovered() || response.has_focus() {
        colors.hover
    } else {
        colors.progress_track
    };
    painter.rect_filled(track_rect, 3.0, track_color);

    let filled_width = track_rect.width() * *value;
    if filled_width > 0.0 {
        let fill_rect = Rect::from_min_max(
            track_rect.min,
            egui::pos2(
                track_rect.left() + filled_width,
                track_rect.bottom(),
            ),
        );
        painter.rect_filled(fill_rect, 3.0, colors.accent);
    }

    let knob_center = egui::pos2(
        track_rect.left() + filled_width,
        track_rect.center().y,
    );
    painter.circle_filled(knob_center, 7.0, colors.surface);
    painter.circle_stroke(
        knob_center,
        6.5,
        Stroke::new(
            if response.has_focus() { 2.0 } else { 1.5 },
            colors.accent,
        ),
    );
    painter.circle_filled(knob_center, 3.0, colors.accent);

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let changed = (*value - previous).abs() > f32::EPSILON;
    let tooltip = format!(
        "Volume: {:.0}% — drag to adjust, use arrow keys when focused",
        *value * 100.0,
    );
    let _ = response.on_hover_text(tooltip);
    changed
}

pub fn mode_button(
    ui: &mut egui::Ui,
    icon: ModeIcon,
    active: bool,
    tooltip: &str,
    colors: Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(38.0, 38.0),
        Sense::click(),
    );
    let background = if active || response.hovered() {
        colors.hover
    } else {
        Color32::TRANSPARENT
    };
    let icon_color = if active {
        colors.text
    } else {
        colors.secondary
    };

    ui.painter().rect_filled(rect, 10.0, background);
    paint_mode_icon(ui.painter(), icon, rect.center(), icon_color);

    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            9.0,
            Stroke::new(1.0, colors.border),
        );
    }

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if response.clicked() {
        response.request_focus();
    }
    let keyboard_clicked = response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Space)
                || input.key_pressed(egui::Key::Enter)
        });
    let clicked = response.clicked() || keyboard_clicked;
    let _ = response.on_hover_text(tooltip);
    clicked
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
        .rounding(11.0)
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
