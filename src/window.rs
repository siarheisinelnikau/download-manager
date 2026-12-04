mod placement;
mod splash;
mod splash_record;

use crate::instance::Launch;
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{
    fs::File,
    io::BufWriter,
    num::NonZeroU32,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

const SETTINGS_SIZE: (u32, u32) = (620, 670);
const RENDERER: &str = if cfg!(windows) {
    "egui CPU rasterizer -> softbuffer Win32 GDI BitBlt"
} else {
    "egui CPU rasterizer -> softbuffer X11"
};

enum Opening {
    Launch,
    Tray,
}

enum UserEvent {
    FolderSelected {
        generation: u64,
        target: crate::folder_picker::Target,
        result: Result<Option<PathBuf>, String>,
    },
    Tray(crate::tray::Command),
    Activate,
    BackendChanged,
    Repaint {
        when: Instant,
        pass: u64,
    },
}

#[derive(Clone, Copy, Default, serde::Serialize)]
struct Counters {
    native_changes: u64,
    layouts: u64,
    rasters: u64,
    presents: u64,
    splash_presents: u64,
    native_redraws: u64,
}
impl Counters {
    fn since(self, old: Self) -> Self {
        Self {
            native_changes: self.native_changes - old.native_changes,
            layouts: self.layouts - old.layouts,
            rasters: self.rasters - old.rasters,
            presents: self.presents - old.presents,
            splash_presents: self.splash_presents - old.splash_presents,
            native_redraws: self.native_redraws - old.native_redraws,
        }
    }
}

#[derive(serde::Serialize)]
struct FrameTiming {
    ui_ms: f64,
    raster_ms: f64,
    present_ms: f64,
    total_ms: f64,
}

struct Capture {
    completed: bool,
    popup_layout: Option<serde_json::Value>,
    new_download: bool,
    path: PathBuf,
    settings: bool,
    popup: bool,
    splash: Option<splash::Scene>,
    opened: bool,
    saved: bool,
    ready_frames: usize,
    deadline: Option<Instant>,
    frames: Vec<FrameTiming>,
}
impl Capture {
    fn new(path: PathBuf, view: &str) -> Self {
        Self {
            completed: view == "completed",
            popup_layout: None,
            new_download: view == "new",
            path,
            settings: view == "settings",
            popup: view == "popup",
            splash: splash::Scene::capture(view),
            opened: false,
            saved: false,
            ready_frames: 0,
            deadline: Some(Instant::now() + Duration::from_secs(5)),
            frames: Vec::new(),
        }
    }
    fn save(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let temporary = self.path.with_extension("png.partial");
        {
            let mut encoder =
                png::Encoder::new(BufWriter::new(File::create(&temporary)?), width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            let mut rgb = Vec::with_capacity(pixels.len() * 3);
            for pixel in pixels {
                rgb.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]);
            }
            writer.write_image_data(&rgb)?;
            writer.finish()?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .open(&temporary)?
            .sync_all()?;
        download_manager::storage::replace(&temporary, &self.path)?;
        self.saved = true;
        self.deadline = None;
        Ok(())
    }
    fn report(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut times: Vec<_> = self.frames.iter().map(|f| f.total_ms).collect();
        times.sort_by(f64::total_cmp);
        let at = |p: usize| {
            times
                .get(times.len().saturating_sub(1) * p / 100)
                .copied()
                .unwrap_or_default()
        };
        let report = serde_json::json!({"renderer":RENDERER, "scope":"Native client area; actual presented pixels", "captured":self.saved,
            "frame_count":self.frames.len(), "median_total_ms":at(50), "p95_total_ms":at(95), "frames":self.frames,"popup_layout":self.popup_layout});
        std::fs::write(
            self.path.with_extension("metrics.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        Ok(())
    }
}

const PHASES: [(&str, u64); 5] = [
    ("visible_settle", 3),
    ("visible_idle", 5),
    ("hidden", 3),
    ("restored_settle", 3),
    ("restored_idle", 5),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum SplashReview {
    Animate,
    Skip,
    Still,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReviewRoute {
    Tray(crate::tray::ReviewAction),
    Shortcut,
    BackgroundShortcut,
}

impl ReviewRoute {
    fn parse(view: &str) -> Option<Self> {
        use crate::tray::ReviewAction as A;
        match view {
            "splash-native-icon" | "splash-record-icon" => Some(Self::Tray(A::Icon)),
            #[cfg(windows)]
            "splash-native-double" => Some(Self::Tray(A::DoubleClick)),
            "splash-native-menu" | "splash-record-menu" => Some(Self::Tray(A::Open)),
            "splash-native-new" => Some(Self::Tray(A::NewDownload)),
            "splash-native-settings" => Some(Self::Tray(A::Settings)),
            "splash-shortcut" => Some(Self::Shortcut),
            "splash-background-shortcut" => Some(Self::BackgroundShortcut),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Tray(action) => action.name(),
            Self::Shortcut | Self::BackgroundShortcut => "second normal executable launch",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlacementReview {
    Main,
    Settings,
    SaveLight,
    SaveDark,
    Popup,
    MovePopup,
}

impl PlacementReview {
    fn parse(view: &str) -> Option<Self> {
        match view {
            "placement-main" => Some(Self::Main),
            "placement-settings" => Some(Self::Settings),
            "placement-save-light" => Some(Self::SaveLight),
            "placement-save-dark" => Some(Self::SaveDark),
            "placement-popup" => Some(Self::Popup),
            "placement-move-popup" => Some(Self::MovePopup),
            _ => None,
        }
    }

    fn settings(self) -> bool {
        matches!(self, Self::Settings | Self::SaveLight | Self::SaveDark)
    }
}

pub fn diagnostic_view(view: &str) -> bool {
    matches!(
        view,
        "main"
            | "settings"
            | "popup"
            | "new"
            | "navigation"
            | "tray"
            | "splash"
            | "splash-skip"
            | "splash-still"
            | "splash-record"
    ) || ReviewRoute::parse(view).is_some()
        || PlacementReview::parse(view).is_some()
}

struct Diagnostic {
    new_download: bool,
    navigation: bool,
    path: PathBuf,
    settings: bool,
    popup: bool,
    tray: bool,
    splash: Option<SplashReview>,
    review_route: Option<ReviewRoute>,
    placement_review: Option<PlacementReview>,
    dark_theme: Option<bool>,
    opening_callback: Option<&'static str>,
    first_present_ms: Option<f64>,
    repeat_open_at: Option<Instant>,
    repeated_visible_callback: bool,
    splash_started: Option<Instant>,
    splash_durations_ms: Vec<f64>,
    splash_skips: usize,
    recording: Option<splash_record::Recording>,
    activation: Option<std::process::Child>,
    window_id: Option<WindowId>,
    opened: bool,
    phase: usize,
    started: Instant,
    next: Option<Instant>,
    baseline: Counters,
    cpu: Option<f64>,
    samples: Vec<serde_json::Value>,
    repaint_causes: std::collections::BTreeMap<String, u64>,
    native_events: std::collections::BTreeMap<String, u64>,
    idle_retries: u8,
}
impl Diagnostic {
    fn new(path: PathBuf, view: &str) -> Self {
        let placement_review = PlacementReview::parse(view);
        let review_route = ReviewRoute::parse(view).or_else(|| {
            matches!(
                placement_review,
                Some(PlacementReview::Popup | PlacementReview::MovePopup)
            )
            .then_some(ReviewRoute::Tray(crate::tray::ReviewAction::Icon))
        });
        Self {
            new_download: view == "new",
            navigation: view == "navigation",
            path,
            settings: view == "settings",
            popup: view == "popup",
            tray: view == "tray",
            splash: match view {
                "splash" | "splash-record" => Some(SplashReview::Animate),
                "splash-skip" => Some(SplashReview::Skip),
                "splash-still" => Some(SplashReview::Still),
                _ => (review_route.is_some() || placement_review.is_some())
                    .then_some(SplashReview::Animate),
            },
            review_route,
            placement_review,
            dark_theme: None,
            opening_callback: None,
            first_present_ms: None,
            repeat_open_at: None,
            repeated_visible_callback: false,
            splash_started: None,
            splash_durations_ms: Vec::new(),
            splash_skips: 0,
            recording: view
                .starts_with("splash-record")
                .then(splash_record::Recording::default),
            activation: None,
            window_id: None,
            opened: false,
            phase: 0,
            started: Instant::now(),
            next: None,
            baseline: Counters::default(),
            cpu: None,
            samples: Vec::new(),
            repaint_causes: Default::default(),
            native_events: Default::default(),
            idle_retries: 0,
        }
    }
    fn start(&mut self, counters: Counters) {
        self.started = Instant::now();
        self.next = Some(self.started + Duration::from_secs(PHASES[self.phase].1));
        self.baseline = counters;
        self.cpu = cpu_seconds();
    }
    fn advance(&mut self, counters: Counters, window: &Window) -> bool {
        let elapsed = self.started.elapsed().as_secs_f64();
        let cpu = cpu_seconds();
        let changed = matches!(self.phase, 1 | 4)
            && (counters.since(self.baseline).native_changes > 0
                || (self.phase == 1
                    && self.idle_retries == 0
                    && matches!(
                        self.placement_review,
                        Some(PlacementReview::SaveLight | PlacementReview::SaveDark)
                    )));
        let state = if changed {
            PHASES[self.phase].0.replace("_idle", "_native_activity")
        } else {
            PHASES[self.phase].0.to_owned()
        };
        let size = window.inner_size();
        let scale = window.scale_factor();
        let outer = window.outer_size();
        let position = window.outer_position().ok();
        self.samples.push(serde_json::json!({"state":state, "seconds":elapsed, "logical_size":[size.width as f64/scale,size.height as f64/scale],
            "outer_rect":position.map(|p|[p.x as f64,p.y as f64,p.x as f64+outer.width as f64,p.y as f64+outer.height as f64]), "counts":counters.since(self.baseline),
            "cpu_one_core_percent": self.cpu.zip(cpu).map(|(before,after)|100.0*(after-before)/elapsed), "minimized":window.is_minimized(), "visible":window.is_visible()}));
        if changed && self.idle_retries == 0 {
            self.idle_retries = 1;
            self.start(counters);
            return false;
        }
        self.idle_retries = 0;
        self.phase += 1;
        if self.phase == PHASES.len() {
            self.next = None;
            return true;
        }
        if self.phase == 2 && !self.tray && self.splash.is_none() {
            window.set_visible(false);
        }
        if self.phase == 3 && !self.tray && self.splash.is_none() {
            window.set_visible(true);
        }
        self.start(counters);
        false
    }
    fn report(&self) -> Result<(), Box<dyn std::error::Error>> {
        let quiet_visible: Vec<_> = self
            .samples
            .iter()
            .filter(|s| {
                matches!(s["state"].as_str(), Some("visible_idle" | "restored_idle"))
                    && s["counts"]["native_changes"] == 0
                    && s["visible"] == true
            })
            .collect();
        let required = if self.review_route == Some(ReviewRoute::BackgroundShortcut) {
            &["restored_idle"][..]
        } else {
            &["visible_idle", "restored_idle"][..]
        };
        let gate = required
            .iter()
            .all(|state| quiet_visible.iter().any(|s| s["state"] == *state))
            && quiet_visible.iter().all(|s| {
                s["counts"]["layouts"] == 0 && s["counts"]["rasters"] == 0 && s["visible"] == true
            })
            && self.samples.iter().any(|s| {
                s["state"] == "hidden"
                    && s["visible"] == false
                    && s["counts"]["layouts"] == 0
                    && s["counts"]["rasters"] == 0
                    && s["counts"]["presents"] == 0
            });
        let report = serde_json::json!({"renderer":RENDERER, "executable":std::env::current_exe()?, "pid":std::process::id(),
            "settings_page":self.settings,"new_download":self.new_download,"navigation":self.navigation,"popup":self.popup,"tray_lifecycle":self.tray,"splash_lifecycle":self.splash.is_some(),"splash_durations_ms":self.splash_durations_ms,"splash_skips":self.splash_skips,"complete":self.phase==PHASES.len(),"idle_hidden_render_gate":gate,"samples":self.samples,"repaint_causes":self.repaint_causes,"native_events":self.native_events,
            "review_route":self.review_route.map(ReviewRoute::name),"opening_callback":self.opening_callback,"dark_theme":self.dark_theme,
            "opening_to_first_present_ms":self.first_present_ms,"repeated_visible_callback":self.repeated_visible_callback,
            "limitations":"No keyboard/mouse automation or GPU telemetry. The disposable diagnostic window is not activated and disables its own cursor hit-testing to isolate idle samples from unrelated pointer movement. Normal input behavior is unchanged. Lifecycle transitions are initiated by the application; perceived stutter still needs user confirmation."});
        std::fs::write(&self.path, serde_json::to_vec_pretty(&report)?)?;
        if let Some(recording) = &self.recording {
            recording.save(&self.path)?;
        }
        Ok(())
    }
}

fn cpu_seconds() -> Option<f64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentProcess, GetProcessTimes},
        };
        let mut times = [FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }; 4];
        // Four distinct, initialized FILETIME outputs remain valid for the synchronous call.
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            )
        };
        if ok == 0 {
            return None;
        }
        let value = |t: FILETIME| {
            ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 10_000_000.0
        };
        Some(value(times[2]) + value(times[3]))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

struct CpuHost {
    folder_proxy: EventLoopProxy<UserEvent>,
    tray: Option<crate::tray::Tray>,
    tray_sender: Arc<dyn Fn(crate::tray::Command) + Send + Sync>,
    instance: Option<crate::instance::Instance>,
    launch: Launch,
    launch_pending: bool,
    activation_pending: bool,
    pending_tray_open: Option<crate::tray::Command>,
    splash: Option<splash::Splash>,
    popup: bool,
    review_callback_at: Option<Instant>,
    settings_compact: bool,
    popup_focused: bool,
    last_popup_dismissed: Option<Instant>,
    placement: placement::Store,
    placement_due: Option<Instant>,
    popup_drag_origin: Option<placement::Point>,
    popup_anchor: Option<(f64, f64)>,
    quitting: bool,
    window_theme: Option<winit::window::Theme>,
    wake: Arc<dyn Fn() + Send + Sync>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    window: Option<Arc<Window>>,
    input: Option<egui_winit::State>,
    ctx: egui::Context,
    app: Option<crate::ui::App>,
    raster: EguiSoftwareRender,
    raster_cached: bool,
    splash_backdrop: Option<splash::Backdrop>,
    deadline: Option<Instant>,
    dirty: bool,
    shown: bool,
    /// The window stays cloaked until its first frame reaches the compositor.
    cloaked: bool,
    occluded: bool,
    retained: Vec<u32>,
    retained_size: (u32, u32),
    counters: Counters,
    error: Option<String>,
    capture: Option<Capture>,
    diagnostic: Option<Diagnostic>,
    size: (u32, u32),
    popup_review_sized: bool,
    explicit_review_size: bool,
}
impl CpuHost {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        let folder_proxy = proxy.clone();
        let tray_proxy = proxy.clone();
        let tray_sender: Arc<dyn Fn(crate::tray::Command) + Send + Sync> =
            Arc::new(move |command| {
                let _ = tray_proxy.send_event(UserEvent::Tray(command));
            });
        let backend_proxy = proxy.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = backend_proxy.send_event(UserEvent::BackendChanged);
        });
        let ctx = egui::Context::default();
        ctx.set_request_repaint_callback(move |request| {
            if request.viewport_id == egui::ViewportId::ROOT
                && let Some(when) = Instant::now().checked_add(request.delay)
            {
                let _ = proxy.send_event(UserEvent::Repaint {
                    when,
                    pass: request.current_cumulative_pass_nr,
                });
            }
        });
        Self {
            folder_proxy,
            tray: None,
            tray_sender,
            instance: None,
            launch: Launch::Open,
            launch_pending: false,
            activation_pending: false,
            pending_tray_open: None,
            splash: None,
            popup: false,
            review_callback_at: None,
            settings_compact: false,
            popup_focused: false,
            last_popup_dismissed: None,
            placement: placement::Store::default(),
            placement_due: None,
            popup_drag_origin: None,
            popup_anchor: None,
            quitting: false,
            window_theme: None,
            wake,
            surface: None,
            window: None,
            input: None,
            ctx,
            app: None,
            raster: EguiSoftwareRender::new(ColorFieldOrder::Bgra),
            raster_cached: true,
            splash_backdrop: None,
            deadline: None,
            dirty: true,
            shown: true,
            cloaked: false,
            occluded: false,
            retained: Vec::new(),
            retained_size: (0, 0),
            counters: Counters::default(),
            error: None,
            capture: None,
            diagnostic: None,
            size: (960, 680),
            popup_review_sized: false,
            explicit_review_size: false,
        }
    }
    fn needs_restore(&self) -> bool {
        !self.shown
            || self
                .window
                .as_ref()
                .is_some_and(|w| w.is_minimized() == Some(true) || w.is_visible() == Some(false))
    }

    /// Shows a hidden window cloaked until its next frame is presented. Windows would otherwise
    /// show the unpainted (white) client area or a stale frame first.
    fn show_window(&mut self, window: &Window) {
        #[cfg(windows)]
        if !self.cloaked && window.is_visible() != Some(true) {
            self.cloaked = set_cloak(window, true);
        }
        window.set_visible(true);
    }

    /// Uncloaks the window once the compositor has its first frame.
    fn reveal(&mut self) {
        if !std::mem::take(&mut self.cloaked) {
            return;
        }
        #[cfg(windows)]
        if let Some(window) = &self.window {
            // SAFETY: DwmFlush has no arguments or preconditions.
            unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
            set_cloak(window, false);
        }
    }

    fn hidden(&self) -> bool {
        self.occluded || self.needs_restore()
    }

    fn tray_available(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.tray.as_ref().is_some_and(crate::tray::Tray::available)
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.tray.is_some()
        }
    }

    fn schedule(&mut self, when: Instant) {
        self.dirty = true;
        if !self.hidden() {
            self.deadline = Some(self.deadline.map_or(when, |old| old.min(when)));
        }
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl std::fmt::Display) {
        self.error = Some(error.to_string());
        event_loop.exit();
    }
    fn launch_folder_picker(&mut self, request: crate::folder_picker::Request) {
        let generation = request.generation;
        let target = request.target;
        let owner_window = self.window.as_ref().unwrap().clone();
        #[cfg(windows)]
        let owner = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            owner_window
                .window_handle()
                .map_err(|e| e.to_string())
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as usize),
                    _ => Err("The native window handle is unavailable".into()),
                })
        };
        #[cfg(not(windows))]
        let owner: Result<usize, String> = Ok(0);
        let owner = match owner {
            Ok(owner) => owner,
            Err(error) => {
                self.app
                    .as_mut()
                    .unwrap()
                    .folder_selected(generation, target, Err(error));
                self.schedule(Instant::now());
                return;
            }
        };
        let proxy = self.folder_proxy.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("folder-picker".into())
            .spawn(move || {
                let result = crate::folder_picker::show(owner, &request.initial, request.language)
                    .map_err(|e| format!("{e:#}"));
                drop(owner_window);
                let _ = proxy.send_event(UserEvent::FolderSelected {
                    generation,
                    target,
                    result,
                });
            })
        {
            self.app
                .as_mut()
                .unwrap()
                .folder_selected(generation, target, Err(error.to_string()));
            self.schedule(Instant::now());
        }
    }
    fn remember_placement(&mut self) {
        self.placement_due = None;
        if !self.placement.enabled() || self.needs_restore() {
            return;
        }
        let Some(window) = &self.window else { return };
        let observed = placement::observed(window);
        if self.popup {
            if let (Some(origin), Some(bounds)) = (self.popup_drag_origin, observed)
                && bounds.position != origin
            {
                self.placement.saved.popup = Some(bounds.position);
            }
            return;
        }
        let slot = if self.settings_compact {
            &mut self.placement.saved.settings
        } else {
            &mut self.placement.saved.main
        };
        if let Some(bounds) = observed {
            *slot = Some(bounds);
        } else if window.is_maximized() {
            *slot = slot.map(placement::NormalBounds::with_maximized);
        }
    }

    fn schedule_placement_sample(&mut self) {
        if self.placement.enabled()
            && !self.needs_restore()
            && (!self.popup || self.popup_drag_origin.is_some())
        {
            self.placement_due = Some(Instant::now() + Duration::from_millis(220));
        }
    }

    fn hide_to_tray(&mut self) {
        self.remember_placement();
        self.placement.write();
        self.splash = None;
        self.shown = false;
        if self.popup
            && self
                .window
                .as_ref()
                .is_some_and(|w| w.is_visible() == Some(true))
        {
            self.last_popup_dismissed = Some(Instant::now());
        }
        if let Some(window) = &self.window {
            window.set_visible(false);
        }
        self.popup_focused = false;
        self.popup_drag_origin = None;
        self.deadline = None;
    }

    fn restore_surface(&self, window: &Window, anchor: Option<(f64, f64)>) {
        if self.settings_compact {
            placement::restore(
                window,
                self.placement.saved.settings,
                (f64::from(SETTINGS_SIZE.0), f64::from(SETTINGS_SIZE.1)),
                (560., 440.),
                anchor,
            );
        } else {
            placement::restore(
                window,
                self.placement.saved.main,
                (960., 680.),
                (760., 540.),
                None,
            );
        }
    }

    fn settings_need_sync(&self) -> bool {
        !self.popup
            && !self.capture.as_ref().is_some_and(|c| c.settings)
            && !self.diagnostic.as_ref().is_some_and(|d| d.settings)
            && self
                .app
                .as_ref()
                .is_some_and(|app| app.ready() && app.settings_visible() != self.settings_compact)
    }

    fn sync_settings_window(&mut self) {
        if !self.settings_need_sync() {
            return;
        }
        self.remember_placement();
        self.settings_compact = self.app.as_ref().unwrap().settings_visible();
        self.restore_surface(self.window.as_ref().unwrap(), None);
        self.ctx.memory_mut(|m| m.reset_areas());
        self.schedule(Instant::now());
    }

    fn restore_full(&mut self) {
        self.restore_with_anchor(None);
    }

    fn finish_launch(&mut self, event_loop: &ActiveEventLoop) {
        let Some(app) = &self.app else {
            return;
        };
        if !self.launch_pending || !(app.ready() || app.startup_failed()) {
            return;
        }
        self.launch_pending = false;
        let activation = std::mem::take(&mut self.activation_pending);
        if let Some(command) = self.pending_tray_open.take() {
            self.dispatch_tray(event_loop, command);
        } else if self.launch == Launch::Open {
            if self
                .diagnostic
                .as_ref()
                .and_then(|d| d.placement_review)
                .is_some_and(PlacementReview::settings)
            {
                self.app.as_mut().unwrap().open_settings();
            }
            self.prepare_opening(Opening::Launch);
            self.restore_full();
        } else if activation {
            self.activate();
        }
    }

    fn activate(&mut self) {
        if self.window.is_none() || self.launch_pending {
            self.activation_pending = true;
            return;
        }
        if self.needs_restore() {
            self.prepare_opening(Opening::Launch);
        }
        self.app.as_mut().unwrap().show_queue();
        self.restore_full();
    }

    fn prepare_opening(&mut self, opening: Opening) {
        let enabled = self.app.as_ref().is_some_and(|app| {
            if !app.ready() {
                return false;
            }
            let settings = &app.snapshot().state.settings;
            match opening {
                Opening::Launch => settings.splash_on_launch,
                Opening::Tray => settings.splash_on_tray_open,
            }
        });
        if !enabled {
            self.splash = None;
            return;
        }
        #[cfg(windows)]
        let animated = {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
            };
            let mut enabled = 0i32;
            // The read-only system preference takes a pointer to a Win32 BOOL.
            let ok = unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    (&mut enabled as *mut i32).cast(),
                    0,
                )
            };
            ok != 0 && enabled != 0
        };
        #[cfg(target_os = "linux")]
        let animated = self
            .tray
            .as_ref()
            .is_some_and(|tray| tray.animations_enabled());
        #[cfg(not(any(windows, target_os = "linux")))]
        let animated = false;
        let force_still = self
            .diagnostic
            .as_ref()
            .is_some_and(|d| d.splash == Some(SplashReview::Still));
        self.splash = Some(splash::Splash::new(animated && !force_still));
        self.warm_up();
    }

    /// Lays the application out once while the splash is starting, without showing it, so the
    /// first frame of the iris does not stall on fonts and layout the opening never needed.
    fn warm_up(&mut self) {
        let (Some(window), Some(input), Some(app)) = (&self.window, &mut self.input, &mut self.app)
        else {
            return;
        };
        let popup = self.popup;
        egui_winit::update_viewport_info(
            input
                .egui_input_mut()
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default(),
            &self.ctx,
            window,
            false,
        );
        let output = self.ctx.run(input.take_egui_input(window), |ctx| {
            if popup {
                app.popup(ctx);
            } else {
                app.update(ctx);
            }
        });
        // The shapes are dropped; the renderer takes the font atlas they filled now, and the
        // backdrop is rendered, so the first visible frame is as quick as any other.
        self.raster.render(
            &mut BufferMutRef::new(&mut [[0; 4]], 1, 1),
            &[],
            &output.textures_delta,
            output.pixels_per_point,
        );
        let size = window.inner_size();
        splash::Backdrop::prepare(
            &mut self.splash_backdrop,
            (size.width as usize, size.height as usize),
            output.pixels_per_point,
            self.ctx.style().visuals.dark_mode,
        );
    }

    fn restore_with_anchor(&mut self, settings_anchor: Option<(f64, f64)>) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let restoring = self.needs_restore();
        let was_popup = self.popup;
        let change_surface = self.settings_need_sync();
        if was_popup || change_surface {
            self.remember_placement();
        }
        if window.is_minimized() == Some(true) {
            window.set_minimized(false);
        }
        if was_popup {
            self.popup = false;
            self.popup_drag_origin = None;
            window.set_decorations(true);
            window.set_resizable(true);
            window.set_window_level(winit::window::WindowLevel::Normal);
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_skip_taskbar(false);
            }
        }
        if was_popup || change_surface {
            self.settings_compact = self.app.as_ref().unwrap().settings_visible();
            self.ctx.memory_mut(|m| m.reset_areas());
        }
        if restoring || was_popup || change_surface {
            self.restore_surface(&window, settings_anchor);
        }
        self.occluded = false;
        self.shown = true;
        self.show_window(&window);
        if self.diagnostic.is_none() {
            window.focus_window();
        }
        self.schedule_placement_sample();
        self.schedule(Instant::now());
    }

    fn place_popup(&self) {
        let (Some(window), Some(anchor)) = (&self.window, self.popup_anchor) else {
            return;
        };
        placement::place_popup(
            window,
            self.placement.saved.popup,
            anchor,
            self.app.as_ref().unwrap().popup_size(),
        );
    }

    fn toggle_popup(&mut self, anchor: (f64, f64)) {
        // Windows can dismiss the popup on focus loss before delivering the icon's mouse-up.
        if self.popup
            && self.hidden()
            && self
                .last_popup_dismissed
                .take()
                .is_some_and(|at| at.elapsed() < Duration::from_millis(200))
        {
            return;
        }
        let reopening = self.needs_restore();
        if self.popup && !reopening {
            self.hide_to_tray();
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        if !self.popup {
            self.remember_placement();
        }
        self.popup = true;
        self.settings_compact = false;
        self.popup_focused = false;
        self.popup_drag_origin = None;
        self.popup_anchor = Some(anchor);
        window.set_maximized(false);
        window.set_minimized(false);
        window.set_min_inner_size(None::<LogicalSize<u32>>);
        window.set_decorations(false);
        window.set_resizable(false);
        window.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            window.set_skip_taskbar(true);
        }
        self.place_popup();
        if reopening {
            self.prepare_opening(Opening::Tray);
        } else {
            self.splash = None;
        }
        self.shown = true;
        self.show_window(&window);
        if self.diagnostic.is_none() {
            window.focus_window();
        }
        self.occluded = false;
        self.ctx.memory_mut(|m| m.reset_areas());
        self.schedule(Instant::now());
    }
    #[cfg(target_os = "linux")]
    fn cursor_position(window: &Window) -> Option<(f64, f64)> {
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

        let handle = window.display_handle().ok()?;
        let RawDisplayHandle::Xlib(handle) = handle.as_raw() else {
            return None;
        };
        let display = handle.display?.as_ptr().cast();
        let xlib = x11_dl::xlib::Xlib::open().ok()?;
        let (mut root, mut child, mut x, mut y, mut window_x, mut window_y, mut mask) =
            (0, 0, 0, 0, 0, 0, 0);
        // Winit owns this Xlib display for the lifetime of the window. Query
        // the screen root once, on the same thread that places the popup.
        let on_screen = unsafe {
            let window = (xlib.XRootWindow)(display, handle.screen);
            (xlib.XQueryPointer)(
                display,
                window,
                &mut root,
                &mut child,
                &mut x,
                &mut y,
                &mut window_x,
                &mut window_y,
                &mut mask,
            )
        };
        (on_screen != 0).then_some((f64::from(x), f64::from(y)))
    }

    fn note_review_callback(&mut self, from: &'static str) {
        let restoring = self.needs_restore();
        if let Some(d) = &mut self.diagnostic
            && d.review_route.is_some()
            && d.phase == 3
        {
            if restoring {
                d.opening_callback = Some(from);
                self.review_callback_at = Some(Instant::now());
            } else {
                d.repeated_visible_callback = true;
            }
        }
    }

    fn review_placement_transition(&mut self, phase: usize, review: Option<PlacementReview>) {
        use download_manager::model::Theme;
        match (phase, review) {
            (1, Some(PlacementReview::SaveLight)) => {
                self.app.as_mut().unwrap().review_save_theme(Theme::Light);
            }
            (1, Some(PlacementReview::SaveDark)) => {
                self.app.as_mut().unwrap().review_save_theme(Theme::Dark);
            }
            (4, Some(PlacementReview::MovePopup)) => {
                let window = self.window.as_ref().unwrap();
                if let Ok(position) = window.outer_position()
                    && let Some(monitor) = window.current_monitor()
                {
                    let center = monitor.position();
                    self.popup_drag_origin = Some((position.x, position.y));
                    window.set_outer_position(winit::dpi::PhysicalPosition::new(
                        center.x + 68,
                        center.y + 92,
                    ));
                }
            }
            _ => {}
        }
    }

    fn exercise_opening(&mut self, event_loop: &ActiveEventLoop, route: Option<ReviewRoute>) {
        match route {
            Some(ReviewRoute::Tray(action)) => {
                if !self
                    .tray
                    .as_ref()
                    .is_some_and(|tray| tray.review_opening(action))
                {
                    self.fail(
                        event_loop,
                        "The native tray review entry point is unavailable",
                    );
                }
            }
            Some(ReviewRoute::Shortcut | ReviewRoute::BackgroundShortcut) => {
                let child =
                    std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn());
                match child {
                    Ok(child) => self.diagnostic.as_mut().unwrap().activation = Some(child),
                    Err(error) => self.fail(event_loop, error),
                }
            }
            None => self.dispatch_tray(event_loop, crate::tray::Command::Queue),
        }
    }

    fn dispatch_tray(&mut self, event_loop: &ActiveEventLoop, command: crate::tray::Command) {
        use crate::tray::Command as T;
        if let Some(from) = match command {
            T::Popup { .. } => Some("tray icon activation"),
            #[cfg(target_os = "linux")]
            T::QuickDownloads => Some("tray icon activation"),
            T::Queue => Some("tray queue command"),
            T::Settings => Some("tray settings command"),
            T::NewDownload => Some("tray new download command"),
            _ => None,
        } {
            if self.launch_pending {
                self.pending_tray_open = Some(command);
                return;
            }
            self.note_review_callback(from);
        }
        if matches!(command, T::Queue | T::Settings | T::NewDownload) && self.needs_restore() {
            self.prepare_opening(Opening::Tray);
        }
        match command {
            T::Popup { x, y } => self.toggle_popup((x, y)),
            #[cfg(target_os = "linux")]
            T::QuickDownloads => {
                let Some(window) = &self.window else {
                    return;
                };
                let anchor = Self::cursor_position(window)
                    .or_else(|| {
                        let monitor = window
                            .current_monitor()
                            .or_else(|| window.primary_monitor())?;
                        let position = monitor.position();
                        Some((
                            f64::from(position.x) + f64::from(monitor.size().width) - 18.,
                            f64::from(position.y),
                        ))
                    })
                    .unwrap_or((1000., 0.));
                self.toggle_popup(anchor);
            }
            T::Queue => {
                self.app.as_mut().unwrap().show_queue();
                self.restore_full();
            }
            T::Settings => {
                let anchor = self
                    .tray
                    .as_ref()
                    .and_then(|t| t.anchor())
                    .or(self.popup_anchor);
                self.app.as_mut().unwrap().open_settings();
                self.restore_with_anchor(anchor);
            }
            T::NewDownload => {
                self.app.as_mut().unwrap().show_new_download();
                self.restore_full();
            }
            T::PauseAll => self
                .app
                .as_mut()
                .unwrap()
                .command(download_manager::manager::Command::PauseAll),
            T::ResumeAll => self
                .app
                .as_mut()
                .unwrap()
                .command(download_manager::manager::Command::ResumeAll),
            T::Quit => {
                self.remember_placement();
                self.placement.write();
                self.quitting = true;
                if self.app.as_mut().unwrap().request_close() {
                    event_loop.exit();
                }
            }
        }
    }
    fn paint(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
        if self.hidden() {
            self.deadline = None;
            return Ok(());
        }
        let start = Instant::now();
        let window = self.window.as_ref().unwrap();
        if self.popup
            && (self.capture.is_some() || self.diagnostic.is_some())
            && !self.popup_review_sized
            && self.app.as_ref().unwrap().ready()
        {
            self.popup_review_sized = true;
            if !self.explicit_review_size {
                self.size = self.app.as_ref().unwrap().popup_size();
                let _ = window.request_inner_size(LogicalSize::new(self.size.0, self.size.1));
            }
        }
        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        if !self.dirty && self.retained_size == (size.width, size.height) {
            let surface = self.surface.as_mut().unwrap();
            surface.resize(width, height)?;
            let mut buffer = surface.buffer_mut()?;
            buffer.copy_from_slice(&self.retained);
            buffer.present()?;
            self.reveal();
            self.counters.presents += 1;
            return Ok(());
        }
        self.dirty = false;
        self.counters.layouts += 1;
        let open_capture = self
            .capture
            .as_ref()
            .is_some_and(|c| (c.settings || c.completed) && !c.opened);
        let open_diagnostic = self
            .diagnostic
            .as_ref()
            .is_some_and(|d| d.settings && !d.opened);
        let new_capture = self
            .capture
            .as_ref()
            .is_some_and(|c| c.new_download && !c.opened);
        let new_diagnostic = self
            .diagnostic
            .as_ref()
            .is_some_and(|d| d.new_download && !d.opened);
        if (open_capture || open_diagnostic) && self.app.as_ref().unwrap().ready() {
            if self.capture.as_ref().is_some_and(|c| c.completed) {
                self.app.as_mut().unwrap().show_completed();
            } else {
                self.app.as_mut().unwrap().open_settings();
            }
            if let Some(c) = &mut self.capture {
                c.opened = true;
            }
            if let Some(d) = &mut self.diagnostic {
                d.opened = true;
            }
        }
        if (new_capture || new_diagnostic) && self.app.as_ref().unwrap().ready() {
            self.app.as_mut().unwrap().show_new_download();
            if let Some(c) = &mut self.capture {
                c.opened = true;
            }
            if let Some(d) = &mut self.diagnostic {
                d.opened = true;
            }
        }
        // Count complete frames of the requested view, rather than readiness arriving mid-frame.
        let capture_ready = self.app.as_ref().unwrap().ready()
            && self
                .capture
                .as_ref()
                .is_none_or(|c| !(c.settings || c.new_download || c.completed) || c.opened)
            && (!self.popup
                || (self.popup_review_sized
                    && size
                        == LogicalSize::new(self.size.0, self.size.1)
                            .to_physical::<u32>(window.scale_factor())));
        let input = self.input.as_mut().unwrap();
        egui_winit::update_viewport_info(
            input
                .egui_input_mut()
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default(),
            &self.ctx,
            window,
            false,
        );
        let mut raw = input.take_egui_input(window);
        let mut info = raw
            .viewports
            .get(&egui::ViewportId::ROOT)
            .cloned()
            .unwrap_or_default();
        let mut popup_action = None;
        if let Some(opening) = &mut self.splash {
            if let Some(d) = self.diagnostic.as_ref().filter(|d| {
                d.splash == Some(SplashReview::Skip)
                    && d.splash_started
                        .is_some_and(|at| at.elapsed() >= Duration::from_millis(150))
            }) {
                let event = if d.phase == 0 {
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }
                } else {
                    egui::Event::PointerButton {
                        pos: self.ctx.content_rect().center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    }
                };
                raw.events.push(event);
            }
            // Input runs the ending at once; the opening never starts it twice.
            if raw.events.iter().any(splash::dismisses) {
                raw.events.retain(|event| !splash::consumes(event));
                if opening.dismiss(start)
                    && let Some(d) = &mut self.diagnostic
                {
                    d.splash_skips += 1;
                }
            }
        }
        let splash_frame = self.splash.as_ref().and_then(|splash| splash.frame(start));
        if splash_frame.is_none() {
            self.splash = None;
        }
        let scene = self
            .capture
            .as_ref()
            .and_then(|capture| capture.splash)
            .or_else(|| splash_frame.map(|(scene, _)| scene));
        let output = self.ctx.run(raw, |ctx| {
            let app = self.app.as_mut().unwrap();
            if scene.is_none_or(splash::Scene::shows_app) {
                if self.popup {
                    popup_action = app.popup(ctx);
                } else {
                    app.update(ctx);
                }
            }
            if let Some(scene) = scene {
                let caption = app.splash_caption(ctx);
                splash::paint(ctx, caption, scene);
            }
        });
        let ui_end = Instant::now();
        let native_theme = if self.ctx.style().visuals.dark_mode {
            winit::window::Theme::Dark
        } else {
            winit::window::Theme::Light
        };
        if self.window_theme != Some(native_theme) {
            window.set_theme(Some(native_theme));
            self.window_theme = Some(native_theme);
        }
        if let Some(d) = &mut self.diagnostic {
            d.dark_theme = Some(native_theme == winit::window::Theme::Dark);
            for cause in self.ctx.repaint_causes() {
                *d.repaint_causes.entry(cause.to_string()).or_default() += 1;
            }
        }
        input.handle_platform_output(window, output.platform_output);
        let mut repaint = Duration::MAX;
        if let Some(viewport) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            if viewport
                .commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Close))
            {
                event_loop.exit();
            }
            let commands = viewport
                .commands
                .iter()
                .filter(|c| {
                    !matches!(
                        c,
                        egui::ViewportCommand::Close | egui::ViewportCommand::CancelClose
                    )
                })
                .cloned();
            egui_winit::process_viewport_commands(
                &self.ctx,
                &mut info,
                commands,
                window,
                &mut Vec::new(),
            );
            repaint = viewport.repaint_delay;
        }
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let surface = self.surface.as_mut().unwrap();
        surface.resize(width, height)?;
        let mut buffer = surface.buffer_mut()?;
        if let Some(scene) = scene {
            splash::Backdrop::prepare(
                &mut self.splash_backdrop,
                (size.width as usize, size.height as usize),
                output.pixels_per_point,
                native_theme == winit::window::Theme::Dark,
            )
            .paint(&mut buffer, scene);
        } else {
            self.splash_backdrop = None;
            buffer.fill(0x00f4f6fa);
        }
        // Every splash frame is new, so the renderer's primitive cache would only add work.
        if self.raster_cached != scene.is_none() {
            self.raster_cached = scene.is_none();
            let raster = std::mem::replace(
                &mut self.raster,
                EguiSoftwareRender::new(ColorFieldOrder::Bgra),
            );
            self.raster = raster.with_caching(self.raster_cached);
        }
        let pixels: &mut [[u8; 4]] = bytemuck::cast_slice_mut(&mut buffer);
        self.raster.render(
            &mut BufferMutRef::new(pixels, size.width as usize, size.height as usize),
            &primitives,
            &output.textures_delta,
            output.pixels_per_point,
        );
        for pixel in buffer.iter_mut() {
            *pixel &= 0x00ff_ffff;
        }
        self.counters.rasters += 1;
        let raster_end = Instant::now();
        self.retained.clear();
        self.retained.extend_from_slice(&buffer);
        self.retained_size = (size.width, size.height);
        buffer.present()?;
        self.reveal();
        self.counters.presents += 1;
        if scene.is_some() {
            self.counters.splash_presents += 1;
        }
        let present_end = Instant::now();
        if let Some(splash) = &mut self.splash {
            splash.presented(present_end);
        }
        if let Some(d) = &mut self.diagnostic
            && d.splash.is_some()
        {
            if let Some(at) = self.review_callback_at.take() {
                d.first_present_ms = Some((present_end - at).as_secs_f64() * 1000.);
            }
            if (d.review_route.is_none() || d.phase == 3)
                && let Some(recording) = &mut d.recording
            {
                recording.observe(
                    present_end,
                    &self.retained,
                    self.retained_size,
                    scene.is_some(),
                );
            }
            if scene.is_some() {
                d.splash_started.get_or_insert(present_end);
            } else if let Some(opened) = d.splash_started.take() {
                d.splash_durations_ms
                    .push((present_end - opened).as_secs_f64() * 1000.);
            }
        }
        let mut close_capture = false;
        if let Some(capture) = &mut self.capture {
            if capture.frames.len() < 32 {
                capture.frames.push(FrameTiming {
                    ui_ms: (ui_end - start).as_secs_f64() * 1000.,
                    raster_ms: (raster_end - ui_end).as_secs_f64() * 1000.,
                    present_ms: (present_end - raster_end).as_secs_f64() * 1000.,
                    total_ms: (present_end - start).as_secs_f64() * 1000.,
                });
            }
            if capture_ready {
                capture.ready_frames += 1;
            }
            if capture.ready_frames >= 2 && !capture.saved {
                if capture.popup {
                    let (content, footer) = self
                        .app
                        .as_ref()
                        .unwrap()
                        .popup_bounds()
                        .ok_or("Popup capture has no footer layout")?;
                    let inside = content.contains_rect(footer);
                    capture.popup_layout = Some(serde_json::json!({
                        "content":[content.left(),content.top(),content.right(),content.bottom()],
                        "footer":[footer.left(),footer.top(),footer.right(),footer.bottom()],
                        "footer_inside_content":inside,
                        "bottom_inset":self.ctx.content_rect().bottom()-footer.bottom(),
                    }));
                    if !inside {
                        return Err("Popup footer is clipped outside its content bounds".into());
                    }
                }
                capture.save(&self.retained, size.width, size.height)?;
                close_capture = true;
            } else if capture.ready_frames > 0 {
                repaint = Duration::ZERO;
            }
        }
        if close_capture {
            if self.app.as_mut().unwrap().request_close() {
                event_loop.exit();
            }
        } else {
            if let Some((_, delay)) = splash_frame {
                self.schedule(start + delay);
            }
            if let Some(when) = Instant::now().checked_add(repaint) {
                self.schedule(when);
            }
            if scene.is_none_or(splash::Scene::shows_app)
                && self.app.as_ref().unwrap().transfer_animating()
            {
                const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
                self.schedule((start + FRAME_INTERVAL).max(Instant::now()));
            }
        }
        if self.popup && self.app.as_mut().unwrap().take_popup_drag() {
            let window = self.window.as_ref().unwrap();
            let origin = window.outer_position().ok().map(|pos| (pos.x, pos.y));
            if let Err(error) = window.drag_window() {
                eprintln!("Cannot move the quick downloads panel: {error}");
            } else {
                self.popup_drag_origin = origin;
            }
        }
        if let Some(action) = popup_action {
            self.dispatch_tray(event_loop, action);
        }
        self.sync_settings_window();
        if let Some(request) = self.app.as_mut().unwrap().take_folder_request() {
            self.launch_folder_picker(request);
        }
        Ok(())
    }
}
#[cfg(windows)]
fn set_cloak(window: &Window, cloaked: bool) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    let value = i32::from(cloaked);
    // SAFETY: The window lives on this thread through the call, and the attribute reads a
    // Win32 BOOL from `value` only during it.
    unsafe {
        DwmSetWindowAttribute(
            handle.hwnd.get() as _,
            DWMWA_CLOAK as u32,
            (&raw const value).cast(),
            size_of_val(&value) as u32,
        ) >= 0
    }
}

