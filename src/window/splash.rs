//! The bounded brand sequence for a visible opening.
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, TextureHandle, pos2, vec2,
};
use std::time::{Duration, Instant};

const DURATION: Duration = Duration::from_millis(1300);
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
const HANDOFF: f32 = 0.79;
const INK: Color32 = Color32::from_rgb(7, 13, 30);
const WHITE: Color32 = Color32::from_rgb(240, 246, 255);
const BLUE: Color32 = Color32::from_rgb(137, 180, 255);
const OUTLINE: Color32 = Color32::from_rgb(71, 108, 174);
const ART: &[u8] = include_bytes!("assets/data-lanes.png");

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

    pub(super) fn frame(&mut self, now: Instant) -> Option<(Scene, Duration)> {
        let start = match self.started {
            Some(_) if !self.animated => return None,
            Some(start) => start,
            None => {
                self.started = Some(now);
                if !self.animated {
                    return Some((Scene::STILL, Duration::ZERO));
                }
                now
            }
        };
        let remaining = DURATION.checked_sub(now.duration_since(start))?;
        if remaining.is_zero() {
            return None;
        }
        let progress = 1. - remaining.as_secs_f32() / DURATION.as_secs_f32();
        Some((
            Scene {
                progress,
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
        progress: 0.75,
        still: true,
    };

    pub(super) fn capture(view: &str) -> Option<Self> {
        let progress = match view {
            "splash" | "splash-opening" => 0.,
            "splash-transfer" => 0.39,
            "splash-reveal" => 0.71,
            "splash-handoff" => 0.91,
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

pub(super) fn artwork(ctx: &egui::Context) -> Option<TextureHandle> {
    let image = decode_art().ok()?;
    Some(ctx.load_texture("splash-data-lanes", image, egui::TextureOptions::LINEAR))
}

fn decode_art() -> Result<egui::ColorImage, png::DecodingError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(ART));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .expect("embedded artwork dimensions")
    ];
    let frame = reader.next_frame(&mut bytes)?;
    let size = [frame.width as usize, frame.height as usize];
    let pixels = &bytes[..frame.buffer_size()];
    let image = match frame.color_type {
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        _ => unreachable!("embedded splash is RGB"),
    };
    Ok(image)
}

pub(super) fn paint(
    ctx: &egui::Context,
    art: Option<&TextureHandle>,
    mark: &TextureHandle,
    hint: &str,
    scene: Scene,
) {
    let rect = ctx.content_rect();
    let progress = scene.progress;
    let narrow = rect.width() < 560.;
    let cover = ease(segment(progress, HANDOFF, 1.));
    let cut = rect.left() + rect.width() * cover;
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("brand-splash"),
        ))
        .with_clip_rect(Rect::from_min_max(pos2(cut, rect.top()), rect.max));
    backdrop(&painter, rect, art, progress);
    let left = rect.left() + (rect.width() * 0.085).clamp(23., 110.);
    let title_y = rect.top() + rect.height() * if narrow { 0.105 } else { 0.355 };
    let mark_side = if narrow { 33. } else { 43. };
    let title_size = (rect.width() * if narrow { 0.075 } else { 0.044 }).clamp(25., 46.);
    let mark_rect = Rect::from_min_size(pos2(left, title_y), vec2(mark_side, mark_side));
    painter.image(mark.id(), mark_rect, unit_rect(), WHITE);
    painter.text(
        pos2(left, mark_rect.bottom() + 15.),
        Align2::LEFT_TOP,
        "DownloadManager",
        FontId::new(title_size, FontFamily::Name("semibold".into())),
        WHITE,
    );

    let vertical = if !narrow {
        0.52
    } else if rect.height() < 320. {
        0.68
    } else {
        0.61
    };
    let center = pos2(
        rect.left() + rect.width() * if narrow { 0.66 } else { 0.75 },
        rect.top() + rect.height() * vertical,
    );
    let scale = (rect.height() / 610.)
        .min(rect.width() / 660.)
        .clamp(0.42, 1.28);
    let opening = ease(segment(progress, 0., 0.25));
    let delivery = ease(segment(progress, 0.46, 0.68));
    let settle = ease(segment(progress, 0.68, HANDOFF));
    let card_center = center + vec2(15. * scale * (1. - opening), 5. * scale * (1. - settle));
    let packet_start = rect.left() + rect.width() * if narrow { 0.135 } else { 0.51 };
    packets(&painter, packet_start, card_center, scale, progress);
    destination(&painter, card_center, scale, progress, delivery, settle);
    if !scene.still {
        painter.text(
            pos2(left, rect.bottom() - if narrow { 26. } else { 36. }),
            Align2::LEFT_BOTTOM,
            hint,
            FontId::proportional(if narrow { 12. } else { 14. }),
            Color32::from_rgb(183, 199, 224),
        );
    }
    if scene.shows_app() {
        painter.line_segment(
            [pos2(cut + 0.5, rect.top()), pos2(cut + 0.5, rect.bottom())],
            Stroke::new(1.0_f32, BLUE.gamma_multiply(0.45 * (1. - cover))),
        );
    }
}

