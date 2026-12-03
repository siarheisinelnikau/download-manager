//! A finite file assembly and handoff, painted in the app's client surface.
use egui::{
    Align2, Color32, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    Vec2, pos2, vec2,
};
use std::time::{Duration, Instant};

const DURATION: Duration = Duration::from_millis(1930);
const FRAME_INTERVAL: Duration = Duration::from_millis(32);
const HANDOFF: f32 = 0.72;
const ART: &[u8] = include_bytes!("assets/download-assembly.png");
const ATLAS: Vec2 = vec2(578., 390.);
const SLICES: [(Pos2, Vec2); 3] = [
    (pos2(2., 2.), vec2(286., 126.)),
    (pos2(2., 132.), vec2(286., 126.)),
    (pos2(2., 262.), vec2(286., 126.)),
];
const FILE: (Pos2, Vec2) = (pos2(292., 2.), vec2(284., 352.));

#[derive(Clone, Copy)]
struct Colors {
    background: Color32,
    glow: Color32,
    ink: Color32,
    quiet: Color32,
    trail: Color32,
}

impl Colors {
    fn from_context(ctx: &egui::Context) -> Self {
        let palette = crate::theme::palette(ctx);
        if ctx.style().visuals.dark_mode {
            Self {
                background: Color32::from_rgb(10, 17, 36),
                glow: Color32::from_rgb(27, 55, 111),
                ink: Color32::from_rgb(232, 241, 255),
                quiet: Color32::from_rgb(161, 188, 233),
                trail: Color32::from_rgb(161, 188, 233),
            }
        } else {
            Self {
                background: palette.background,
                glow: palette.selection,
                ink: palette.ink,
                quiet: palette.muted,
                trail: palette.accent,
            }
        }
    }
}

pub(super) struct Splash {
    started: Option<Instant>,
    animated: bool,
}

impl Splash {
    pub(super) fn new(animated: bool) -> Self {
        Self {
            started: None,
            animated,
        }
    }

    pub(super) fn presented(&mut self, now: Instant) {
        self.started.get_or_insert(now);
    }

    pub(super) fn frame(&self, now: Instant) -> Option<(Scene, Duration)> {
        if !self.animated {
            return self
                .started
                .is_none()
                .then_some((Scene::STILL, Duration::ZERO));
        }
        let elapsed = self
            .started
            .map_or(Duration::ZERO, |start| now.saturating_duration_since(start));
        let remaining = DURATION.checked_sub(elapsed)?;
        (!remaining.is_zero()).then_some((
            Scene {
                progress: elapsed.as_secs_f32() / DURATION.as_secs_f32(),
                still: false,
            },
            remaining.min(FRAME_INTERVAL),
        ))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Scene {
    progress: f32,
    still: bool,
}

impl Scene {
    const STILL: Self = Self {
        progress: 0.68,
        still: true,
    };

    pub(super) fn capture(view: &str) -> Option<Self> {
        let progress = match view {
            "splash" | "splash-opening" => 0.,
            "splash-transfer" => 0.30,
            "splash-reveal" => 0.68,
            "splash-handoff" => 0.86,
            "splash-still" => return Some(Self::STILL),
            _ => return None,
        };
        Some(Self {
            progress,
            still: false,
        })
    }

    pub(super) fn shows_app(self) -> bool {
        self.progress >= HANDOFF
    }
}

pub(super) fn dismisses(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key {
            pressed: true,
            repeat: false,
            ..
        } | egui::Event::PointerButton { pressed: true, .. }
            | egui::Event::Touch {
                phase: egui::TouchPhase::Start,
                ..
            }
    )
}

pub(super) fn consumes(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::PointerButton { .. }
            | egui::Event::Touch { .. }
            | egui::Event::Key {
                key: egui::Key::Escape | egui::Key::Enter | egui::Key::Space,
                ..
            }
            | egui::Event::Text(_)
    )
}

pub(super) fn decode_art() -> Result<egui::ColorImage, png::DecodingError> {
    let decoder = png::Decoder::new(std::io::Cursor::new(ART));
    let mut reader = decoder.read_info()?;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .expect("embedded artwork dimensions")
    ];
    let frame = reader.next_frame(&mut bytes)?;
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [frame.width as usize, frame.height as usize],
        &bytes[..frame.buffer_size()],
    ))
}

pub(super) fn artwork(ctx: &egui::Context, image: egui::ColorImage) -> TextureHandle {
    ctx.load_texture("download-assembly", image, egui::TextureOptions::LINEAR)
}

