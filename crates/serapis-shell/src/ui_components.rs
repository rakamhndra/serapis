//! Material 3 Expressive primitives shared by the launcher screens.
//!
//! The geometry and colours mirror the Stitch launcher references: connected
//! pill buttons, a pill tab switcher, 52x32 switches with check/close handles,
//! rounded input fields, tonal status chips, the eight-sided cookie badge, and
//! linear plus wavy progress indicators.

use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Margin, Pos2, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::icons::{Icon, paint_icon};
use crate::theme::{self, Roles};

/// Height of the pill tab container in the top bar.
pub const NAV_HEIGHT: f32 = 40.0;
/// Standard action button height.
pub const CONTROL_HEIGHT: f32 = 36.0;
/// Hero primary action height.
pub const HERO_ACTION_HEIGHT: f32 = 44.0;
/// Compact chip and dock button height.
pub const SMALL_HEIGHT: f32 = 28.0;
/// M3 Expressive switch track size.
pub const SWITCH_WIDTH: f32 = 52.0;
/// M3 Expressive switch track size.
pub const SWITCH_HEIGHT: f32 = 32.0;

/// Fully rounded pill shape.
pub fn pill() -> CornerRadius {
    theme::corner(theme::CORNER_FULL)
}

/// Connected button shape with full corners on the left and `inner` radius on the right.
pub fn connected_left(inner: u8) -> CornerRadius {
    CornerRadius {
        nw: theme::CORNER_FULL,
        ne: inner,
        sw: theme::CORNER_FULL,
        se: inner,
    }
}

/// Connected button shape with `inner` radius on the left and full corners on the right.
pub fn connected_right(inner: u8) -> CornerRadius {
    CornerRadius {
        nw: inner,
        ne: theme::CORNER_FULL,
        sw: inner,
        se: theme::CORNER_FULL,
    }
}

/// Animate one interaction state with an official Material 3 Expressive spring.
pub fn animate_state(
    ctx: &egui::Context,
    id: egui::Id,
    value: bool,
    spring: theme::MotionSpring,
) -> f32 {
    theme::animate_spring(ctx, id, value, spring)
}

/// Blend two colours in sRGB space, including alpha.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| -> u8 {
        let value = f32::from(from) + (f32::from(to) - f32::from(from)) * t;
        let rounded = value.round();
        if rounded <= 0.0 {
            0
        } else if rounded >= 255.0 {
            255
        } else {
            rounded as u8
        }
    };
    Color32::from_rgba_unmultiplied(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
        channel(a.a(), b.a()),
    )
}

/// Colour roles for a tonal chip or badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    Neutral,
    Error,
}

/// Resolve foreground and background roles for a tone.
pub fn tone_colors(tone: Tone, roles: &Roles) -> (Color32, Color32) {
    match tone {
        Tone::Primary => (roles.on_primary_container, roles.primary_container),
        Tone::Secondary => (roles.on_secondary_container, roles.secondary_container),
        Tone::Neutral => (roles.on_surface, roles.surface_container_highest),
        Tone::Error => (roles.on_error_container, roles.error_container),
    }
}

/// Button emphasis matching the Stitch component sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Tonal,
    Elevated,
    Surface,
    Secondary,
    Error,
}

/// Builder for a Material 3 Expressive action button.
#[derive(Debug, Clone)]
pub struct ActionButton<'a> {
    label: &'a str,
    icon: Option<Icon>,
    trailing_icon: Option<Icon>,
    kind: ButtonKind,
    corners: CornerRadius,
    width: Option<f32>,
    height: f32,
    icon_size: f32,
    padding_x: f32,
    font: Option<FontId>,
}

