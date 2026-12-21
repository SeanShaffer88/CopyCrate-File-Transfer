use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind};
use std::time::{Duration, Instant};
use windows::UI::ViewManagement::{AccessibilitySettings, UIColorType, UISettings};

#[derive(Clone, Copy)]
struct Appearance {
    start: Color32,
    end: Color32,
    track: Color32,
    outline: Color32,
    stripes: bool,
    animate: bool,
}

fn appearance(ui: &egui::Ui) -> Appearance {
    let id = egui::Id::new("windows-transfer-appearance");
    let now = Instant::now();
    if let Some((when, palette)) = ui
        .ctx()
        .data(|data| data.get_temp::<(Instant, Appearance)>(id))
        && now.saturating_duration_since(when) < Duration::from_secs(2)
    {
        return palette;
    }
    let visual = ui.visuals();
    let settings = UISettings::new().ok();
    let system = |tone| {
        let c = settings.as_ref()?.GetColorValue(tone).ok()?;
        Some(Color32::from_rgb(c.R, c.G, c.B))
    };
    let accent = system(UIColorType::Accent).unwrap_or(visual.selection.bg_fill);
    let contrast = AccessibilitySettings::new()
        .ok()
        .and_then(|settings| settings.HighContrast().ok())
        .unwrap_or(false);
    let palette = if contrast {
        Appearance {
            start: accent,
            end: accent,
            track: system(UIColorType::Background).unwrap_or(visual.extreme_bg_color),
            outline: system(UIColorType::Foreground).unwrap_or(visual.text_color()),
            stripes: false,
            animate: false,
        }
    } else {
        let mut shade = egui::ecolor::Hsva::from(accent);
        shade.h = (shade.h + 0.09).fract();
        shade.v = shade.v.max(0.62);
        Appearance {
            start: system(UIColorType::AccentLight1).unwrap_or(accent),
            end: Color32::from(shade),
            track: visual.extreme_bg_color,
            outline: visual.widgets.noninteractive.bg_stroke.color,
            stripes: true,
            animate: settings
                .as_ref()
                .and_then(|s| s.AnimationsEnabled().ok())
                .unwrap_or(false),
        }
    };
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, (now, palette)));
    palette
}

fn capsule(rect: Rect) -> Vec<Pos2> {
    let radius = rect.width().min(rect.height()) * 0.5;
    let mut path = Vec::with_capacity(32);
    let half_pi = std::f32::consts::FRAC_PI_2;
    let centers = [
        egui::pos2(rect.right() - radius, rect.top() + radius),
        egui::pos2(rect.right() - radius, rect.bottom() - radius),
        egui::pos2(rect.left() + radius, rect.bottom() - radius),
        egui::pos2(rect.left() + radius, rect.top() + radius),
    ];
    for (corner, center) in centers.into_iter().enumerate() {
        for sample in 0..=7 {
            let angle = (corner as f32 - 1.0 + sample as f32 / 7.0) * half_pi;
            path.push(center + egui::vec2(angle.cos(), angle.sin()) * radius);
        }
    }
    path
}

fn clipped_strip(points: &[Pos2], bound: f32, keep_above: bool) -> Vec<Pos2> {
    let mut out = Vec::new();
    let signed = |p: Pos2| (p.x - p.y - bound) * if keep_above { 1.0 } else { -1.0 };
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let before = signed(a);
        let after = signed(b);
        if before >= 0.0 {
            out.push(a);
        }
        if (before >= 0.0) != (after >= 0.0) {
            out.push(a + (b - a) * (before / (before - after)));
        }
    }
    out
}

fn fill_rect(track: Rect, fraction: f32) -> Option<Rect> {
    if !fraction.is_finite() || fraction <= 0.0 || track.width() <= 0.0 || track.height() <= 0.0 {
        return None;
    }
    Some(Rect::from_min_max(
        track.min,
        egui::pos2(
            track.left() + fraction.min(1.0) * track.width(),
            track.bottom(),
        ),
    ))
}

pub(super) fn paint(ui: &mut egui::Ui, fraction: f32, state: &str, transfer_running: bool) {
    let palette = appearance(ui);
    let finite = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    ui.label(format!("{state} · {:.0}%", finite * 100.0));
    let (track, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(620.0), 14.0),
        egui::Sense::hover(),
    );
    response.widget_info(|| {
        let mut info =
            egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, ui.is_enabled(), state);
        info.value = Some((f64::from(finite) * 100.0).round());
        info
    });
    let painter = ui.painter();
    if !track.is_positive() {
        return;
    }
    painter.rect(
        track,
        7.0,
        palette.track,
        Stroke::new(1.0_f32, palette.outline),
        StrokeKind::Inside,
    );
    let Some(fill) = fill_rect(track.shrink(2.0), finite) else {
        return;
    };
    let boundary = capsule(fill);
    let color = |p: Pos2| {
        let t = ((p.x - fill.left()) / fill.width()).clamp(0.0, 1.0);
        egui::lerp(
            egui::Rgba::from(palette.start)..=egui::Rgba::from(palette.end),
            t,
        )
        .into()
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(fill.center(), color(fill.center()));
    for &p in &boundary {
        mesh.colored_vertex(p, color(p));
    }
    for index in 0..boundary.len() {
        mesh.add_triangle(
            0,
            (index + 1) as u32,
            ((index + 1) % boundary.len() + 1) as u32,
        );
    }
    painter.add(Shape::mesh(mesh));
    if palette.stripes {
        let phase_id = response.id.with("stripe-phase");
        let phase = if palette.animate && transfer_running {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            let value = ui.input(|input| (input.time * 22.0).rem_euclid(10.0)) as f32;
            ui.ctx().data_mut(|data| data.insert_temp(phase_id, value));
            value
        } else if palette.animate {
            ui.ctx()
                .data(|data| data.get_temp::<f32>(phase_id))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let lower = fill.left() - fill.bottom();
        let upper = fill.right() - fill.top();
        let mut offset = lower.div_euclid(10.0) * 10.0 - 10.0 + phase;
        while offset < upper {
            let strip = clipped_strip(&clipped_strip(&boundary, offset, true), offset + 4.0, false);
            if strip.len() >= 3 {
                painter.add(Shape::convex_polygon(
                    strip,
                    Color32::from_white_alpha(42),
                    Stroke::NONE,
                ));
            }
            offset += 10.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_stripes_keep_the_exact_progress_boundary() {
        let track = Rect::from_min_size(egui::pos2(18.0, 20.0), egui::vec2(160.0, 14.0));
        assert!(fill_rect(track, f32::NAN).is_none());
        assert!(fill_rect(track, -0.5).is_none());
        assert_eq!(fill_rect(track, 2.0), Some(track));
        for fraction in [0.001, 0.25, 0.5, 1.0] {
            let fill = fill_rect(track, fraction).unwrap();
            assert!((fill.right() - (track.left() + fraction * track.width())).abs() < 0.001);
            let points = capsule(fill);
            for offset in -30..225 {
                let b = offset as f32;
                let stripe = clipped_strip(&clipped_strip(&points, b, true), b + 4.0, false);
                for p in stripe {
                    assert!(fill.expand(0.001).contains(p));
                    assert!(p.x - p.y >= b - 0.001 && p.x - p.y <= b + 4.001);
                }
            }
        }
    }
}