fn backdrop(painter: &Painter, rect: Rect, art: Option<&TextureHandle>, progress: f32) {
    let Some(art) = art else {
        painter.rect_filled(rect, 0, INK);
        return;
    };
    let [width, height] = art.size();
    let art_ratio = width as f32 / height as f32;
    let view_ratio = rect.width() / rect.height().max(1.);
    let fit = vec2(
        (view_ratio / art_ratio).min(1.),
        (art_ratio / view_ratio).min(1.),
    );
    // Reserve room on every edge for a slow camera move during the transfer.
    let x = 0.50 + 0.025 * ease(segment(progress, 0., 0.7));
    let crop = Rect::from_center_size(pos2(x, 0.5), 0.93 * fit);
    let light = egui::lerp(187. ..=255., ease(segment(progress, 0.10, 0.60))) as u8;
    painter.image(art.id(), rect, crop, Color32::from_gray(light));
}

fn packets(painter: &Painter, start: f32, target: Pos2, scale: f32, progress: f32) {
    for lane in 0..3 {
        let offset = lane as f32 * 0.065;
        let y = target.y + (lane as f32 - 1.) * 28. * scale;
        let end = target.x - 71. * scale;
        let rail = OUTLINE.gamma_multiply(0.60);
        let start_point = pos2(start, y);
        let end_point = pos2(end, y);
        painter.line_segment([start_point, end_point], Stroke::new(1.0_f32, rail));
        let flight = segment(progress, offset, 0.53 + offset);
        let head = egui::lerp(start..=end, ease(flight));
        let glow = 1. - ease(segment(flight, 0.81, 1.));
        let tail = (head - 66. * scale).max(start);
        if glow > 0. {
            painter.line_segment(
                [pos2(tail, y), pos2(head, y)],
                Stroke::new(7. * scale, BLUE.gamma_multiply(glow * 0.18)),
            );
            painter.line_segment(
                [pos2(tail, y), pos2(head, y)],
                Stroke::new(2. * scale, BLUE.gamma_multiply(glow * 0.9)),
            );
            painter.circle_filled(pos2(head, y), 3.2 * scale, WHITE.gamma_multiply(glow));
        }
    }
}