pub(super) fn paint(
    ctx: &egui::Context,
    art: Option<&TextureHandle>,
    labels: (&str, &str),
    destination: Option<Rect>,
    scene: Scene,
) {
    let rect = ctx.content_rect();
    let colors = Colors::from_context(ctx);
    let t = scene.progress;
    let compact = rect.width() < 580.;
    let at = |x, y| rect.min + rect.size() * vec2(x, y);
    let center = if compact {
        at(0.54, 0.58)
    } else {
        at(0.69, 0.49)
    };
    let width = if compact {
        (rect.height() * 0.41).min(rect.width() * 0.33)
    } else {
        (rect.height() * 0.37).min(rect.width() * 0.29)
    };
    let cover = 1. - smooth(segment(t, HANDOFF, 0.91));
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("download-splash"),
        ))
        .with_clip_rect(rect);
    if cover > 0. {
        backdrop(&painter, rect, center, colors, cover);
        captions(
            &painter,
            rect,
            compact,
            labels,
            colors,
            1. - smooth(segment(t, HANDOFF - 0.02, 0.83)),
        );
    }

    let Some(art) = art else { return };
    let seal = smooth(segment(t, 0.53, 0.65));
    if seal < 1. {
        let paths = if compact {
            [
                [at(-0.02, 0.53), at(0.06, 0.12), at(0.66, 0.19)],
                [at(0.09, 0.81), at(0.14, 0.33), at(0.38, 0.52)],
                [at(0.94, 0.93), at(1.02, 0.66), at(0.80, 0.79)],
            ]
        } else {
            [
                [at(0.34, 0.15), at(0.58, 0.02), at(0.77, 0.17)],
                [at(-0.02, 0.72), at(0.20, 0.87), at(0.50, 0.51)],
                [at(0.92, 0.88), at(0.96, 0.67), at(0.79, 0.72)],
            ]
        };
        for index in [2, 1, 0] {
            let path = paths[index];
            let finish = center + vec2(0., (index as f32 - 1.) * width * 0.398);
            let q = segment(t, [-0.13, -0.035, -0.06][index], [0.52, 0.54, 0.56][index]);
            let angle = [-0.62, 0.52, -0.84][index] * (1. - smooth(q));
            let head = cubic(path, finish, q);
            let slice_width = width * egui::lerp(0.55..=1., smooth(q));
            ribbon(
                &painter,
                path,
                finish,
                q,
                (1. - seal) * cover,
                width,
                colors.trail,
            );
            sprite(
                &painter,
                art,
                SLICES[index],
                Rect::from_center_size(head, vec2(slice_width, width * 0.42)),
                angle,
                1. - seal,
            );
        }
    }

    if seal > 0. {
        let lift = smooth(segment(t, 0.58, 0.72));
        let fly = smooth(segment(t, HANDOFF, 0.966));
        let origin = center + vec2(width * 0.015, -width * 0.09 * lift);
        let target = destination.map_or_else(|| at(0.16, 0.28), |rect| rect.center());
        let target_width = destination.map_or(18., |rect| rect.width() * 0.46);
        let path = [
            origin,
            origin + vec2(rect.width() * 0.09, -rect.height() * 0.14),
            target + vec2(rect.width() * 0.24, rect.height() * 0.18),
        ];
        let head = cubic(path, target, fly);
        let size = egui::lerp((width * (1. + 0.13 * lift))..=target_width, fly);
        let opacity = seal * (1. - smooth(segment(t, 0.943, 0.998)));
        if !scene.still && (0.53..0.76).contains(&t) {
            let pulse = segment(t, 0.53, 0.76);
            for (lag, strength) in [(0., 0.44), (0.18, 0.20)] {
                let p = segment(pulse, lag, 1.);
                let radius = width * (0.56 + p * 0.50);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(1.6_f32, colors.trail.gamma_multiply(strength * (1. - p))),
                );
            }
        }
        if fly > 0. && opacity > 0. {
            ribbon(
                &painter,
                path,
                target,
                fly,
                opacity * 0.64,
                size,
                colors.trail,
            );
        }
        sprite(
            &painter,
            art,
            FILE,
            Rect::from_center_size(head, vec2(size, size * 1.24)),
            -0.12 * lift * (1. - fly),
            opacity,
        );
        if let Some(target) = destination.filter(|_| opacity > 0.) {
            let echo = segment(t, 0.91, 1.);
            painter.rect_stroke(
                target.expand(6. * echo),
                9.,
                Stroke::new(
                    1.5_f32,
                    colors.trail.gamma_multiply(0.8 * echo * (1. - echo)),
                ),
                egui::StrokeKind::Outside,
            );
        }
    }
}

fn backdrop(painter: &Painter, rect: Rect, center: Pos2, colors: Colors, opacity: f32) {
    let mut mesh = Mesh::default();
    let positions = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        center,
    ];
    for (index, point) in positions.into_iter().enumerate() {
        let color = if index == 4 {
            colors.glow
        } else {
            colors.background
        };
        mesh.colored_vertex(point, color.gamma_multiply(opacity));
    }
    mesh.indices.extend([0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4]);
    painter.add(Shape::mesh(mesh));

    // Sparse registration marks keep the eye on the moving, solid pieces.
    for index in 0..15 {
        let x = rect.left() + rect.width() * (0.08 + index as f32 * 0.06);
        for y in [rect.top() + 16., rect.bottom() - 16.] {
            painter.circle_filled(pos2(x, y), 1.1, colors.trail.gamma_multiply(0.19 * opacity));
        }
    }
}

