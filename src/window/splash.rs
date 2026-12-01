//! A finite opening transition rendered over the real, already interactive view.
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_millis(180);
const FRAME_INTERVAL: Duration = Duration::from_millis(33);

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

    pub(super) fn frame(&mut self, now: Instant) -> Option<(f32, Duration)> {
        match self.started {
            None => {
                self.started = Some(now);
                let next = if self.animated {
                    FRAME_INTERVAL
                } else {
                    Duration::ZERO
                };
                Some((1., next))
            }
            Some(started) if self.animated => {
                let elapsed = now.duration_since(started);
                let remaining = FADE.checked_sub(elapsed).filter(|time| !time.is_zero())?;
                Some((
                    remaining.as_secs_f32() / FADE.as_secs_f32(),
                    remaining.min(FRAME_INTERVAL),
                ))
            }
            Some(_) => None,
        }
    }
}

pub(super) fn paint(ctx: &egui::Context, icon: &egui::TextureHandle, compact: bool, opacity: f32) {
    let colors = crate::theme::palette(ctx);
    let rect = ctx.content_rect();
    let center = rect.center();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("brand-splash"),
    ));
    painter.rect_filled(rect, 0., colors.background.gamma_multiply(opacity));

    let side = if compact { 50. } else { 72. };
    let icon_center = center - egui::vec2(0., 18.);
    painter.image(
        icon.id(),
        egui::Rect::from_center_size(icon_center, egui::Vec2::splat(side)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        egui::Color32::WHITE.gamma_multiply(opacity),
    );
    painter.text(
        icon_center + egui::vec2(0., side * 0.5 + 21.),
        egui::Align2::CENTER_CENTER,
        "DownloadManager",
        egui::FontId::proportional(if compact { 19. } else { 26. }),
        colors.ink.gamma_multiply(opacity),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_paints_one_frame_and_immediately_yields_to_the_view() {
        let now = Instant::now();
        let mut splash = Splash::new(false);
        assert_eq!(splash.frame(now), Some((1., Duration::ZERO)));
        assert_eq!(splash.frame(now), None);
    }

    #[test]
    fn fade_cannot_keep_the_renderer_awake_past_its_endpoint() {
        let now = Instant::now();
        let mut splash = Splash::new(true);
        assert_eq!(splash.frame(now), Some((1., FRAME_INTERVAL)));
        assert_eq!(splash.frame(now + FADE / 2), Some((0.5, FRAME_INTERVAL)));
        assert_eq!(splash.frame(now + FADE), None);
        assert_eq!(splash.frame(now + FADE + Duration::from_millis(1)), None);
    }
}
