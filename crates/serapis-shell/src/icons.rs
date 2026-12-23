//! Small pure `egui::Painter` glyphs for the Stitch Material icons.

use eframe::egui::{self, Color32, Painter, Pos2, Shape, Stroke, Vec2};

/// Material icon glyphs used by the launcher screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Contrast,
    Refresh,
    Sync,
    PlayArrow,
    Rocket,
    StopCircle,
    Apps,
    Verified,
    HardDrive,
    GraphicEq,
    Smartphone,
    Tune,
    DeployedCode,
    DarkMode,
    Terminal,
    Delete,
    DeleteForever,
    BugReport,
    Monitoring,
    FolderOpen,
    Download,
    CloudDownload,
    InstallDesktop,
    InstallMobile,
    ArrowForward,
    Check,
    Close,
    RadioChecked,
    RadioUnchecked,
    CheckCircle,
    Link,
    Memory,
}

fn at(center: Pos2, size: f32, x: f32, y: f32) -> Pos2 {
    Pos2::new(center.x + x * size, center.y + y * size)
}

fn stroke_width(size: f32) -> f32 {
    (size * 0.095).clamp(1.5, 2.4)
}

fn line(painter: &Painter, center: Pos2, size: f32, points: &[(f32, f32)], color: Color32) {
    let points: Vec<Pos2> = points
        .iter()
        .map(|(x, y)| at(center, size, *x, *y))
        .collect();
    painter.add(Shape::line(points, Stroke::new(stroke_width(size), color)));
}

fn closed(painter: &Painter, center: Pos2, size: f32, points: &[(f32, f32)], color: Color32) {
    let points: Vec<Pos2> = points
        .iter()
        .map(|(x, y)| at(center, size, *x, *y))
        .collect();
    painter.add(Shape::closed_line(
        points,
        Stroke::new(stroke_width(size), color),
    ));
}