impl ApplicationHandler<UserEvent> for CpuHost {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let icon = winit::window::Icon::from_rgba(crate::icons::rgba(64), 64, 64)?;
            let window = Arc::new(
                event_loop.create_window(
                    Window::default_attributes()
                        .with_active(self.diagnostic.is_none() && self.launch != Launch::Background)
                        .with_visible(false)
                        .with_title("DownloadManager")
                        .with_theme(Some(winit::window::Theme::Dark))
                        .with_window_icon(Some(icon.clone()))
                        .with_decorations(!self.popup)
                        .with_resizable(!self.popup)
                        .with_inner_size(LogicalSize::new(self.size.0, self.size.1))
                        .with_min_inner_size(
                            if self.popup
                                || self
                                    .capture
                                    .as_ref()
                                    .is_some_and(|capture| capture.splash.is_some())
                            {
                                LogicalSize::new(360, 220)
                            } else if self.settings_compact {
                                LogicalSize::new(560, 440)
                            } else {
                                LogicalSize::new(760, 540)
                            },
                        ),
                )?,
            );
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_taskbar_icon(Some(icon));
            }
            if self.shown {
                self.show_window(&window);
            }
            if self.diagnostic.is_some() {
                window.set_cursor_hittest(false)?;
            }
            let context = softbuffer::Context::new(window.clone())?;
            self.surface = Some(softbuffer::Surface::new(&context, window.clone())?);
            self.input = Some(egui_winit::State::new(
                self.ctx.clone(),
                egui::ViewportId::ROOT,
                &*window,
                Some(window.scale_factor() as f32),
                window.theme(),
                Some(8192),
            ));
            self.app = Some(crate::ui::App::new(&self.ctx, self.wake.clone()));
            let want_tray = self.capture.is_none()
                && self
                    .diagnostic
                    .as_ref()
                    .is_none_or(|d| d.tray || d.review_route.is_some());
            #[cfg(target_os = "linux")]
            let tray = self
                .capture
                .is_none()
                .then(|| crate::tray::Tray::new(self.tray_sender.clone(), want_tray));
            #[cfg(not(target_os = "linux"))]
            let tray = want_tray.then(|| {
                let tray = crate::tray::Tray::new(self.tray_sender.clone());
                #[cfg(windows)]
                if let Err(error) = &tray
                    && let Some(d) = &mut self.diagnostic
                    && d.review_route.is_some()
                {
                    d.samples.push(serde_json::json!({"state":"shell_tray_unavailable","error":error.to_string()}));
                    return crate::tray::Tray::new_for_review(self.tray_sender.clone());
                }
                tray
            });
            let tray_error = match tray {
                Some(Ok(tray)) => {
                    #[cfg(target_os = "linux")]
                    let error = tray.error().map(ToString::to_string);
                    #[cfg(not(target_os = "linux"))]
                    let error = None;
                    self.tray = Some(tray);
                    error
                }
                Some(Err(error)) => Some(error.to_string()),
                None => None,
            };
            if let Some(error) = tray_error.filter(|_| want_tray) {
                if self.launch == Launch::Background {
                    event_loop.exit();
                    return Ok(());
                }
                if let Some(d) = &mut self.diagnostic {
                    d.samples
                        .push(serde_json::json!({"state":"tray_unavailable","error":error}));
                }
                self.app.as_mut().unwrap().tray_unavailable(&error);
            }
            if !self.launch_pending {
                window.request_redraw();
            }
            self.window = Some(window);
            self.finish_launch(event_loop);
            if self.capture.is_none() && self.diagnostic.is_none() {
                download_manager::updater::cleanup_pending();
            }
            if let Some(d) = &mut self.diagnostic {
                d.window_id = self.window.as_ref().map(|w| w.id());
                d.start(self.counters);
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.fail(event_loop, error);
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if self.app.as_ref().is_some_and(|app| app.finished()) {
            event_loop.exit();
            return;
        }
        match event {
            UserEvent::FolderSelected {
                generation,
                target,
                result,
            } => {
                self.app
                    .as_mut()
                    .unwrap()
                    .folder_selected(generation, target, result);
                self.schedule(Instant::now());
            }
            UserEvent::Tray(command) => self.dispatch_tray(event_loop, command),
            UserEvent::Activate => {
                self.note_review_callback("single-instance IPC");
                self.activate();
            }
            UserEvent::BackendChanged => {
                self.finish_launch(event_loop);
                let snapshot = self.app.as_ref().unwrap().snapshot();
                if let Some(tray) = &mut self.tray {
                    tray.update(&snapshot);
                }
                if self.quitting && !snapshot.stopping && snapshot.notice.is_some() {
                    self.quitting = false;
                    self.restore_full();
                }
                self.schedule(Instant::now());
            }
            UserEvent::Repaint { when, pass } if pass >= self.ctx.cumulative_pass_nr() => {
                self.schedule(when)
            }
            _ => {}
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if id != window.id() {
            return;
        }
        let response = self.input.as_mut().unwrap().on_window_event(window, &event);
        if matches!(
            &event,
            WindowEvent::Focused(_)
                | WindowEvent::Resized(_)
                | WindowEvent::Moved(_)
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
        ) {
            self.counters.native_changes += 1;
        }
        if let Some(d) = &mut self.diagnostic {
            let name = match &event {
                WindowEvent::RedrawRequested => "Redraw",
                WindowEvent::CursorMoved { .. } => "CursorMoved",
                WindowEvent::Focused(_) => "Focused",
                WindowEvent::Resized(_) => "Resized",
                WindowEvent::Moved(_) => "Moved",
                WindowEvent::Ime(_) => "Ime",
                WindowEvent::Occluded(_) => "Occluded",
                WindowEvent::CloseRequested => "Close",
                _ => "Other",
            };
            *d.native_events.entry(name.into()).or_default() += 1;
        }
        match event {
            WindowEvent::CloseRequested => {
                if self.tray_available()
                    && !self.quitting
                    && self
                        .app
                        .as_ref()
                        .unwrap()
                        .snapshot()
                        .state
                        .settings
                        .close_to_tray
                {
                    self.hide_to_tray();
                } else {
                    self.dispatch_tray(event_loop, crate::tray::Command::Quit);
                }
            }
            WindowEvent::Focused(true) if self.popup => {
                self.popup_focused = true;
                self.schedule(Instant::now());
            }
            WindowEvent::Focused(false)
                if self.popup && self.popup_focused && self.diagnostic.is_none() =>
            {
                self.hide_to_tray()
            }
            WindowEvent::RedrawRequested => {
                self.counters.native_redraws += 1;
                self.deadline = None;
                if let Err(error) = self.paint(event_loop) {
                    self.fail(event_loop, error);
                }
            }
            WindowEvent::Occluded(hidden) => {
                self.occluded = hidden;
                if hidden {
                    self.deadline = None;
                } else {
                    self.schedule(Instant::now());
                }
            }
            WindowEvent::Moved(_) => self.schedule_placement_sample(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if self.popup && self.popup_drag_origin.is_none() {
                    self.place_popup();
                }
                self.schedule_placement_sample();
                self.schedule(Instant::now())
            }
            _ if response.repaint => self.schedule(Instant::now()),
            _ => {}
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self.diagnostic.as_ref().is_some_and(|d| {
            matches!(d.phase, 1 | 2 | 4) && self.counters.layouts - d.baseline.layouts > 64
        }) {
            self.fail(
                event_loop,
                "Diagnostic stopped: unexpected sustained UI work; inspect repaint causes",
            );
            return;
        }
        if self
            .capture
            .as_ref()
            .and_then(|c| c.deadline)
            .is_some_and(|t| t <= now)
        {
            self.fail(event_loop, "Timed out waiting for the requested UI capture");
            return;
        }
        if self
            .diagnostic
            .as_ref()
            .and_then(|d| d.next)
            .is_some_and(|t| t <= now)
        {
            let old_phase = self.diagnostic.as_ref().unwrap().phase;
            let done = self
                .diagnostic
                .as_mut()
                .unwrap()
                .advance(self.counters, self.window.as_ref().unwrap());
            let d = self.diagnostic.as_ref().unwrap();
            if d.splash.is_some() {
                match (old_phase, d.phase) {
                    (1, 2) => self.hide_to_tray(),
                    (2, 3) => {
                        let route = d.review_route;
                        if d.placement_review.is_some_and(PlacementReview::settings) {
                            self.restore_full();
                        } else {
                            self.exercise_opening(event_loop, route);
                        }
                        if matches!(
                            route,
                            Some(
                                ReviewRoute::Shortcut
                                    | ReviewRoute::BackgroundShortcut
                                    | ReviewRoute::Tray(crate::tray::ReviewAction::Open)
                            )
                        ) {
                            self.diagnostic.as_mut().unwrap().repeat_open_at =
                                Some(now + Duration::from_millis(2400));
                        }
                    }
                    _ => {}
                }
            }
            let (phase, review) = {
                let d = self.diagnostic.as_ref().unwrap();
                (d.phase, d.placement_review)
            };
            if phase != old_phase {
                self.review_placement_transition(phase, review);
            }
            if self.diagnostic.as_ref().is_some_and(|d| d.navigation) {
                let phase = self.diagnostic.as_ref().unwrap().phase;
                if phase != old_phase {
                    match phase {
                        1 => {
                            let monitor = self.window.as_ref().unwrap().current_monitor();
                            let point = monitor
                                .map(|m| {
                                    let p = m.position();
                                    let s = m.size();
                                    (
                                        p.x as f64 + s.width as f64 / 2.,
                                        p.y as f64 + s.height as f64 / 2.,
                                    )
                                })
                                .unwrap_or((0., 0.));
                            if let Some(work) = crate::tray::work_area(point) {
                                let anchor = (work.2 - 24., work.3);
                                self.popup_anchor = Some(anchor);
                                self.diagnostic.as_mut().unwrap().samples.push(serde_json::json!({"state":"synthetic_tray_anchor","anchor":[anchor.0,anchor.1],"work_area":[work.0,work.1,work.2,work.3]}));
                            }
                            self.window.as_ref().unwrap().set_minimized(true);
                            let minimized = self.window.as_ref().unwrap().is_minimized();
                            self.diagnostic.as_mut().unwrap().samples.push(serde_json::json!({"state":"settings_starting_state","minimized":minimized}));
                            self.dispatch_tray(event_loop, crate::tray::Command::Settings);
                        }
                        3 => self.dispatch_tray(event_loop, crate::tray::Command::Queue),
                        _ => {}
                    }
                }
            }
            if self.diagnostic.as_ref().is_some_and(|d| d.tray) {
                let phase = self.diagnostic.as_ref().unwrap().phase;
                if phase != old_phase {
                    match phase {
                        1 => {
                            let anchor = self.tray.as_ref().and_then(|t| t.anchor());
                            self.diagnostic.as_mut().unwrap().samples.push(
                                serde_json::json!({"state":"tray_registration","shell_icon_rectangle":anchor.is_some()}),
                            );
                            let (x, y) = anchor.unwrap_or((1000., 700.));
                            self.dispatch_tray(event_loop, crate::tray::Command::Popup { x, y });
                        }
                        2 => self.hide_to_tray(),
                        3 => {
                            let child =
                                std::process::Command::new(std::env::current_exe().unwrap())
                                    .arg("--activate-only")
                                    .spawn();
                            self.diagnostic.as_mut().unwrap().activation = child.ok();
                        }
                        _ => {}
                    }
                }
            }
            if done {
                if self.diagnostic.as_ref().is_some_and(|d| d.tray) {
                    self.hide_to_tray();
                    self.dispatch_tray(event_loop, crate::tray::Command::Quit);
                } else if self.app.as_mut().unwrap().request_close() {
                    event_loop.exit();
                }
            }
        }
        if let Some(d) = &mut self.diagnostic
            && d.repeat_open_at.is_some_and(|t| t <= now)
        {
            d.repeat_open_at = None;
            let route = d.review_route;
            self.exercise_opening(event_loop, route);
        }
        if self.placement_due.is_some_and(|deadline| deadline <= now) {
            self.remember_placement();
        }
        if self.deadline.is_some_and(|t| t <= now) {
            self.deadline = None;
            if !self.hidden() {
                self.window.as_ref().unwrap().request_redraw();
            }
        }
        let next = [
            self.deadline,
            self.placement_due,
            self.capture.as_ref().and_then(|c| c.deadline),
            self.diagnostic.as_ref().and_then(|d| d.next),
            self.diagnostic.as_ref().and_then(|d| d.repeat_open_at),
        ]
        .into_iter()
        .flatten()
        .min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
pub fn run(launch: Launch) -> Result<(), Box<dyn std::error::Error>> {
    run_mode(None, None, None, launch)
}
pub fn run_capture(
    view: &str,
    path: PathBuf,
    size: Option<(u32, u32)>,
) -> Result<(), Box<dyn std::error::Error>> {
    run_mode(Some(Capture::new(path, view)), None, size, Launch::Open)
}
pub fn run_diagnostic(view: &str, path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let diagnostic = Diagnostic::new(path, view);
    let launch = if diagnostic.review_route == Some(ReviewRoute::BackgroundShortcut) {
        Launch::Background
    } else {
        Launch::Open
    };
    run_mode(None, Some(diagnostic), None, launch)
}
fn run_mode(
    capture: Option<Capture>,
    diagnostic: Option<Diagnostic>,
    size: Option<(u32, u32)>,
    launch: Launch,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut host = CpuHost::new(event_loop.create_proxy());
    host.capture = capture;
    host.diagnostic = diagnostic;
    host.launch = launch;
    host.launch_pending =
        host.capture.is_none() && host.diagnostic.as_ref().is_none_or(|d| d.splash.is_some());
    host.shown = !host.launch_pending;
    host.popup = host.capture.as_ref().is_some_and(|c| c.popup)
        || host.diagnostic.as_ref().is_some_and(|d| d.popup);
    host.settings_compact = host.capture.as_ref().is_some_and(|c| c.settings)
        || host.diagnostic.as_ref().is_some_and(|d| d.settings);
    if host.popup {
        host.size = (400, 432);
    } else if host.settings_compact {
        host.size = SETTINGS_SIZE;
    }
    if host.capture.is_none()
        && host
            .diagnostic
            .as_ref()
            .is_none_or(|d| d.tray || d.review_route.is_some() || d.placement_review.is_some())
    {
        let directory = download_manager::storage::data_directory()?;
        let proxy = event_loop.create_proxy();
        match crate::instance::acquire(
            &directory,
            Arc::new(move || {
                let _ = proxy.send_event(UserEvent::Activate);
            }),
            launch,
        )? {
            crate::instance::Acquisition::Activated => return Ok(()),
            crate::instance::Acquisition::Primary(instance) => host.instance = Some(instance),
        }
        if host
            .diagnostic
            .as_ref()
            .is_none_or(|d| d.placement_review.is_some())
        {
            host.placement = placement::Store::open(directory);
        }
    }
    if let Some(size) = size {
        host.size = size;
        host.explicit_review_size = true;
    }
    event_loop.run_app(&mut host)?;
    host.placement.write();
    let tray_created = host.tray_available();
    let tray_window = host.tray.as_ref().and_then(|t| t.native_window());
    drop(host.tray.take());
    #[cfg(windows)]
    let tray_window_destroyed = tray_window.is_some_and(
        |handle| unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(handle as _) } == 0,
    );
    #[cfg(not(windows))]
    let tray_window_destroyed = tray_window.is_none();
    if let Some(d) = &mut host.diagnostic
        && d.tray
    {
        let activation = d
            .activation
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .and_then(|status| status.code());
        d.samples.push(serde_json::json!({"state":"tray_cleanup","tray_created":tray_created,"tray_dropped":host.tray.is_none(),"tray_native_window_destroyed":tray_window_destroyed,"duplicate_activation_exit":activation,"same_main_window":d.window_id.is_some() && d.window_id==host.window.as_ref().map(|w|w.id()),"quit_requested_while_hidden":host.window.as_ref().is_some_and(|w|w.is_visible()==Some(false))}));
    }
    if let Some(d) = &mut host.diagnostic
        && matches!(
            d.review_route,
            Some(ReviewRoute::Shortcut | ReviewRoute::BackgroundShortcut)
        )
    {
        let status = d
            .activation
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten());
        d.samples.push(serde_json::json!({"state":"shortcut_exit","code":status.and_then(|status| status.code())}));
    }
    if let Some(d) = &mut host.diagnostic
        && d.navigation
    {
        d.samples.push(serde_json::json!({"state":"navigation_cleanup","same_main_window":d.window_id.is_some() && d.window_id==host.window.as_ref().map(|w|w.id())}));
    }
    if let Some(c) = &host.capture {
        c.report()?;
    }
    if let Some(d) = &host.diagnostic {
        d.report()?;
    }
    if let Some(error) = host.error {
        return Err(error.into());
    }
    if host.diagnostic.as_ref().is_some_and(|d| d.tray) && !tray_created {
        return Err("Native tray diagnostic unavailable. See the tray registration report".into());
    }
    if host.capture.as_ref().is_some_and(|c| !c.saved) {
        return Err("No live application frame was captured".into());
    }
    if host
        .diagnostic
        .as_ref()
        .is_some_and(|d| d.phase != PHASES.len())
    {
        return Err("Runtime diagnostic ended before all phases completed".into());
    }
    Ok(())
}