impl<'a> ActionButton<'a> {
    /// Create a primary pill button.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            trailing_icon: None,
            kind: ButtonKind::Primary,
            corners: pill(),
            width: None,
            height: CONTROL_HEIGHT,
            icon_size: 18.0,
            padding_x: 16.0,
            font: None,
        }
    }

    /// Primary container fill with paired on-primary text.
    pub fn primary(label: &'a str) -> Self {
        Self::new(label)
    }

    /// Tonal surface-container action.
    pub fn tonal(label: &'a str) -> Self {
        Self::new(label).kind(ButtonKind::Tonal)
    }

    /// Highest surface-container action for use on raised or selected cards.
    pub fn elevated(label: &'a str) -> Self {
        Self::new(label).kind(ButtonKind::Elevated)
    }

    /// Contrasting surface action used on hero cards.
    pub fn surface(label: &'a str) -> Self {
        Self::new(label).kind(ButtonKind::Surface)
    }

    /// Secondary-container action.
    pub fn secondary(label: &'a str) -> Self {
        Self::new(label).kind(ButtonKind::Secondary)
    }

    /// Destructive error action.
    pub fn error(label: &'a str) -> Self {
        Self::new(label).kind(ButtonKind::Error)
    }

    /// Add a leading Material glyph.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Add a trailing Material glyph.
    pub fn trailing_icon(mut self, icon: Icon) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    /// Override the button emphasis.
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// Use a connected-group corner shape.
    pub fn corners(mut self, corners: CornerRadius) -> Self {
        self.corners = corners;
        self
    }

    /// Fill an exact width instead of the intrinsic label width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Set the row height.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Set the leading glyph size.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// Set horizontal content padding.
    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = padding;
        self
    }

    /// Override the label font.
    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }

    fn colors(
        &self,
        enabled: bool,
        hovered: bool,
        pressed: bool,
        dark: bool,
        roles: &Roles,
    ) -> (Color32, Color32, Stroke) {
        if !enabled {
            return (
                roles.surface_container_highest,
                roles.on_surface_variant,
                Stroke::NONE,
            );
        }
        match self.kind {
            ButtonKind::Primary => {
                let alpha = if pressed {
                    0.82
                } else if hovered {
                    0.92
                } else {
                    1.0
                };
                (
                    theme::with_alpha(roles.primary, alpha),
                    roles.on_primary,
                    Stroke::NONE,
                )
            }
            ButtonKind::Tonal => {
                if hovered || pressed {
                    (
                        roles.primary_container,
                        roles.on_primary_container,
                        Stroke::new(if pressed { 2.0_f32 } else { 1.0_f32 }, roles.primary),
                    )
                } else {
                    (roles.surface_container_high, roles.on_surface, Stroke::NONE)
                }
            }
            ButtonKind::Elevated => {
                if hovered || pressed {
                    (
                        roles.primary_container,
                        roles.on_primary_container,
                        Stroke::new(if pressed { 2.0_f32 } else { 1.0_f32 }, roles.primary),
                    )
                } else {
                    (
                        roles.surface_container_highest,
                        roles.on_surface,
                        Stroke::NONE,
                    )
                }
            }
            ButtonKind::Surface => {
                if hovered || pressed {
                    (
                        roles.primary_container,
                        roles.on_primary_container,
                        Stroke::NONE,
                    )
                } else if dark {
                    (roles.surface_container, roles.on_surface, Stroke::NONE)
                } else {
                    (
                        roles.surface_container_lowest,
                        roles.on_surface,
                        Stroke::NONE,
                    )
                }
            }
            ButtonKind::Secondary => {
                let alpha = if pressed {
                    0.82
                } else if hovered {
                    0.92
                } else {
                    1.0
                };
                (
                    theme::with_alpha(roles.secondary_container, alpha),
                    roles.on_secondary_container,
                    Stroke::NONE,
                )
            }
            ButtonKind::Error => {
                let alpha = if pressed {
                    0.82
                } else if hovered {
                    0.92
                } else {
                    1.0
                };
                (
                    theme::with_alpha(roles.error, alpha),
                    roles.on_error,
                    Stroke::NONE,
                )
            }
        }
    }

    /// Draw the button and return whether it was activated.
    pub fn show(self, ui: &mut Ui, enabled: bool, dark: bool, roles: &Roles) -> bool {
        let font = self.font.clone().unwrap_or_else(theme::font_label_lg);
        let measure =
            ui.painter()
                .layout_no_wrap(self.label.to_owned(), font.clone(), Color32::PLACEHOLDER);
        let text_width = measure.size().x;
        let icon_width = if self.icon.is_some() {
            self.icon_size
        } else {
            0.0
        };
        let leading_gap = if self.icon.is_some() { 8.0 } else { 0.0 };
        let trailing_width = if self.trailing_icon.is_some() {
            self.icon_size
        } else {
            0.0
        };
        let trailing_gap = if self.trailing_icon.is_some() {
            8.0
        } else {
            0.0
        };
        let content_width = icon_width + leading_gap + text_width + trailing_gap + trailing_width;
        let width = self
            .width
            .unwrap_or((content_width + self.padding_x * 2.0).max(0.0));
        let height = self.height.max(measure.size().y);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.label));
        let response = if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        };
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();
        let hover_t = animate_state(
            ui.ctx(),
            response.id.with("hover"),
            hovered,
            theme::MOTION_EFFECTS_FAST,
        );
        let press_t = animate_state(
            ui.ctx(),
            response.id.with("press"),
            pressed,
            theme::MOTION_EFFECTS_FAST,
        );
        let (base_fill, base_foreground, _) = self.colors(enabled, false, false, dark, roles);
        let (hover_fill, hover_foreground, hover_stroke) =
            self.colors(enabled, true, false, dark, roles);
        let (press_fill, press_foreground, press_stroke) =
            self.colors(enabled, true, true, dark, roles);
        let hover_fill = mix(base_fill, hover_fill, hover_t);
        let hover_foreground = mix(base_foreground, hover_foreground, hover_t);
        let fill = mix(hover_fill, press_fill, press_t);
        let foreground = mix(hover_foreground, press_foreground, press_t);
        let stroke_source = if press_t >= hover_t {
            press_stroke
        } else {
            hover_stroke
        };
        let stroke_t = hover_t.max(press_t);
        let stroke = if stroke_source.width > 0.0 && stroke_t > 0.001 {
            Stroke::new(stroke_source.width * stroke_t, stroke_source.color)
        } else {
            Stroke::NONE
        };
        let painter = ui.painter();
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                self.corners,
                Stroke::new(2.0_f32, roles.primary),
                StrokeKind::Outside,
            );
        }
        painter.rect_filled(rect, self.corners, fill);
        if stroke.width > 0.0 {
            painter.rect_stroke(rect, self.corners, stroke, StrokeKind::Inside);
        }
        let start_x = rect.center().x - content_width / 2.0;
        if let Some(icon) = self.icon {
            let center = Pos2::new(start_x + icon_width / 2.0, rect.center().y);
            paint_icon(
                painter,
                icon,
                center,
                icon_size_for(self.icon_size),
                foreground,
            );
        }
        let galley = painter.layout_no_wrap(self.label.to_owned(), font, foreground);
        let text_x = start_x + icon_width + leading_gap;
        let text_pos = Pos2::new(text_x, rect.center().y - galley.size().y / 2.0);
        painter.galley(text_pos, galley, foreground);
        if let Some(icon) = self.trailing_icon {
            let center = Pos2::new(
                text_x + text_width + trailing_gap + trailing_width / 2.0,
                rect.center().y,
            );
            paint_icon(
                painter,
                icon,
                center,
                icon_size_for(self.icon_size),
                foreground,
            );
        }
        enabled && response.clicked()
    }
}

