//! The opening of DownloadManager: a steel download badge filled by parallel segments.
//!
//! A steel ring draws itself while a steel arrow drops into a steel tray inside it and lands with
//! a back-overshoot bounce. Four accent segments, the parallel connections of one download, grow
//! around the ring at their own speeds, and the segmented bar under the name fills the same way,
//! its buffer running ahead and a spark at each head. When the last connection finishes, the
//! segments merge into one ring, the arrow folds into a check mark, the steel charges with the
//! accent and two rings leave the badge. After a still hold the badge flies toward the viewer while
//! an iris opens from its centre onto the queue, which steps forward into place. Input runs that
//! ending at once. Everything is drawn as vertex-coloured meshes, crisp at any display scale.
use egui::{
    Color32, FontFamily, FontId, Id, LayerId, Mesh, Order, Painter, Pos2, Rect, Shape, Vec2,
    emath::TSTransform,
    pos2,
    text::{Galley, LayoutJob, TextFormat, TextWrapping},
    vec2,
};
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
    time::{Duration, Instant},
};

// The timeline in milliseconds.
const REVEAL: (f32, f32) = (60., 380.);
const RING: (f32, f32) = (80., 440.);
const DROP: (f32, f32) = (190., 600.);
const TITLE: (f32, f32) = (260., 520.);
const TRACK: (f32, f32) = (380., 560.);
/// Each connection fetches its quarter of the file at its own pace.
const SEGMENTS: [(f32, f32); 4] = [(430., 700.), (450., 790.), (420., 640.), (460., 745.)];
/// The finished segments close their gaps into one ring.
const MERGE: (f32, f32) = (790., 870.);
const CHECK: (f32, f32) = (800., 960.);
const CHARGE: [f32; 4] = [800., 910., 990., 1170.];
const PULSES: [(f32, f32); 2] = [(810., 1.), (930., 0.7)];
const PULSE_LENGTH: f32 = 420.;
const GLINT: (f32, f32) = (380., 1080.);
const CAPTION: (f32, f32) = (500., 760.);
const TEXT_GONE: (f32, f32) = (1210., 1380.);
const EXIT: (f32, f32) = (1320., 1640.);
const OPEN_START: f32 = 1380.;
const END: f32 = 1720.;
/// Input runs the ending over this time.
const DISMISS: f32 = 340.;
/// The settled badge, painted once when system animations are off.
const STILL: f32 = 1180.;
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

// The badge in its own units: a square of 100, the ring around `CENTER`.
const CENTER: Pos2 = pos2(50., 47.);
const RADIUS: f32 = 38.;
/// Half widths of the steel ring, of the channel the segments fill and of the arrow and tray.
const RIM: f32 = 4.4;
const GROOVE: f32 = 2.8;
const STEEL: f32 = 3.2;
/// Degrees between two segments until they merge.
const GAP: f32 = 10.;
const DROP_HEIGHT: f32 = 40.;
const SHAFT: [Pos2; 2] = [pos2(50., 24.), pos2(50., 55.)];
const CHEVRON: [Pos2; 3] = [pos2(38., 45.), pos2(50., 57.), pos2(62., 45.)];
const TICK: [Pos2; 3] = [pos2(36., 46.), pos2(45.5, 55.5), pos2(65., 35.)];
const TRAY: Rect = Rect::from_min_max(pos2(31., 57.), pos2(69., 69.));
const TRAY_CORNER: f32 = 4.5;
/// The thickness of the steel, as an offset of its darker underside.
const DEPTH: Vec2 = vec2(0.8, 1.3);
/// Segment length of the meshes, in badge units.
const STEP: f32 = 2.2;
const BEVEL: [(f32, f32); 5] = [
    (0., 1.),
    (0.38, 0.80),
    (0.57, 0.30),
    (0.72, 0.97),
    (1., 0.56),
];
const UNDERSIDE: [(f32, f32); 3] = [(0., 0.95), (0.5, 0.), (1., 0.5)];
/// The glint is a soft diagonal stripe that sweeps along this axis.
const GLINT_AXIS: Vec2 = vec2(0.870, -0.493);
const GLINT_HALF: f32 = 16.;
const CHARGE_DEPTH: f32 = 0.82;
const FLIGHT: f32 = 0.32;
const CONTENT_DEPTH: f32 = 0.08;
/// The share of the iris that is clear; the rest is its soft edge.
const IRIS_CLEAR: f32 = 0.68;
const IRIS_SEGMENTS: usize = 96;
const MARK: f32 = 150.;
const TITLE_HEIGHT: f32 = 30.;
const CAPTION_HEIGHT: f32 = 18.;
const WARM: Tone = Tone::hex(0xe1c992);
/// The corner lights: shares of the accent and of a warm light by distance over their radius.
const COOL_LIGHT: [(f32, f32); 3] = [(0., 0.09), (0.5, 0.025), (1., 0.)];
const WARM_LIGHT: [(f32, f32); 2] = [(0., 0.035), (1., 0.)];
const WHITE: Tone = Tone::hex(0xffffff);
const BLACK: Tone = Tone::hex(0);

pub(super) struct Splash {
    started: Option<Instant>,
    dismissed: Option<Instant>,
    animated: bool,
}

impl Splash {
    pub(super) fn new(animated: bool) -> Self {
        Self {
            started: None,
            dismissed: None,
            animated,
        }
    }

    /// Starts the clock at the first successful present, so a slow first frame never eats into
    /// the opening.
    pub(super) fn presented(&mut self, now: Instant) {
        self.started.get_or_insert(now);
    }

    /// Runs the ending at once. Answers whether this input started it.
    pub(super) fn dismiss(&mut self, now: Instant) -> bool {
        let first = self.dismissed.is_none();
        self.dismissed.get_or_insert(now);
        first
    }