fn fill_poly(painter: &Painter, center: Pos2, size: f32, points: &[(f32, f32)], color: Color32) {
    let points: Vec<Pos2> = points
        .iter()
        .map(|(x, y)| at(center, size, *x, *y))
        .collect();
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

fn circle_stroke(painter: &Painter, center: Pos2, radius: f32, color: Color32, width: f32) {
    painter.circle_stroke(center, radius, Stroke::new(width, color));
}

fn arc_points(center: Pos2, radius: f32, start_deg: f32, end_deg: f32) -> Vec<Pos2> {
    let segments = 18_i32;
    let mut points = Vec::with_capacity(19);
    for index in 0..=segments {
        let t = index as f32 / segments as f32;
        let angle = (start_deg + (end_deg - start_deg) * t).to_radians();
        points.push(Pos2::new(
            center.x + angle.cos() * radius,
            center.y + angle.sin() * radius,
        ));
    }
    points
}

fn arrow_arc(
    painter: &Painter,
    center: Pos2,
    size: f32,
    start_deg: f32,
    end_deg: f32,
    color: Color32,
) {
    let radius = size * 0.34;
    let width = stroke_width(size);
    let points = arc_points(center, radius, start_deg, end_deg);
    painter.add(Shape::line(points.clone(), Stroke::new(width, color)));
    if let Some(&tip) = points.last() {
        let end_rad = end_deg.to_radians();
        let mut direction = Vec2::new(-end_rad.sin(), end_rad.cos());
        if end_deg < start_deg {
            direction = -direction;
        }
        let head = size * 0.17;
        let back = tip - direction * head;
        let normal = Vec2::new(-direction.y, direction.x);
        let p1 = back + normal * head * 0.62;
        let p2 = back - normal * head * 0.62;
        painter.add(Shape::line(vec![p1, tip, p2], Stroke::new(width, color)));
    }
}

/// Paint one Material icon glyph centered on `center`.
pub fn paint_icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let s = size;
    let w = stroke_width(s);
    match icon {
        Icon::Contrast => {
            circle_stroke(painter, center, s * 0.42, color, w);
            let r = s * 0.30;
            let pts = [
                (0.0, -r / s),
                (-0.707 * r / s, -0.707 * r / s),
                (-r / s, 0.0),
                (-0.707 * r / s, 0.707 * r / s),
                (0.0, r / s),
            ];
            fill_poly(painter, center, s, &pts, color);
        }
        Icon::Refresh => {
            arrow_arc(painter, center, s, -55.0, 235.0, color);
        }
        Icon::Sync => {
            arrow_arc(painter, center, s, -150.0, -20.0, color);
            arrow_arc(painter, center, s, 30.0, 160.0, color);
        }
        Icon::PlayArrow => {
            fill_poly(
                painter,
                center,
                s,
                &[(-0.22, -0.34), (0.38, 0.0), (-0.22, 0.34)],
                color,
            );
        }
        Icon::Rocket => {
            closed(
                painter,
                center,
                s,
                &[
                    (0.34, -0.34),
                    (0.10, -0.26),
                    (-0.30, 0.10),
                    (-0.10, 0.30),
                    (0.26, 0.10),
                    (0.34, -0.34),
                ],
                color,
            );
            circle_stroke(painter, at(center, s, 0.08, -0.08), s * 0.09, color, w);
            line(
                painter,
                center,
                s,
                &[
                    (-0.30, 0.10),
                    (-0.38, 0.10),
                    (-0.42, 0.22),
                    (-0.30, 0.30),
                    (-0.20, 0.42),
                    (-0.10, 0.44),
                ],
                color,
            );
            line(
                painter,
                center,
                s,
                &[(-0.06, 0.36), (0.02, 0.44), (0.14, 0.42), (0.22, 0.34)],
                color,
            );
        }
        Icon::StopCircle => {
            circle_stroke(painter, center, s * 0.40, color, w);
            let half = s * 0.15;
            let rect = egui::Rect::from_center_size(center, egui::vec2(half * 2.0, half * 2.0));
            painter.rect_filled(rect, egui::CornerRadius::same(1), color);
        }
        Icon::Apps => {
            let side = s * 0.28;
            for (x, y) in [(-0.21, -0.21), (0.21, -0.21), (-0.21, 0.21), (0.21, 0.21)] {
                let c = at(center, s, x, y);
                let rect = egui::Rect::from_center_size(c, egui::vec2(side, side));
                painter.rect_filled(rect, egui::CornerRadius::same(2), color);
            }
        }
        Icon::Verified | Icon::CheckCircle => {
            circle_stroke(painter, center, s * 0.40, color, w);
            line(
                painter,
                center,
                s,
                &[(-0.20, 0.02), (-0.06, 0.16), (0.22, -0.16)],
                color,
            );
        }
        Icon::HardDrive => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.42, -0.26), at(center, s, 0.42, 0.26));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(3),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(painter, center, s, &[(-0.26, 0.10), (0.10, 0.10)], color);
            painter.circle_filled(at(center, s, 0.26, 0.10), s * 0.06, color);
        }
        Icon::GraphicEq => {
            let bars = [
                (-0.30, 0.14),
                (-0.15, 0.32),
                (0.0, 0.42),
                (0.15, 0.28),
                (0.30, 0.18),
            ];
            for (x, half) in bars {
                line(painter, center, s, &[(x, -half), (x, half)], color);
            }
        }
        Icon::Smartphone => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.22, -0.40), at(center, s, 0.22, 0.40));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(5),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(painter, center, s, &[(-0.05, 0.30), (0.05, 0.30)], color);
        }
        Icon::Tune => {
            for (y, knob) in [(-0.24, -0.10), (0.0, 0.16), (0.24, -0.18)] {
                line(painter, center, s, &[(-0.40, y), (0.40, y)], color);
                painter.circle_filled(at(center, s, knob, y), s * 0.09, color);
            }
        }
        Icon::DeployedCode => {
            closed(
                painter,
                center,
                s,
                &[
                    (-0.34, -0.06),
                    (-0.34, 0.14),
                    (0.0, 0.34),
                    (0.34, 0.14),
                    (0.34, -0.06),
                    (0.0, -0.26),
                    (-0.34, -0.06),
                ],
                color,
            );
            line(painter, center, s, &[(0.0, -0.26), (0.0, 0.02)], color);
            line(
                painter,
                center,
                s,
                &[(-0.34, -0.06), (0.0, 0.16), (0.34, -0.06)],
                color,
            );
        }
        Icon::DarkMode => {
            line(
                painter,
                center,
                s,
                &[
                    (0.10, -0.38),
                    (-0.16, -0.32),
                    (-0.34, -0.10),
                    (-0.36, 0.16),
                    (-0.20, 0.36),
                    (0.06, 0.38),
                    (0.28, 0.22),
                    (0.14, 0.14),
                    (-0.02, 0.06),
                    (-0.10, -0.14),
                    (0.02, -0.28),
                    (0.10, -0.38),
                ],
                color,
            );
        }
        Icon::Terminal => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.42, -0.34), at(center, s, 0.42, 0.34));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(3),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(
                painter,
                center,
                s,
                &[(-0.24, -0.14), (-0.08, 0.0), (-0.24, 0.14)],
                color,
            );
            line(painter, center, s, &[(0.02, 0.14), (0.24, 0.14)], color);
        }
        Icon::Delete | Icon::DeleteForever => {
            line(painter, center, s, &[(-0.34, -0.22), (0.34, -0.22)], color);
            line(painter, center, s, &[(-0.14, -0.32), (0.14, -0.32)], color);
            line(
                painter,
                center,
                s,
                &[(-0.26, -0.22), (-0.22, 0.36), (0.22, 0.36), (0.26, -0.22)],
                color,
            );
            if icon == Icon::DeleteForever {
                line(painter, center, s, &[(-0.12, -0.06), (0.12, 0.18)], color);
                line(painter, center, s, &[(0.12, -0.06), (-0.12, 0.18)], color);
            } else {
                line(painter, center, s, &[(-0.08, -0.10), (-0.07, 0.24)], color);
                line(painter, center, s, &[(0.08, -0.10), (0.07, 0.24)], color);
            }
        }
        Icon::BugReport => {
            let body =
                egui::Rect::from_min_max(at(center, s, -0.24, -0.16), at(center, s, 0.24, 0.40));
            painter.rect_stroke(
                body,
                egui::CornerRadius::same(10),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(painter, center, s, &[(-0.12, -0.28), (-0.18, -0.40)], color);
            line(painter, center, s, &[(0.12, -0.28), (0.18, -0.40)], color);
            for y in [-0.04, 0.14, 0.30] {
                line(painter, center, s, &[(-0.40, y), (-0.24, y)], color);
                line(painter, center, s, &[(0.24, y), (0.40, y)], color);
            }
        }
        Icon::Monitoring => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.42, -0.32), at(center, s, 0.42, 0.32));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(3),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(
                painter,
                center,
                s,
                &[
                    (-0.32, 0.06),
                    (-0.16, 0.06),
                    (-0.06, -0.18),
                    (0.06, 0.22),
                    (0.16, 0.06),
                    (0.32, 0.06),
                ],
                color,
            );
        }
        Icon::FolderOpen => {
            line(
                painter,
                center,
                s,
                &[
                    (-0.40, -0.28),
                    (-0.12, -0.28),
                    (-0.04, -0.38),
                    (0.16, -0.38),
                    (0.22, -0.28),
                    (0.40, -0.28),
                    (0.40, 0.30),
                    (-0.40, 0.30),
                    (-0.40, -0.28),
                ],
                color,
            );
            line(
                painter,
                center,
                s,
                &[(-0.40, 0.30), (-0.30, -0.04), (0.36, -0.04)],
                color,
            );
        }
        Icon::Download => {
            line(painter, center, s, &[(0.0, -0.34), (0.0, 0.14)], color);
            line(
                painter,
                center,
                s,
                &[(-0.20, -0.06), (0.0, 0.16), (0.20, -0.06)],
                color,
            );
            line(painter, center, s, &[(-0.32, 0.34), (0.32, 0.34)], color);
        }
        Icon::CloudDownload => {
            circle_stroke(painter, at(center, s, -0.16, 0.04), s * 0.18, color, w);
            circle_stroke(painter, at(center, s, 0.06, -0.08), s * 0.22, color, w);
            circle_stroke(painter, at(center, s, 0.26, 0.08), s * 0.16, color, w);
            line(painter, center, s, &[(-0.28, 0.24), (0.36, 0.24)], color);
            line(painter, center, s, &[(0.0, -0.04), (0.0, 0.22)], color);
            line(
                painter,
                center,
                s,
                &[(-0.12, 0.10), (0.0, 0.24), (0.12, 0.10)],
                color,
            );
        }
        Icon::InstallDesktop => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.40, -0.34), at(center, s, 0.40, 0.14));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(2),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(painter, center, s, &[(0.0, 0.14), (0.0, 0.32)], color);
            line(painter, center, s, &[(-0.20, 0.32), (0.20, 0.32)], color);
            line(painter, center, s, &[(0.0, -0.24), (0.0, 0.04)], color);
            line(
                painter,
                center,
                s,
                &[(-0.12, -0.08), (0.0, 0.06), (0.12, -0.08)],
                color,
            );
        }
        Icon::InstallMobile => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.24, -0.40), at(center, s, 0.24, 0.40));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(5),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            line(painter, center, s, &[(0.0, -0.18), (0.0, 0.16)], color);
            line(
                painter,
                center,
                s,
                &[(-0.12, 0.04), (0.0, 0.18), (0.12, 0.04)],
                color,
            );
        }
        Icon::ArrowForward => {
            line(painter, center, s, &[(-0.34, 0.0), (0.34, 0.0)], color);
            line(
                painter,
                center,
                s,
                &[(0.12, -0.22), (0.36, 0.0), (0.12, 0.22)],
                color,
            );
        }
        Icon::Check => {
            line(
                painter,
                center,
                s,
                &[(-0.28, 0.02), (-0.08, 0.22), (0.30, -0.20)],
                color,
            );
        }
        Icon::Close => {
            line(painter, center, s, &[(-0.24, -0.24), (0.24, 0.24)], color);
            line(painter, center, s, &[(0.24, -0.24), (-0.24, 0.24)], color);
        }
        Icon::RadioChecked => {
            circle_stroke(painter, center, s * 0.38, color, w);
            painter.circle_filled(center, s * 0.18, color);
        }
        Icon::RadioUnchecked => {
            circle_stroke(painter, center, s * 0.38, color, w);
        }
        Icon::Link => {
            line(
                painter,
                center,
                s,
                &[
                    (-0.30, 0.18),
                    (-0.12, 0.0),
                    (-0.02, 0.04),
                    (-0.04, 0.16),
                    (-0.22, 0.30),
                ],
                color,
            );
            line(
                painter,
                center,
                s,
                &[
                    (0.30, -0.18),
                    (0.12, 0.0),
                    (0.02, -0.04),
                    (0.04, -0.16),
                    (0.22, -0.30),
                ],
                color,
            );
            line(painter, center, s, &[(-0.10, 0.10), (0.10, -0.10)], color);
        }
        Icon::Memory => {
            let rect =
                egui::Rect::from_min_max(at(center, s, -0.28, -0.28), at(center, s, 0.28, 0.28));
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(2),
                Stroke::new(w, color),
                egui::StrokeKind::Inside,
            );
            let inner =
                egui::Rect::from_min_max(at(center, s, -0.12, -0.12), at(center, s, 0.12, 0.12));
            painter.rect_filled(inner, egui::CornerRadius::same(1), color);
            for offset in [-0.16, 0.0, 0.16] {
                line(
                    painter,
                    center,
                    s,
                    &[(offset, -0.42), (offset, -0.28)],
                    color,
                );
                line(painter, center, s, &[(offset, 0.28), (offset, 0.42)], color);
                line(
                    painter,
                    center,
                    s,
                    &[(-0.42, offset), (-0.28, offset)],
                    color,
                );
                line(painter, center, s, &[(0.28, offset), (0.42, offset)], color);
            }
        }
    }
}