fn icon_size_for(size: f32) -> f32 {
    size.max(12.0)
}

/// Draw a rounded tonal status chip.
pub fn chip(ui: &mut Ui, label: &str, fill: Color32, foreground: Color32) -> Response {
    let font = theme::font_label_md();
    let measure = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), foreground);
    let width = measure.size().x + 24.0;
    let height = 24.0_f32.max(measure.size().y + 8.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, pill(), fill);
    let galley = painter.layout_no_wrap(label.to_owned(), font, foreground);
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        foreground,
    );
    response
}

/// Draw a status chip from a tone role.
pub fn tone_chip(ui: &mut Ui, label: &str, tone: Tone, roles: &Roles) -> Response {
    let (foreground, fill) = tone_colors(tone, roles);
    chip(ui, label, fill, foreground)
}

/// Round 40 px icon-only button used for the header theme toggle.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, dark: bool, roles: &Roles) -> bool {
    let size = Vec2::splat(40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = animate_state(
        ui.ctx(),
        response.id.with("hover"),
        hovered,
        theme::MOTION_EFFECTS_FAST,
    );
    let base_fill = if dark {
        roles.surface_container
    } else {
        roles.surface_container_high
    };
    let fill = mix(base_fill, roles.primary_container, hover_t);
    let color = mix(roles.on_surface, roles.on_primary_container, hover_t);
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            pill(),
            Stroke::new(2.0_f32, roles.primary),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(rect, pill(), fill);
    paint_icon(painter, icon, rect.center(), 20.0, color);
    response.clicked()
}