    /// The scene at `now` and the time until the next frame, or `None` once it has ended. The
    /// clock is the wall clock: a late paint skips frames rather than stretching the opening.
    pub(super) fn frame(&self, now: Instant) -> Option<(Scene, Duration)> {
        if !self.animated {
            return self
                .started
                .is_none()
                .then_some((Scene::STILL, Duration::ZERO));
        }
        let since = |at: Instant| now.saturating_duration_since(at).as_secs_f32() * 1000.;
        let millis = self.started.map_or(0., since);
        let dismissed = self.dismissed.map_or(0., |at| since(at) / DISMISS);
        let remaining = if self.dismissed.is_some() {
            (END - millis).min(DISMISS * (1. - dismissed))
        } else {
            END - millis
        };
        (remaining > 0.).then(|| {
            (
                Scene {
                    millis,
                    dismissed,
                    still: false,
                },
                FRAME_INTERVAL.min(Duration::from_secs_f32(remaining / 1000.)),
            )
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Scene {
    millis: f32,
    /// How far input has run the ending, 0..1.
    dismissed: f32,
    still: bool,
}

impl Scene {
    const STILL: Self = Self {
        millis: STILL,
        dismissed: 0.,
        still: true,
    };

    pub(super) fn capture(view: &str) -> Option<Self> {
        let millis = match view {
            "splash" | "splash-opening" => 300.,
            "splash-transfer" => 620.,
            "splash-reveal" => 880.,
            "splash-handoff" => 1520.,
            "splash-still" => return Some(Self::STILL),
            _ => return None,
        };
        Some(Self {
            millis,
            dismissed: 0.,
            still: false,
        })
    }

    /// How far the iris has opened onto the application, 0..1.
    fn open(self) -> f32 {
        if self.still {
            return 0.;
        }
        span(self.millis, OPEN_START, END).max(self.dismissed)
    }

    /// How far the badge has flown past the viewer, 0..1.
    fn leave(self) -> f32 {
        if self.still {
            return 0.;
        }
        span(self.millis, EXIT.0, EXIT.1).max(self.dismissed)
    }

    /// The application is painted only once the iris starts to open onto it.
    pub(super) fn shows_app(self) -> bool {
        self.open() > 0.
    }

    /// How strongly the corner lights shine, 0..1: in with the badge, out with the words.
    fn lights(self) -> f32 {
        if self.still {
            return 1.;
        }
        ease(self.millis, REVEAL.0, REVEAL.1)
            * (1. - ease(self.millis, TEXT_GONE.0, OPEN_START))
            * (1. - self.dismissed)
    }

    /// The scale of the application around the badge while it steps forward into place.
    fn content_scale(self) -> f32 {
        1. - CONTENT_DEPTH * (1. - DECELERATE.at(self.open()))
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

/// Paints `scene` over the window. Call it after the application has painted the same pass, so
/// the iris can step the application forward into place.
pub(super) fn paint(ctx: &egui::Context, caption: &str, scene: Scene) {
    let rect = ctx.content_rect();
    let layer = LayerId::new(Order::Tooltip, Id::new("download-splash"));
    let painter = ctx.layer_painter(layer).with_clip_rect(rect);
    let colors = Colors::new(&crate::theme::palette(ctx), ctx.style().visuals.dark_mode);
    let title = text(&painter, "DownloadManager", 24., true, rect.width() - 32.);
    let caption = text(&painter, caption, 14., false, rect.width() - 32.);
    let layout = Layout::new(rect, title.size().x.max(caption.size().x));
    if scene.shows_app() {
        step_forward(ctx, layer, layout.focus, scene.content_scale());
    }

    let t = scene.millis;
    let open = STANDARD.at(scene.open());
    let leave = scene.leave();
    let out = 1. - STANDARD.at(leave);
    let reveal = ease(t, REVEAL.0, REVEAL.1);
    // The backdrop and its corner lights are already in the frame buffer (`Backdrop`); only the
    // iris is drawn here, in the plain window colour once the lights have faded.
    let mut ink = Ink::new(ctx.pixels_per_point());
    iris(&mut ink, rect, layout.focus, colors.window, open);
    painter.extend(ink.finish());
    if out <= 0. {
        return;
    }

    let mut ink = Ink::new(ctx.pixels_per_point());
    let frame = Frame {
        t,
        out,
        reveal,
        charge: if scene.still { 0. } else { charge(t) },
        merge: ease(t, MERGE.0, MERGE.1),
        still: scene.still,
    };
    badge(&mut ink, &layout, &colors, frame);
    words(&mut ink, &layout, &colors, frame, (title, caption));
    // The badge leaves by flying past the viewer from its centre, faster as it goes.
    let flight = 1. + FLIGHT * ACCELERATE.at(leave);
    let transform = TSTransform::new(layout.focus.to_vec2() * (1. - flight), flight);
    painter.extend(ink.finish().into_iter().map(|mut shape| {
        shape.transform(transform);
        shape
    }));
}

/// The window colour with its quiet corner lights, rendered once per size and theme and copied
/// into the frame buffer under the scene. Blending window-sized gradients in the software
/// rasterizer every frame would cost more than the whole badge; this is also dithered, so the
/// faint lights never band.
pub(super) struct Backdrop {
    key: (usize, usize, u32, bool),
    window: u32,
    lit: Vec<u32>,
}

impl Backdrop {
    /// The backdrop for a frame buffer of `width` × `height` physical pixels, from `cache` when
    /// it matches.
    pub(super) fn prepare(
        cache: &mut Option<Self>,
        (width, height): (usize, usize),
        pixels_per_point: f32,
        dark: bool,
    ) -> &mut Self {
        let key = (width, height, pixels_per_point.to_bits(), dark);
        if cache.as_ref().is_some_and(|backdrop| backdrop.key != key) {
            *cache = None;
        }
        cache.get_or_insert_with(|| Self::new(key))
    }

    /// Fills `pixels`, 0x00RRGGBB, with the backdrop of `scene`.
    pub(super) fn paint(&self, pixels: &mut [u32], scene: Scene) {
        let lights = scene.lights();
        if lights <= 0. || self.lit.len() != pixels.len() {
            pixels.fill(self.window);
        } else if lights >= 1. {
            pixels.copy_from_slice(&self.lit);
        } else {
            let share = (lights * 256.) as i32;
            let window = self.window;
            for (pixel, &lit) in pixels.iter_mut().zip(&self.lit) {
                *pixel = [16, 8, 0].into_iter().fold(0, |mixed, shift| {
                    let from = ((window >> shift) & 255) as i32;
                    let to = ((lit >> shift) & 255) as i32;
                    mixed | (((from + (((to - from) * share) >> 8)) as u32) << shift)
                });
            }
        }
    }

    fn new(key: (usize, usize, u32, bool)) -> Self {
        let (width, height, scale, dark) = key;
        let scale = f32::from_bits(scale).max(0.5);
        let palette = crate::theme::Palette::for_theme(if dark {
            download_manager::model::Theme::Dark
        } else {
            download_manager::model::Theme::Light
        });
        let [window, accent] = [palette.background, palette.accent].map(Tone::from);
        let size = vec2(width as f32, height as f32) / scale;
        let edge = size.min_elem();
        let lights = [
            (size * vec2(0.94, 0.06), edge * 1.1, accent, &COOL_LIGHT[..]),
            (size * vec2(0.03, 0.98), edge * 0.85, WARM, &WARM_LIGHT[..]),
        ];
        // An ordered dither spreads the rounding of the faint gradients evenly.
        const BAYER: [f32; 16] = [
            0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.,
        ];
        let mut lit = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let at = pos2((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let mut color = window;
                for (center, radius, tint, stops) in &lights {
                    let share = ramp(stops, at.distance(center.to_pos2()) / radius);
                    color = color.mix(*tint, share);
                }
                let dither = (BAYER[(y % 4) * 4 + x % 4] + 0.5) / 16. - 0.5;
                lit.push(color.0[..3].iter().fold(0, |packed, channel| {
                    (packed << 8) | (channel + dither).round().clamp(0., 255.) as u32
                }));
            }
        }
        Self {
            key,
            window: pack(window),
            lit,
        }
    }
}

fn pack(tone: Tone) -> u32 {
    tone.0[..3]
        .iter()
        .fold(0, |packed, channel| (packed << 8) | channel.round() as u32)
}

/// Scales everything the application painted this pass around the badge's centre.
fn step_forward(ctx: &egui::Context, splash: LayerId, focus: Pos2, scale: f32) {
    if scale >= 1. {
        return;
    }
    let transform = TSTransform::new(focus.to_vec2() * (1. - scale), scale);
    let mut layers: Vec<_> = ctx.memory(|memory| memory.layer_ids().collect());
    if !layers.contains(&LayerId::background()) {
        layers.push(LayerId::background());
    }
    for layer in layers.into_iter().filter(|layer| *layer != splash) {
        ctx.transform_layer_shapes(layer, transform);
    }
}

/// Once the iris opens, the backdrop around a soft round opening at `focus` over the application.
fn iris(ink: &mut Ink, rect: Rect, focus: Pos2, window: Tone, open: f32) {
    if open <= 0. || open >= 1. {
        return;
    }
    let reach = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ]
    .into_iter()
    .map(|corner| corner.distance(focus))
    .fold(0., f32::max);
    let radius = (reach * open / IRIS_CLEAR).max(1.);
    // The outer ring has straight edges and must still cover the corners.
    let far = ((reach + 2.) / (PI / IRIS_SEGMENTS as f32).cos()).max(radius + 1.);
    ink.rings_with(
        focus,
        Vec2::splat(1.),
        &[
            (radius * IRIS_CLEAR, window.alpha(0.)),
            (radius, window),
            (far, window),
        ],
        IRIS_SEGMENTS,
    );
}

/// Where the parts of the scene sit in the window, in points.
struct Layout {
    /// The height of the badge's square.
    mark: f32,
    /// The centre of the ring, where the iris opens.
    focus: Pos2,
    title_top: f32,
    bar_y: f32,
    bar_width: f32,
    caption_top: f32,
}

impl Layout {
    fn new(rect: Rect, text_width: f32) -> Self {
        let mark = MARK.min(rect.height() * 0.38).min(rect.width() * 0.4);
        let block = mark + 16. + TITLE_HEIGHT + 12. + 4. + 12. + CAPTION_HEIGHT;
        let top = rect.top() + ((rect.height() - block) * 0.5).max(0.);
        let title_top = top + mark + 16.;
        let bar_y = title_top + TITLE_HEIGHT + 14.;
        Self {
            mark,
            focus: pos2(rect.center().x, top + CENTER.y * mark / 100.),
            title_top,
            bar_y,
            bar_width: text_width.max(220.).min(rect.width() - 32.),
            caption_top: bar_y + 14.,
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    t: f32,
    /// 1 until the badge leaves, then fading to 0.
    out: f32,
    reveal: f32,
    charge: f32,
    merge: f32,
    still: bool,
}

/// The badge, its halo, its pulses and its shadow.
fn badge(ink: &mut Ink, layout: &Layout, colors: &Colors, f: Frame) {
    let t = f.t;
    let opacity = f.reveal * f.out;
    let mark = layout.mark;
    let focus = layout.focus;
    ink.rings(
        focus,
        Vec2::splat(mark * 1.25),
        &[
            (0., colors.window.mix(colors.accent, 0.30).alpha(opacity)),
            (
                0.5,
                colors.window.mix(colors.accent, 0.13).alpha(0.64 * opacity),
            ),
            (1., colors.window.alpha(0.)),
        ],
    );
    if f.charge > 0. {
        ink.rings(
            focus,
            Vec2::splat(mark * 1.1),
            &[
                (0., colors.accent.alpha(0.42 * f.charge * f.out)),
                (0.45, colors.accent.alpha(0.12 * f.charge * f.out)),
                (1., colors.accent.alpha(0.)),
            ],
        );
    }

    // The badge settles into place as it appears.
    let unit = mark / 100. * (0.92 + 0.08 * f.reveal);
    let map = Map {
        origin: focus + vec2(0., 6. * (1. - f.reveal)) - CENTER.to_vec2() * unit,
        unit,
    };
    if !f.still {
        for (begin, brightness) in PULSES {
            let pulse = span(t, begin, begin + PULSE_LENGTH);
            if pulse > 0. && pulse < 1. {
                let radius = RADIUS + RIM + 80. * STANDARD.at(pulse);
                let color = colors
                    .accent
                    .alpha(0.5 * (1. - pulse).powi(2) * brightness * f.out);
                ink.stroke(map, &circle(CENTER, radius), true, 0.75 / unit, |_, _| {
                    color
                });
            }
        }
    }
    ink.rings(
        map.at(pos2(50., 93.5)),
        vec2(30., 3.6) * unit,
        &[
            (0., BLACK.alpha(colors.shadow * opacity)),
            (1., BLACK.alpha(0.)),
        ],
    );

    let glint = (GLINT.0..=GLINT.1).contains(&t).then(|| {
        (
            -70. + 180. * span(t, GLINT.0, GLINT.1),
            0.66 - 0.30 * f.charge,
        )
    });
    let look = Look {
        colors,
        charge: f.charge,
        glint,
        feather: ink.feather / unit,
    };
    contents(ink, map, &look, f);
    ring(ink, map, &look, f);
}

/// The tray and the arrow that drops into it, then folds into a check mark.
fn contents(ink: &mut Ink, map: Map, look: &Look, f: Frame) {
    let t = f.t;
    let colors = look.colors;
    let drop = BACK.at(span(t, DROP.0, DROP.1));
    let fall = (drop - 1.) * DROP_HEIGHT;
    let check = SPRING.at(span(t, CHECK.0, CHECK.1));
    let lit = (0.6 * ease(t, CHECK.0 + 40., CHECK.1)).max(0.9 * f.charge);
    if lit > 0. {
        ink.rings(
            map.at(pos2(50., 50.)),
            Vec2::splat(26. * map.unit),
            &[
                (0., colors.accent.alpha(colors.check_glow * lit * f.out)),
                (1., colors.accent.alpha(0.)),
            ],
        );
    }

    // The landing arrow pushes the tray down with it for a moment.
    let tray = vec2(0., fall.max(0.) * 0.5);
    let tray_opacity = f.reveal * f.out;
    let bounds = TRAY.expand(4.);
    let path: Vec<_> = tray_path().into_iter().map(|p| p + tray).collect();
    let depth: Vec<_> = path.iter().map(|p| *p + DEPTH).collect();
    ink.stroke(
        map,
        &depth,
        false,
        STEEL,
        look.underside(bounds, tray + DEPTH, tray_opacity, None),
    );
    ink.stroke(
        map,
        &path,
        false,
        STEEL,
        look.steel(bounds, tray, tray_opacity, 0., None),
    );

    let opacity = ease(t, DROP.0, DROP.0 + 140.) * f.out;
    if opacity <= 0. {
        return;
    }
    let offset = vec2(0., fall);
    let bounds = Rect::from_min_max(pos2(34., 20.), pos2(66., 62.));
    // The arrow drops in through the ring, so it shows only inside it.
    let window = Some(RADIUS - RIM + 0.6);
    let tip = CHEVRON[1].lerp(TICK[1], check);
    let shaft = [
        SHAFT[0].lerp(tip, ease(t, CHECK.0, CHECK.0 + 120.)),
        SHAFT[1].lerp(tip, check),
    ];
    let head: [Pos2; 3] = std::array::from_fn(|i| CHEVRON[i].lerp(TICK[i], check));
    let shaft_opacity = opacity * (1. - ease(t, CHECK.0 + 60., CHECK.0 + 140.));
    for (corners, strength, lit) in [(&shaft[..], shaft_opacity, 0.), (&head[..], opacity, lit)] {
        let points = line(corners);
        if points.len() < 2 || strength <= 0. {
            continue;
        }
        let path: Vec<_> = points.iter().map(|p| *p + offset).collect();
        let depth: Vec<_> = path.iter().map(|p| *p + DEPTH).collect();
        ink.stroke(
            map,
            &depth,
            false,
            STEEL,
            look.underside(bounds, offset + DEPTH, strength * (1. - lit), window),
        );
        ink.stroke(
            map,
            &path,
            false,
            STEEL,
            look.steel(bounds, offset, strength, lit, window),
        );
    }
}

/// The steel ring that draws itself, its channel and the segments that fill it.
fn ring(ink: &mut Ink, map: Map, look: &Look, f: Frame) {
    let t = f.t;
    let colors = look.colors;
    let opacity = ease(t, RING.0, RING.0 + 120.) * f.out;
    let drawn = DECELERATE.at(span(t, RING.0, RING.1));
    if opacity <= 0. || drawn <= 0. {
        return;
    }
    let bounds = Rect::from_center_size(CENTER, Vec2::splat(2. * (RADIUS + RIM)));
    let closed = drawn >= 1.;
    let path = if closed {
        circle(CENTER, RADIUS)
    } else {
        arc(CENTER, RADIUS, -90., 360. * drawn)
    };
    let depth: Vec<_> = path.iter().map(|p| *p + DEPTH).collect();
    ink.stroke(
        map,
        &depth,
        closed,
        RIM,
        look.underside(bounds, DEPTH, opacity, None),
    );
    ink.stroke(
        map,
        &path,
        closed,
        RIM,
        look.steel(bounds, Vec2::ZERO, opacity, 0., None),
    );
    let (deep, edge) = colors.groove;
    ink.stroke(map, &path, closed, GROOVE, |_, across| {
        deep.mix(edge, across.abs()).alpha(0.9 * opacity)
    });
    if !closed {
        // A bright point draws the ring.
        let angle = (-90. + 360. * drawn).to_radians();
        let at = CENTER + vec2(angle.cos(), angle.sin()) * RADIUS;
        let strength = 0.55 * (1. - ease(t, RING.1 - 140., RING.1)) * opacity;
        spark(ink, map.at(at), 8. * map.unit, colors, strength);
    }

    let segments: Vec<Segment> = if f.merge >= 1. {
        vec![Segment {
            path: circle(CENTER, RADIUS),
            closed: true,
            head: None,
        }]
    } else {
        let gap = GAP * (1. - f.merge);
        (0..4)
            .filter_map(|k| {
                let sweep = segment(t, k) * (90. - gap);
                let start = -90. + 90. * k as f32 + gap * 0.5;
                (sweep > 0.5).then(|| Segment {
                    path: arc(CENTER, RADIUS, start, sweep),
                    closed: false,
                    head: Some((k, start + sweep)),
                })
            })
            .collect()
    };
    let glow = colors.glow * (1. + f.charge) * f.out;
    for lit in &segments {
        ink.stroke(map, &lit.path, lit.closed, GROOVE * 2.8, |_, across| {
            colors.accent.alpha(glow * (1. - across.abs()).powi(2))
        });
    }
    let shine = 0.25 * f.charge;
    for lit in &segments {
        let growing = lit.head.filter(|(k, _)| segment(t, *k) < 1.);
        ink.stroke(map, &lit.path, lit.closed, GROOVE - 0.3, |at, across| {
            let core = 1. - across.abs().powf(1.6);
            let mut color = colors.segment[0].mix(colors.segment[1], core);
            if let Some((_, end)) = growing {
                let behind = (end - (at - CENTER).angle().to_degrees()).rem_euclid(360.);
                color = color.mix(colors.segment[2], 0.8 * (1. - behind / 26.).max(0.));
            }
            color.mix(WHITE, shine * core).alpha(f.out)
        });
    }
    for lit in &segments {
        let Some((k, end)) = lit.head else { continue };
        let strength = spark_strength(t, k);
        if strength > 0. {
            let angle = end.to_radians();
            let at = CENTER + vec2(angle.cos(), angle.sin()) * RADIUS;
            spark(ink, map.at(at), 7. * map.unit, colors, strength * f.out);
        }
    }
}

/// The accent light in the ring's channel: one of four segments, or the ring they merge into.
struct Segment {
    path: Vec<Pos2>,
    closed: bool,
    /// While it is one of four: its connection and the angle of its head in degrees.
    head: Option<(usize, f32)>,
}

/// A small light with a bright core.
fn spark(ink: &mut Ink, at: Pos2, radius: f32, colors: &Colors, strength: f32) {
    if strength <= 0. {
        return;
    }
    ink.rings(
        at,
        Vec2::splat(radius),
        &[
            (0., colors.spark.alpha(0.95 * strength)),
            (0.28, colors.accent.alpha(0.42 * strength)),
            (1., colors.accent.alpha(0.)),
        ],
    );
}

/// How bright the spark at the head of connection `k` is: on while it fetches, fading once done.
fn spark_strength(t: f32, k: usize) -> f32 {
    let (start, finish) = SEGMENTS[k];
    ease(t, start, start + 60.) * (1. - ease(t, finish - 20., finish + 140.))
}

/// The name, the segmented bar and the caption.
fn words(
    ink: &mut Ink,
    layout: &Layout,
    colors: &Colors,
    f: Frame,
    (title, caption): (Arc<Galley>, Arc<Galley>),
) {
    let t = f.t;
    let shown = (1. - ease(t, TEXT_GONE.0, TEXT_GONE.1)) * f.out;
    if shown <= 0. {
        return;
    }
    let center = layout.focus.x;
    let title_in = ease(t, TITLE.0, TITLE.1);
    if title_in > 0. {
        let color = colors.text.mix(colors.accent, f.charge * 0.85);
        ink.shape(Shape::galley_with_override_text_color(
            pos2(
                center - title.size().x * 0.5,
                layout.title_top + 6. * (1. - title_in),
            ),
            title,
            color.alpha(title_in * shown).color(),
        ));
    }
    bar(ink, layout, colors, f, shown);
    let caption_in = ease(t, CAPTION.0, CAPTION.1);
    if caption_in > 0. {
        ink.shape(Shape::galley_with_override_text_color(
            pos2(
                center - caption.size().x * 0.5,
                layout.caption_top + 6. * (1. - caption_in),
            ),
            caption,
            colors.muted.alpha(caption_in * shown).color(),
        ));
    }
}

/// The bar under the name: it draws out from the centre in four chunks that fill in parallel
/// with the ring, each with its buffer running ahead and a spark at its head, then merges.
fn bar(ink: &mut Ink, layout: &Layout, colors: &Colors, f: Frame, shown: f32) {
    let t = f.t;
    let drawn = ease(t, TRACK.0, TRACK.1);
    if drawn <= 0. {
        return;
    }
    let center = layout.focus.x;
    let y = layout.bar_y;
    let width = layout.bar_width;
    let thickness = 3. + 1.5 * f.charge;
    let gap = 4. * (1. - f.merge);
    let chunk = (width - 3. * gap) / 4.;
    let left = center - width * 0.5;
    let reach = width * 0.5 * drawn;
    let piece = |ink: &mut Ink, from: f32, to: f32, color: Tone| {
        let (from, to) = (from.max(center - reach), to.min(center + reach));
        if to > from {
            ink.shape(Shape::rect_filled(
                Rect::from_min_max(
                    pos2(from, y - thickness * 0.5),
                    pos2(to, y + thickness * 0.5),
                ),
                0.,
                color.color(),
            ));
        }
    };
    let played = colors.accent.alpha((0.85 + 0.15 * f.charge) * shown);
    if f.merge >= 1. {
        piece(ink, left, left + width, played);
        return;
    }
    let mut heads = Vec::with_capacity(4);
    for (k, (start, finish)) in SEGMENTS.into_iter().enumerate() {
        let from = left + k as f32 * (chunk + gap);
        piece(ink, from, from + chunk, colors.track.alpha(shown));
        let buffered = DECELERATE.at(span(t, start - 40., finish - 100.));
        piece(
            ink,
            from,
            from + chunk * buffered,
            colors.buffer.alpha(shown),
        );
        let fill = segment(t, k);
        piece(ink, from, from + chunk * fill, played);
        let strength = spark_strength(t, k) * shown;
        if strength > 0. {
            heads.push((pos2(from + chunk * fill, y), strength));
        }
    }
    for (at, strength) in heads {
        ink.rings(
            at,
            Vec2::splat(9.),
            &[
                (0., colors.accent.alpha(0.5 * strength)),
                (1., colors.accent.alpha(0.)),
            ],
        );
        ink.shape(Shape::circle_filled(
            at,
            2.2,
            colors.spark.alpha(strength).color(),
        ));
    }
}

fn text(painter: &Painter, text: &str, size: f32, semibold: bool, width: f32) -> Arc<Galley> {
    let family = if semibold {
        FontFamily::Name("semibold".into())
    } else {
        FontFamily::Proportional
    };
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: FontId::new(size, family),
            color: Color32::WHITE,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width(width.max(1.));
    painter.layout_job(job)
}

/// How far connection `k` has fetched its quarter of the file.
fn segment(t: f32, k: usize) -> f32 {
    let (start, finish) = SEGMENTS[k];
    FETCH.at(span(t, start, finish))
}

fn charge(t: f32) -> f32 {
    ease(t, CHARGE[0], CHARGE[1]) * (1. - ease(t, CHARGE[2], CHARGE[3]))
}

/// The tray in badge units: a shallow steel bracket with rounded corners.
fn tray_path() -> Vec<Pos2> {
    let (left, right, top, bottom) = (TRAY.left(), TRAY.right(), TRAY.top(), TRAY.bottom());
    let corner = TRAY_CORNER;
    let mut points = line(&[pos2(left, top), pos2(left, bottom - corner)]);
    for more in [
        arc(pos2(left + corner, bottom - corner), corner, 180., -90.),
        line(&[pos2(left + corner, bottom), pos2(right - corner, bottom)]),
        arc(pos2(right - corner, bottom - corner), corner, 90., -90.),
        line(&[pos2(right, bottom - corner), pos2(right, top)]),
    ] {
        points.extend(more.into_iter().skip(1));
    }
    points
}

/// Points along straight lines through `corners`, at most `STEP` apart.
fn line(corners: &[Pos2]) -> Vec<Pos2> {
    let mut points = vec![corners[0]];
    for pair in corners.windows(2) {
        let length = pair[0].distance(pair[1]);
        if length < 0.01 {
            continue;
        }
        let steps = (length / STEP).ceil() as usize;
        points.extend((1..=steps).map(|i| pair[0].lerp(pair[1], i as f32 / steps as f32)));
    }
    points
}

/// Points along an arc, clockwise on screen for a positive sweep in degrees.
fn arc(center: Pos2, radius: f32, from: f32, sweep: f32) -> Vec<Pos2> {
    let steps = ((sweep.to_radians().abs() * radius / STEP).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let angle = (from + sweep * i as f32 / steps as f32).to_radians();
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect()
}

/// Points around a closed circle, starting at the top.
fn circle(center: Pos2, radius: f32) -> Vec<Pos2> {
    let mut points = arc(center, radius, -90., 360.);
    points.pop();
    points
}

/// Maps badge units to the screen.
#[derive(Clone, Copy)]
struct Map {
    origin: Pos2,
    unit: f32,
}

impl Map {
    fn at(self, point: Pos2) -> Pos2 {
        self.origin + point.to_vec2() * self.unit
    }
}

/// How the steel looks in this frame.
struct Look<'a> {
    colors: &'a Colors,
    charge: f32,
    /// Where the glint's stripe is along its axis and how bright it is.
    glint: Option<(f32, f32)>,
    /// One physical pixel in badge units.
    feather: f32,
}

impl Look<'_> {
    /// Polished steel: a diagonal bevel across `bounds` of the part at rest, rounded across the
    /// stroke, charged by the accent, lit to `lit`, swept by the glint and shown only through a
    /// round `window` around the ring's centre when given.
    fn steel(
        &self,
        bounds: Rect,
        offset: Vec2,
        opacity: f32,
        lit: f32,
        window: Option<f32>,
    ) -> impl Fn(Pos2, f32) -> Tone + '_ {
        move |at, across| {
            let round = 1. - across * across;
            let level = ramp(&BEVEL, diagonal(bounds, at - offset)) * (0.74 + 0.26 * round)
                + 0.16 * (1. - across.abs() / 0.3).max(0.);
            let metal = self.colors.metal.tone(level);
            let mut color = metal.mix(
                metal.multiply(self.colors.accent),
                self.charge * CHARGE_DEPTH,
            );
            if lit > 0. {
                color = color.mix(self.colors.lit, lit);
            }
            if let Some((stripe, strength)) = self.glint {
                let shine = 1. - (at.to_vec2().dot(GLINT_AXIS) - stripe).abs() / GLINT_HALF;
                if shine > 0. {
                    color = color.mix(self.colors.shine, shine * strength * (1. - lit));
                }
            }
            color.alpha(opacity * self.through(at, window))
        }
    }

    /// The darker underside that gives the steel its thickness.
    fn underside(
        &self,
        bounds: Rect,
        offset: Vec2,
        opacity: f32,
        window: Option<f32>,
    ) -> impl Fn(Pos2, f32) -> Tone + '_ {
        move |at, _| {
            let metal = self
                .colors
                .metal
                .tone(ramp(&UNDERSIDE, diagonal(bounds, at - offset)));
            metal
                .mix(
                    metal.multiply(self.colors.accent),
                    self.charge * CHARGE_DEPTH,
                )
                .alpha(0.9 * opacity * self.through(at, window))
        }
    }

    /// The share of `at` that shows through a round window of `radius` around the ring's centre.
    fn through(&self, at: Pos2, radius: Option<f32>) -> f32 {
        radius.map_or(1., |radius| {
            ((radius - at.distance(CENTER)) / self.feather + 0.5).clamp(0., 1.)
        })
    }
}

/// Where `at` lies along the diagonal of `bounds`, 0..1.
fn diagonal(bounds: Rect, at: Pos2) -> f32 {
    let size = bounds.size();
    ((at - bounds.min).dot(size) / size.length_sq()).clamp(0., 1.)
}

/// Linear interpolation between `stops`.
fn ramp(stops: &[(f32, f32)], x: f32) -> f32 {
    let mut previous = stops[0];
    for &stop in stops {
        if x <= stop.0 {
            let width = stop.0 - previous.0;
            return if width <= 0. {
                stop.1
            } else {
                previous.1 + (stop.1 - previous.1) * (x - previous.0) / width
            };
        }
        previous = stop;
    }
    previous.1
}

struct Metal {
    dark: Tone,
    body: Tone,
    light: Tone,
}

impl Metal {
    fn tone(&self, level: f32) -> Tone {
        let level = level.clamp(0., 1.);
        if level < 0.5 {
            self.dark.mix(self.body, level * 2.)
        } else {
            self.body.mix(self.light, (level - 0.5) * 2.)
        }
    }
}

struct Colors {
    window: Tone,
    accent: Tone,
    text: Tone,
    muted: Tone,
    metal: Metal,
    /// The channel of the ring at its centre and at its edges.
    groove: (Tone, Tone),
    /// The segments at their edges, at their centre and at a growing head.
    segment: [Tone; 3],
    /// The check mark once the download is complete.
    lit: Tone,
    shine: Tone,
    spark: Tone,
    track: Tone,
    buffer: Tone,
    /// How strongly the segments and the check mark light their surroundings.
    glow: f32,
    check_glow: f32,
    shadow: f32,
}

impl Colors {
    fn new(palette: &crate::theme::Palette, dark: bool) -> Self {
        let window = Tone::from(palette.background);
        let accent = Tone::from(palette.accent);
        let text = Tone::from(palette.ink);
        let muted = Tone::from(palette.muted);
        let metal = if dark {
            let steel = muted.mix(Tone::from(palette.border), 0.30);
            Metal {
                dark: steel.mix(window, 0.78).mix(accent, 0.12),
                body: steel.mix(window, 0.32),
                light: steel.mix(WHITE, 0.86),
            }
        } else {
            Metal {
                dark: text.mix(accent, 0.25),
                body: muted.mix(accent, 0.30),
                light: accent.mix(window, 0.48),
            }
        };
        let (track, buffer) = if dark {
            (metal.light.alpha(0.16), metal.light.alpha(0.30))
        } else {
            (metal.dark.alpha(0.12), metal.dark.alpha(0.24))
        };
        Self {
            groove: (metal.tone(0.02), metal.tone(0.2)),
            segment: if dark {
                [
                    accent.mix(window, 0.25),
                    accent.mix(WHITE, 0.30),
                    accent.mix(WHITE, 0.75),
                ]
            } else {
                [
                    accent.mix(BLACK, 0.15),
                    accent.mix(WHITE, 0.18),
                    accent.mix(WHITE, 0.55),
                ]
            },
            lit: if dark {
                accent.mix(WHITE, 0.55)
            } else {
                accent
            },
            shine: WHITE.mix(accent, 0.10),
            spark: WHITE.mix(accent, 0.25),
            glow: if dark { 0.38 } else { 0.2 },
            check_glow: if dark { 0.30 } else { 0.16 },
            shadow: if dark { 0.65 } else { 0.22 },
            window,
            accent,
            text,
            muted,
            metal,
            track,
            buffer,
        }
    }
}

/// A colour in sRGB with straight alpha, for mixing.
#[derive(Clone, Copy)]
struct Tone([f32; 4]);

impl Tone {
    const fn hex(value: u32) -> Self {
        Self([
            ((value >> 16) & 255) as f32,
            ((value >> 8) & 255) as f32,
            (value & 255) as f32,
            1.,
        ])
    }

    fn from(color: Color32) -> Self {
        Self([
            f32::from(color.r()),
            f32::from(color.g()),
            f32::from(color.b()),
            1.,
        ])
    }

    fn mix(self, other: Self, fraction: f32) -> Self {
        let fraction = fraction.clamp(0., 1.);
        Self(std::array::from_fn(|i| {
            self.0[i] + (other.0[i] - self.0[i]) * fraction
        }))
    }

    fn alpha(self, opacity: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, a * opacity.clamp(0., 1.)])
    }

    /// The colour seen through a filter of `by`: it takes the hue and keeps the bevels.
    fn multiply(self, by: Self) -> Self {
        let [r, g, b, a] = self.0;
        Self([
            r * by.0[0] / 255.,
            g * by.0[1] / 255.,
            b * by.0[2] / 255.,
            a,
        ])
    }

    fn color(self) -> Color32 {
        let [r, g, b, a] = self.0;
        let channel = |value: f32| value.clamp(0., 255.).round() as u8;
        Color32::from_rgba_unmultiplied(channel(r), channel(g), channel(b), channel(a * 255.))
    }
}

/// Collects the scene's shapes in painting order, joining consecutive meshes.
struct Ink {
    shapes: Vec<Shape>,
    mesh: Mesh,
    /// One physical pixel, in points.
    feather: f32,
}

impl Ink {
    fn new(pixels_per_point: f32) -> Self {
        Self {
            shapes: Vec::new(),
            mesh: Mesh::default(),
            feather: 1. / pixels_per_point.max(0.5),
        }
    }

    fn shape(&mut self, shape: Shape) {
        self.flush();
        self.shapes.push(shape);
    }

    fn flush(&mut self) {
        if !self.mesh.is_empty() {
            self.shapes
                .push(Shape::mesh(std::mem::take(&mut self.mesh)));
        }
    }

    fn finish(mut self) -> Vec<Shape> {
        self.flush();
        self.shapes
    }

    fn vertex(&mut self, at: Pos2, color: Tone) -> u32 {
        let index = self.mesh.vertices.len() as u32;
        self.mesh.colored_vertex(at, color.color());
        index
    }

    /// A radial gradient: concentric ellipses at `stops` shares of `radii`, the colour linear
    /// between them.
    fn rings(&mut self, center: Pos2, radii: Vec2, stops: &[(f32, Tone)]) {
        let segments = ((radii.max_elem() * 0.35) as usize).clamp(24, 96);
        self.rings_with(center, radii, stops, segments);
    }

    fn rings_with(&mut self, center: Pos2, radii: Vec2, stops: &[(f32, Tone)], segments: usize) {
        let around = segments as u32;
        let mut previous: Option<(u32, bool)> = None;
        for &(share, color) in stops {
            let ring = if share <= 0. {
                (self.vertex(center, color), true)
            } else {
                let first = self.mesh.vertices.len() as u32;
                for i in 0..segments {
                    let angle = i as f32 / segments as f32 * TAU;
                    let at = center + vec2(angle.cos() * radii.x, angle.sin() * radii.y) * share;
                    self.vertex(at, color);
                }
                (first, false)
            };
            if let Some((inner, point)) = previous {
                for i in 0..around {
                    let j = (i + 1) % around;
                    if point {
                        self.mesh.add_triangle(inner, ring.0 + i, ring.0 + j);
                    } else {
                        self.mesh.add_triangle(inner + i, ring.0 + i, inner + j);
                        self.mesh.add_triangle(inner + j, ring.0 + i, ring.0 + j);
                    }
                }
            }
            previous = Some(ring);
        }
    }

    /// A stroke `half` wide on each side through `points` in badge units, with round caps when
    /// open and an antialiased edge one pixel wide. `shade` colours a point of its surface from
    /// its position and its place across the stroke, -1..1, and must not depend on the sign of
    /// the latter.
    fn stroke(
        &mut self,
        map: Map,
        points: &[Pos2],
        closed: bool,
        half: f32,
        shade: impl Fn(Pos2, f32) -> Tone,
    ) {
        let count = points.len();
        if count < 2 || half <= 0. {
            return;
        }
        let edge = (0.5 * self.feather / (map.unit * half)).min(0.9);
        let mut rows = vec![(-1. - edge, 0.), (-1. + edge, 1.)];
        rows.extend(
            (-2..=2)
                .map(|k| k as f32 * 0.3)
                .filter(|across: &f32| across.abs() < 1. - edge)
                .map(|across| (across, 1.)),
        );
        rows.extend([(1. - edge, 1.), (1. + edge, 0.)]);
        let normal = |from: Pos2, to: Pos2| (to - from).normalized().rot90();
        let base = self.mesh.vertices.len() as u32;
        for i in 0..count {
            let before = (i > 0 || closed).then(|| points[(i + count - 1) % count]);
            let after = (i + 1 < count || closed).then(|| points[(i + 1) % count]);
            let offset = match (before, after) {
                (Some(before), Some(after)) => {
                    let (first, second) = (normal(before, points[i]), normal(points[i], after));
                    let middle = (first + second).normalized();
                    middle / middle.dot(first).max(0.5)
                }
                (Some(before), None) => normal(before, points[i]),
                (None, Some(after)) => normal(points[i], after),
                (None, None) => return,
            };
            for &(across, alpha) in &rows {
                let at = points[i] + offset * (across * half);
                let color = shade(at, f32::clamp(across, -1., 1.)).alpha(alpha);
                self.vertex(map.at(at), color);
            }
        }
        let width = rows.len() as u32;
        for i in 0..if closed { count } else { count - 1 } {
            let a = base + i as u32 * width;
            let b = base + ((i + 1) % count) as u32 * width;
            for row in 0..width - 1 {
                self.mesh.add_triangle(a + row, b + row, a + row + 1);
                self.mesh.add_triangle(a + row + 1, b + row, b + row + 1);
            }
        }
        if !closed {
            let outward = |from: Pos2, to: Pos2| (to - from).normalized();
            let (first, last) = (points[0], points[count - 1]);
            self.cap(map, first, outward(points[1], first), half, edge, &shade);
            self.cap(
                map,
                last,
                outward(points[count - 2], last),
                half,
                edge,
                &shade,
            );
        }
    }

    /// A round cap at `end` facing `outward`.
    fn cap(
        &mut self,
        map: Map,
        end: Pos2,
        outward: Vec2,
        half: f32,
        edge: f32,
        shade: &impl Fn(Pos2, f32) -> Tone,
    ) {
        const STEPS: u32 = 12;
        let side = outward.rot90();
        let center = self.vertex(map.at(end), shade(end, 0.));
        for (radius, alpha) in [(1. - edge, 1.), (1. + edge, 0.)] {
            for step in 0..=STEPS {
                let angle = (step as f32 / STEPS as f32 - 0.5) * PI;
                let at = end + (outward * angle.cos() + side * angle.sin()) * (half * radius);
                let across = (angle.sin() * radius).clamp(-1., 1.);
                self.vertex(map.at(at), shade(at, across).alpha(alpha));
            }
        }
        let inner = center + 1;
        let outer = inner + STEPS + 1;
        for step in 0..STEPS {
            self.mesh
                .add_triangle(center, inner + step, inner + step + 1);
            self.mesh
                .add_triangle(inner + step, outer + step, inner + step + 1);
            self.mesh
                .add_triangle(inner + step + 1, outer + step, outer + step + 1);
        }
    }
}

const STANDARD: Curve = Curve(0.4, 0., 0.2, 1.);
const DECELERATE: Curve = Curve(0., 0., 0.2, 1.);
const ACCELERATE: Curve = Curve(0.4, 0., 1., 1.);
const SPRING: Curve = Curve(0.22, 1.18, 0.36, 1.);
const BACK: Curve = Curve(0.34, 1.56, 0.64, 1.);
/// A download's steady pace: a gentle start and a gentle finish.
const FETCH: Curve = Curve(0.3, 0.1, 0.5, 1.);

/// A CSS-style cubic Bézier easing from (0, 0) to (1, 1).
#[derive(Clone, Copy)]
struct Curve(f32, f32, f32, f32);

impl Curve {
    fn at(self, x: f32) -> f32 {
        if x <= 0. || x >= 1. {
            return x.clamp(0., 1.);
        }
        let value = |t: f32, p: f32, q: f32| {
            let u = 1. - t;
            3. * u * u * t * p + 3. * u * t * t * q + t * t * t
        };
        let (mut low, mut high) = (0., 1.);
        for _ in 0..17 {
            let middle = (low + high) * 0.5;
            if value(middle, self.0, self.2) < x {
                low = middle;
            } else {
                high = middle;
            }
        }
        value((low + high) * 0.5, self.1, self.3)
    }
}

fn span(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

fn ease(t: f32, from: f32, to: f32) -> f32 {
    STANDARD.at(span(t, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: f32) -> Scene {
        Scene {
            millis,
            dismissed: 0.,
            still: false,
        }
    }

    #[test]
    fn the_queue_stays_hidden_until_the_iris_opens() {
        for millis in [0., 16., 300., 800., 1200., OPEN_START] {
            assert!(!at(millis).shows_app(), "{millis}");
        }
        let opening = at(1550.);
        assert!(opening.shows_app());
        assert!((0.92..1.).contains(&opening.content_scale()));
        assert_eq!(at(END).content_scale(), 1.);
        assert!(!Scene::STILL.shows_app());
    }

    #[test]
    fn every_connection_finishes_before_the_segments_merge() {
        for (k, (start, finish)) in SEGMENTS.into_iter().enumerate() {
            assert!(start >= TRACK.0 && finish <= MERGE.0);
            assert_eq!(segment(start, k), 0.);
            assert_eq!(segment(finish, k), 1.);
        }
        assert!(CHARGE[0] >= MERGE.0 && CHECK.0 >= MERGE.0);
        assert!(TEXT_GONE.1 <= OPEN_START && OPEN_START < EXIT.1 && EXIT.1 < END);
    }

    #[test]
    fn animation_clock_starts_after_the_first_successful_present() {
        let mut splash = Splash::new(true);
        let now = Instant::now();
        assert_eq!(splash.frame(now).unwrap().0.millis, 0.);
        let presented = now + Duration::from_secs(3);
        assert_eq!(splash.frame(presented).unwrap().0.millis, 0.);
        splash.presented(presented);
        splash.presented(presented + Duration::from_millis(10));
        let (scene, delay) = splash
            .frame(presented + Duration::from_millis(250))
            .unwrap();
        assert!((scene.millis - 250.).abs() < 0.5);
        assert_eq!(delay, FRAME_INTERVAL);
    }

    #[test]
    fn a_late_paint_does_not_extend_the_opening() {
        let mut splash = Splash::new(true);
        let start = Instant::now();
        splash.presented(start);
        let (scene, delay) = splash.frame(start + Duration::from_millis(1715)).unwrap();
        assert!(scene.shows_app());
        assert!(delay <= Duration::from_millis(6));
        assert!(splash.frame(start + Duration::from_millis(1720)).is_none());
        assert!(splash.frame(start + Duration::from_secs(3)).is_none());
    }

    #[test]
    fn input_runs_the_ending_at_once() {
        let mut splash = Splash::new(true);
        let start = Instant::now();
        splash.presented(start);
        let skipped = start + Duration::from_millis(200);
        assert!(!splash.frame(skipped).unwrap().0.shows_app());
        assert!(splash.dismiss(skipped));
        assert!(!splash.dismiss(skipped + Duration::from_millis(20)));
        let (scene, _) = splash.frame(skipped + Duration::from_millis(170)).unwrap();
        assert!(scene.shows_app());
        assert!(scene.leave() >= 0.5);
        assert!(splash.frame(skipped + Duration::from_millis(340)).is_none());
    }

    #[test]
    fn reduced_motion_paints_one_still() {
        let mut splash = Splash::new(false);
        let now = Instant::now();
        let (scene, _) = splash.frame(now).unwrap();
        assert!(scene.still && !scene.shows_app());
        splash.presented(now);
        assert!(splash.frame(now).is_none());
    }
}