fn destination(
    painter: &Painter,
    center: Pos2,
    scale: f32,
    progress: f32,
    delivery: f32,
    settle: f32,
) {
    let at = |x, y| center + vec2(x, y) * scale;
    let fill = Color32::from_rgb(12, 24, 53);
    let border = if delivery >= 1. { BLUE } else { OUTLINE };
    let card = Rect::from_min_max(at(-74., -94.), at(74., 94.));
    let halo = card.expand((5. + 13. * settle) * scale);
    painter.rect_stroke(
        halo,
        CornerRadius::same(18),
        Stroke::new(
            1.0_f32,
            BLUE.gamma_multiply(delivery * (0.32 - 0.23 * settle)),
        ),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        card.translate(vec2(0., 8.) * scale),
        15,
        Color32::from_black_alpha(65),
    );
    painter.rect_filled(card, 15, fill);
    painter.rect_stroke(card, 15, Stroke::new(1.25_f32, border), StrokeKind::Inside);

    let file = [
        at(-36., -63.),
        at(12., -63.),
        at(36., -40.),
        at(36., 43.),
        at(-36., 43.),
    ];
    painter.add(Shape::convex_polygon(
        file.to_vec(),
        Color32::from_rgb(22, 42, 84),
        Stroke::new(1.5 * scale, border),
    ));
    painter.add(Shape::line(
        vec![at(12., -63.), at(12., -40.), at(36., -40.)],
        Stroke::new(1.25 * scale, border),
    ));
    if delivery < 1. {
        let drop = 11. * ease(segment(progress, 0.14, 0.49));
        let ink = BLUE.gamma_multiply(0.94 * (1. - delivery));
        let arrow = Stroke::new(2.8 * scale, ink);
        painter.line_segment([at(0., -33. + drop), at(0., -5. + drop)], arrow);
        painter.add(Shape::line(
            vec![
                at(-10., -15. + drop),
                at(0., -5. + drop),
                at(10., -15. + drop),
            ],
            arrow,
        ));
        painter.line_segment([at(-15., 22.), at(15., 22.)], arrow);
    }
    let first = at(-16., -1.);
    let corner = at(-5., 10.);
    let end = at(17., -13.);
    if delivery > 0. {
        let check = Stroke::new(3.2 * scale, WHITE);
        painter.line_segment([first, first.lerp(corner, (delivery * 2.5).min(1.))], check);
        if delivery > 0.4 {
            painter.line_segment([corner, corner.lerp(end, (delivery - 0.4) / 0.6)], check);
        }
    }

    let track = Rect::from_min_max(at(-48., 66.), at(48., 71.));
    painter.rect_filled(track, 2, Color32::from_rgb(37, 59, 107));
    if delivery > 0. {
        painter.rect_filled(
            Rect::from_min_max(
                track.min,
                pos2(
                    egui::lerp(track.left()..=track.right(), delivery),
                    track.bottom(),
                ),
            ),
            2,
            BLUE,
        );
    }
}

fn unit_rect() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
}

fn segment(t: f32, start: f32, end: f32) -> f32 {
    ((t - start) / (end - start)).clamp(0., 1.)
}

fn ease(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_art_is_decoded_by_the_runtime_path() {
        let image = decode_art().expect("valid embedded splash artwork");
        assert_eq!(image.size, [840, 560]);
        assert!(image.pixels.iter().any(|pixel| pixel.b() > 150));
    }

    #[test]
    fn motion_spans_opening_reveal_and_handoff_then_stops() {
        let now = Instant::now();
        let mut splash = Splash::new(true);
        assert!(
            splash
                .frame(now)
                .is_some_and(|(scene, _)| scene.progress == 0.)
        );
        assert!(
            splash
                .frame(now + DURATION / 2)
                .is_some_and(|(scene, _)| !scene.shows_app())
        );
        assert!(
            splash
                .frame(now + DURATION * 9 / 10)
                .is_some_and(|(scene, _)| scene.shows_app())
        );
        assert!(splash.frame(now + DURATION).is_none());
    }

    #[test]
    fn reduced_motion_uses_one_composed_frame() {
        let now = Instant::now();
        let mut splash = Splash::new(false);
        assert!(
            splash
                .frame(now)
                .is_some_and(|(scene, delay)| scene == Scene::STILL && delay.is_zero())
        );
        assert!(splash.frame(now).is_none());
    }

    #[test]
    fn tab_dismisses_and_reaches_navigation_while_escape_is_consumed() {
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(dismisses(&key(egui::Key::Tab)));
        assert!(!consumes(&key(egui::Key::Tab)));
        assert!(dismisses(&key(egui::Key::Escape)));
        assert!(consumes(&key(egui::Key::Escape)));
    }
}