/// Pill segmented tab bar; returns the index clicked this frame.
pub fn pill_tabs(
    ui: &mut Ui,
    labels: &[&str],
    selected: usize,
    _dark: bool,
    roles: &Roles,
) -> Option<usize> {
    let font = theme::font_label_lg();
    let mut clicked = None;
    let frame = egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(pill())
        .inner_margin(Margin::same(4));
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (index, label) in labels.iter().enumerate() {
                let is_selected = index == selected;
                let measure = ui.painter().layout_no_wrap(
                    (*label).to_owned(),
                    font.clone(),
                    Color32::PLACEHOLDER,
                );
                let width = measure.size().x + 32.0;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Button, true, is_selected, *label)
                });
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                let hovered = response.hovered();
                let hover_t = animate_state(
                    ui.ctx(),
                    response.id.with("hover"),
                    hovered && !is_selected,
                    theme::MOTION_EFFECTS_FAST,
                );
                let selected_t = animate_state(
                    ui.ctx(),
                    response.id.with("selected"),
                    is_selected,
                    theme::MOTION_SPATIAL_DEFAULT,
                );
                let hover_fill = mix(Color32::TRANSPARENT, roles.surface_container_high, hover_t);
                let fill = mix(hover_fill, roles.primary, selected_t);
                let hover_color = mix(roles.on_surface_variant, roles.on_surface, hover_t);
                let color = mix(hover_color, roles.on_primary, selected_t);
                let painter = ui.painter();
                if response.has_focus() {
                    painter.rect_stroke(
                        rect.expand(2.0),
                        pill(),
                        Stroke::new(2.0_f32, roles.primary),
                        StrokeKind::Outside,
                    );
                }
                if fill.a() > 0 {
                    painter.rect_filled(rect, pill(), fill);
                }
                let galley = painter.layout_no_wrap((*label).to_owned(), font.clone(), color);
                painter.galley(
                    Pos2::new(
                        rect.center().x - galley.size().x / 2.0,
                        rect.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    color,
                );
                if response.clicked() {
                    clicked = Some(index);
                }
            }
        });
    });
    clicked
}

/// True 52x32 Material 3 pill switch with check/close handles.
pub fn switch(ui: &mut Ui, value: &mut bool, label: &str, _dark: bool, roles: &Roles) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(SWITCH_WIDTH, SWITCH_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let mut changed = false;
    if response.clicked() {
        *value = !*value;
        changed = true;
    }
    let t = animate_state(
        ui.ctx(),
        response.id.with("track"),
        *value,
        theme::MOTION_SPATIAL_DEFAULT,
    );
    let off_track = roles.surface_container_highest;
    let track_fill = mix(off_track, roles.primary, t);
    let handle_fill = mix(roles.outline, roles.on_primary, t);
    let handle_icon = mix(roles.surface_container_highest, roles.primary, t);
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            pill(),
            Stroke::new(2.0_f32, roles.primary),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(rect, pill(), track_fill);
    if t < 0.999 {
        painter.rect_stroke(
            rect,
            pill(),
            Stroke::new(2.0_f32, theme::with_alpha(roles.outline, 1.0 - t)),
            StrokeKind::Inside,
        );
    }
    let off_x = rect.left() + 16.0;
    let on_x = rect.right() - 16.0;
    let knob_x = off_x + (on_x - off_x) * t;
    let knob_center = Pos2::new(knob_x, rect.center().y);
    painter.circle_filled(knob_center, 12.0, handle_fill);
    let icon = if *value { Icon::Check } else { Icon::Close };
    paint_icon(painter, icon, knob_center, 16.0, handle_icon);
    changed
}