fn captions(
    painter: &Painter,
    rect: Rect,
    compact: bool,
    labels: (&str, &str),
    colors: Colors,
    cover: f32,
) {
    let x = rect.left() + if compact { 22. } else { rect.width() * 0.078 };
    let y = if compact {
        rect.top() + 23.
    } else {
        rect.top() + rect.height() * 0.395
    };
    let font = |size| FontId::new(size, FontFamily::Name("semibold".into()));
    painter.text(
        pos2(x, y),
        Align2::LEFT_TOP,
        "DownloadManager",
        font(if compact { 12. } else { 15. }),
        colors.quiet.gamma_multiply(cover),
    );
    painter.text(
        pos2(x, y + if compact { 17. } else { 25. }),
        Align2::LEFT_TOP,
        labels.0,
        font(if compact { 26. } else { 43. }),
        colors.ink.gamma_multiply(cover),
    );
    painter.text(
        pos2(x, rect.bottom() - if compact { 21. } else { 35. }),
        Align2::LEFT_BOTTOM,
        labels.1,
        FontId::proportional(if compact { 11. } else { 13. }),
        colors.quiet.gamma_multiply(cover),
    );
}

fn sprite(
    painter: &Painter,
    art: &TextureHandle,
    (texel, tex_size): (Pos2, Vec2),
    quad: Rect,
    angle: f32,
    opacity: f32,
) {
    if opacity <= 0. {
        return;
    }
    let uv = |p: Pos2| pos2(p.x / ATLAS.x, p.y / ATLAS.y);
    let (sin, cos) = angle.sin_cos();
    let center = quad.center();
    let tint = Color32::WHITE.gamma_multiply(opacity);
    let mut mesh = Mesh::with_texture(art.id());
    for (point, texture) in [
        (quad.left_top(), texel),
        (quad.right_top(), texel + vec2(tex_size.x, 0.)),
        (quad.right_bottom(), texel + tex_size),
        (quad.left_bottom(), texel + vec2(0., tex_size.y)),
    ] {
        let v = point - center;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos),
            uv: uv(texture),
            color: tint,
        });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

fn ribbon(
    painter: &Painter,
    path: [Pos2; 3],
    end: Pos2,
    head: f32,
    opacity: f32,
    width: f32,
    color: Color32,
) {
    for lead in [-0.20, -0.09, 0.04] {
        let tail = (head + lead - 0.31).max(0.);
        let tip = (head + lead).clamp(0., 1.);
        if tip <= tail {
            continue;
        }
        let mut points = Vec::with_capacity(11);
        for index in 0..=10 {
            let u = egui::lerp(tail..=tip, index as f32 / 10.);
            points.push(cubic(path, end, u) + vec2(0., lead * width * (1. - u)));
        }
        painter.add(Shape::line(
            points,
            Stroke::new(
                (width * 0.012).clamp(1.0, 3.2),
                color.gamma_multiply(opacity * 0.32),
            ),
        ));
    }
}

fn cubic([a, b, c]: [Pos2; 3], d: Pos2, t: f32) -> Pos2 {
    let ab = a.lerp(b, t);
    let bc = b.lerp(c, t);
    let cd = c.lerp(d, t);
    ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
}

fn segment(t: f32, start: f32, end: f32) -> f32 {
    ((t - start) / (end - start)).clamp(0., 1.)
}

fn smooth(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_atlas_has_transparent_gutters_and_opaque_sprites() {
        let image = decode_art().unwrap();
        assert_eq!(image.size, [ATLAS.x as usize, ATLAS.y as usize]);
        assert_eq!(image.pixels[0], Color32::TRANSPARENT);
        for (start, size) in SLICES.into_iter().chain([FILE]) {
            let center = start + size * 0.5;
            assert!(image.pixels[center.y as usize * image.size[0] + center.x as usize].a() >= 250);
        }
    }

    #[test]
    fn animation_clock_starts_after_the_first_successful_present() {
        let mut splash = Splash::new(true);
        let now = Instant::now();
        assert_eq!(splash.frame(now).unwrap().0.progress, 0.);
        let presented = now + Duration::from_secs(3);
        assert_eq!(splash.frame(presented).unwrap().0.progress, 0.);
        splash.presented(presented);
        splash.presented(presented + Duration::from_millis(10));
        assert!(splash.frame(presented + DURATION / 2).unwrap().0.progress > 0.49);
        assert!(splash.frame(presented + DURATION).is_none());
    }

    #[test]
    fn reduced_motion_paints_one_still() {
        let mut splash = Splash::new(false);
        let now = Instant::now();
        assert!(splash.frame(now).unwrap().0.still);
        splash.presented(now);
        assert!(splash.frame(now).is_none());
    }
}