/// Outlined, rounded single-line text field using the monospace metadata face.
pub fn text_field(
    ui: &mut Ui,
    id_salt: impl Hash,
    text: &mut String,
    hint: &str,
    _dark: bool,
    roles: &Roles,
) -> Response {
    let id = ui.make_persistent_id(("text_field", id_salt));
    let focused = ui.memory(|memory| memory.has_focus(id));
    let focus_t = animate_state(
        ui.ctx(),
        id.with("focus"),
        focused,
        theme::MOTION_EFFECTS_FAST,
    );
    let stroke = Stroke::new(
        1.0_f32 + focus_t,
        mix(roles.outline_variant, roles.primary, focus_t),
    );
    let frame = egui::Frame::NONE
        .fill(roles.surface_container_lowest)
        .corner_radius(theme::corner(theme::CORNER_INPUT))
        .stroke(stroke)
        .inner_margin(Margin::symmetric(12, 8));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::singleline(text)
                    .id(id)
                    .frame(false)
                    .font(theme::font_mono_sm())
                    .text_color(roles.on_surface)
                    .hint_text(RichText::new(hint).color(roles.on_surface_variant))
                    .margin(Margin::same(0))
                    .desired_width(f32::INFINITY),
            )
        })
        .inner
}

/// Material 3 slider for a 0 to 100 percentage using the official M3 component tokens.
///
/// Active track: 4 px primary; inactive track: 4 px surface-container-highest; handle: 20 px
/// primary circle; state layer: 40 px with hover 0.08, focus 0.12, and pressed 0.12.
pub fn m3_slider(ui: &mut Ui, value: &mut u8, width: f32, label: &str, roles: &Roles) -> Response {
    let height = 32.0_f32;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), label));
    let mut response = response.on_hover_cursor(CursorIcon::PointingHand);

    let handle_radius = 10.0_f32;
    let track_height = 4.0_f32;
    let center_y = rect.center().y;
    let track_left = rect.left() + handle_radius;
    let track_right = rect.right() - handle_radius;
    let track_width = (track_right - track_left).max(1.0);
    let mut changed = false;

    if let Some(pointer) = response.interact_pointer_pos() {
        let normalized = ((pointer.x - track_left) / track_width).clamp(0.0, 1.0);
        let next = (normalized * 100.0).round().clamp(0.0, 100.0) as u8;
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    if response.has_focus() {
        ui.ctx().memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (decrement, increment) = ui.input(|input| {
            let increment =
                input.num_presses(egui::Key::ArrowRight) + input.num_presses(egui::Key::ArrowUp);
            let decrement =
                input.num_presses(egui::Key::ArrowLeft) + input.num_presses(egui::Key::ArrowDown);
            (decrement, increment)
        });
        let mut next = *value;
        if increment > 0 {
            next = next.saturating_add(5).min(100);
        }
        if decrement > 0 {
            next = next.saturating_sub(5);
        }
        if ui.input(|input| input.key_pressed(egui::Key::Home)) {
            next = 0;
        }
        if ui.input(|input| input.key_pressed(egui::Key::End)) {
            next = 100;
        }
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    if changed {
        response.mark_changed();
    }

    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let hover_t = animate_state(
        ui.ctx(),
        response.id.with("hover"),
        hovered,
        theme::MOTION_EFFECTS_FAST,
    );
    let press_t = animate_state(
        ui.ctx(),
        response.id.with("press"),
        pressed,
        theme::MOTION_EFFECTS_FAST,
    );
    let focus_t = animate_state(
        ui.ctx(),
        response.id.with("focus"),
        response.has_focus(),
        theme::MOTION_EFFECTS_DEFAULT,
    );
    let state_opacity = (0.08 * hover_t).max(0.12 * press_t).max(0.12 * focus_t);

    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(2.0),
            pill(),
            Stroke::new(2.0_f32, theme::with_alpha(roles.primary, focus_t)),
            StrokeKind::Inside,
        );
    }
    let normalized = f32::from(*value) / 100.0;
    let handle_x = track_left + track_width * normalized;
    let stop = handle_radius + 6.0;
    let active_end = (handle_x - stop).max(track_left);
    let inactive_start = (handle_x + stop).min(track_right);
    let track_rect = |left: f32, right: f32| {
        Rect::from_min_max(
            Pos2::new(left, center_y - track_height * 0.5),
            Pos2::new(right, center_y + track_height * 0.5),
        )
    };
    if active_end > track_left {
        painter.rect_filled(track_rect(track_left, active_end), pill(), roles.primary);
    }
    if track_right > inactive_start {
        painter.rect_filled(
            track_rect(inactive_start, track_right),
            pill(),
            roles.surface_container_highest,
        );
    }
    let handle_center = Pos2::new(handle_x, center_y);
    painter.circle_filled(
        handle_center + Vec2::new(0.0, 1.0),
        handle_radius,
        Color32::from_rgba_unmultiplied(0, 0, 0, 32),
    );
    if state_opacity > 0.001 {
        painter.circle_filled(
            handle_center,
            20.0,
            theme::with_alpha(roles.primary, state_opacity),
        );
    }
    painter.circle_filled(handle_center, handle_radius, roles.primary);
    response
}

/// Draw the eight-sided M3 Expressive cookie badge with an optional glyph.
pub fn status_badge(
    ui: &mut Ui,
    size: f32,
    fill: Color32,
    icon: Option<Icon>,
    icon_color: Color32,
) -> Rect {
    status_badge_with_icon_size(ui, size, fill, icon, icon_color, size * 0.43)
}

/// Draw the eight-sided cookie badge with an explicit glyph size.
pub fn status_badge_with_icon_size(
    ui: &mut Ui,
    size: f32,
    fill: Color32,
    icon: Option<Icon>,
    icon_color: Color32,
    icon_size: f32,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    theme::paint_cookie_badge(ui.painter(), rect, fill);
    if let Some(icon) = icon {
        paint_icon(ui.painter(), icon, rect.center(), icon_size, icon_color);
    }
    rect
}

/// Draw a rounded icon tile used inside cards and app rows.
pub fn icon_tile(
    ui: &mut Ui,
    size: f32,
    radius: u8,
    fill: Color32,
    icon: Icon,
    color: Color32,
    icon_size: f32,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::corner(radius), fill);
    paint_icon(painter, icon, rect.center(), icon_size, color);
    rect
}

/// One pixel horizontal divider in a card.
pub fn divider(ui: &mut Ui, roles: &Roles) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, roles.outline_variant);
}

/// Rounded tonal card with consistent width and padding.
pub fn card<R>(
    ui: &mut Ui,
    fill: Color32,
    radius: u8,
    padding: i8,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    card_with_stroke(ui, fill, radius, padding, Stroke::NONE, add)
}

/// Rounded card with an optional outline.
pub fn card_with_stroke<R>(
    ui: &mut Ui,
    fill: Color32,
    radius: u8,
    padding: i8,
    stroke: Stroke,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let frame = egui::Frame::NONE
        .fill(fill)
        .corner_radius(theme::corner(radius))
        .stroke(stroke)
        .inner_margin(Margin::same(padding));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Linear progress indicator; `fraction` is clamped to `0.0..=1.0`.
pub fn linear_progress(
    ui: &mut Ui,
    fraction: f32,
    track: Color32,
    fill: Color32,
    height: f32,
) -> Rect {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, pill(), track);
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if fraction > 0.0 {
        let filled = Rect::from_min_size(
            rect.min,
            Vec2::new(
                (rect.width() * fraction).max(height.min(rect.width())),
                height,
            ),
        );
        painter.rect_filled(filled, pill(), fill);
    }
    rect
}

/// Segmented storage bar. Each entry is `(fraction, colour)`; fractions are clamped.
pub fn segmented_progress(
    ui: &mut Ui,
    segments: &[(f32, Color32)],
    track: Color32,
    height: f32,
) -> Rect {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, pill(), track);
    let padding = 2.0_f32;
    let inner = rect.shrink2(Vec2::splat(padding));
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return rect;
    }
    let gap = 2.0_f32;
    let available = inner.width();
    let mut x = inner.left();
    for (fraction, color) in segments {
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if fraction <= 0.0 || x >= inner.right() {
            continue;
        }
        let remaining = inner.right() - x;
        let width = (available * fraction).min(remaining);
        if width <= 0.0 {
            continue;
        }
        let segment =
            Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(width, inner.height()));
        painter.rect_filled(
            segment,
            CornerRadius::same(theme::CORNER_EXTRA_SMALL.min(inner.height() as u8)),
            *color,
        );
        x += width + gap;
    }
    rect
}

/// Wavy progress state. Indeterminate animates a moving window without a percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProgressState {
    Determinate(f32),
    Indeterminate,
}

fn paint_wave(painter: &egui::Painter, points: &[Pos2], color: Color32, width: f32) {
    if points.len() < 2 {
        return;
    }
    let Some(first) = points.first().copied() else {
        return;
    };
    let Some(last) = points.last().copied() else {
        return;
    };
    painter.add(egui::Shape::line(
        points.to_vec(),
        Stroke::new(width, color),
    ));
    painter.circle_filled(first, width * 0.5, color);
    painter.circle_filled(last, width * 0.5, color);
}

/// Compact indeterminate Material 3 Expressive loading indicator used while content loads.
pub fn loading_indicator(ui: &mut Ui, roles: &Roles) -> Rect {
    wavy_progress(
        ui,
        ProgressState::Indeterminate,
        theme::with_alpha(roles.on_surface, 0.18),
        roles.primary,
    )
}

/// Wavy progress indicator; determinate values are clamped to `0.0..=1.0`.
///
/// Determinate fill uses the official slow spatial spring; the indeterminate band integrates
/// with clamped `dt` so it stays smooth on slow frames without inventing a custom easing curve.
pub fn wavy_progress(ui: &mut Ui, state: ProgressState, track: Color32, fill: Color32) -> Rect {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let widget_id = ui
        .id()
        .with(("wavy_progress", rect.min.x.to_bits(), rect.min.y.to_bits()));
    let cycles = rect.width() / 36.0;
    let segments = ((cycles * 8.0).ceil() as u32).max(64);
    let points = theme::wave_points(rect, rect.height() * 0.25, cycles, segments);
    let painter = ui.painter();
    paint_wave(painter, &points, track, 4.0_f32);
    match state {
        ProgressState::Determinate(progress) => {
            let clamped = if progress.is_finite() {
                progress.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let animated = theme::spring_value(
                ui.ctx(),
                widget_id.with("fill"),
                clamped,
                theme::MOTION_SPATIAL_SLOW,
            )
            .clamp(0.0, 1.0);
            let cutoff = rect.left() + rect.width() * animated;
            let filled: Vec<Pos2> = points
                .into_iter()
                .take_while(|point| point.x <= cutoff)
                .collect();
            paint_wave(painter, &filled, fill, 4.0_f32);
        }
        ProgressState::Indeterminate => {
            let time = ui.input(|input| input.time) as f32;
            let phase = (time * 0.32).rem_euclid(1.0);
            let band = (0.30 + (time * 2.4).sin() * 0.08).clamp(0.22, 0.38);
            let mut filled = Vec::new();
            let mut previous_in_band = false;
            for (index, point) in points.iter().enumerate() {
                let t = index as f32 / segments as f32;
                let distance = (phase + band - t).rem_euclid(1.0);
                let in_band = distance <= band;
                if in_band {
                    if !previous_in_band && !filled.is_empty() {
                        paint_wave(painter, &filled, fill, 4.0_f32);
                        filled.clear();
                    }
                    filled.push(*point);
                } else if previous_in_band && !filled.is_empty() {
                    paint_wave(painter, &filled, fill, 4.0_f32);
                    filled.clear();
                }
                previous_in_band = in_band;
            }
            paint_wave(painter, &filled, fill, 4.0_f32);
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
    rect
}

/// Measure a single line of text with the given font.
pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    let galley: Arc<egui::Galley> =
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    galley.size().x
}
