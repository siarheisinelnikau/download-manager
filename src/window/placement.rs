//! Restores user window geometry in monitor work areas expressed in physical pixels.
use download_manager::storage;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    window::Window,
};

pub(super) type Point = (i32, i32);

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct NormalBounds {
    pub(super) position: Point,
    size: (f64, f64),
    maximized: bool,
}

impl NormalBounds {
    pub(super) fn with_maximized(self) -> Self {
        Self {
            maximized: true,
            ..self
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    pub(super) main: Option<NormalBounds>,
    pub(super) settings: Option<NormalBounds>,
    pub(super) popup: Option<Point>,
}

#[derive(Default)]
pub(super) struct Store {
    path: Option<PathBuf>,
    pub(super) saved: Saved,
    last_written: Saved,
}

impl Store {
    pub(super) fn open(directory: PathBuf) -> Self {
        let path = directory.join("window-placement.json");
        let saved = storage::read_json(&path, 8 * 1024).unwrap_or_default();
        Self {
            saved,
            last_written: saved,
            path: Some(path),
        }
    }

    pub(super) fn write(&mut self) {
        let Some(path) = self
            .path
            .as_ref()
            .filter(|_| self.saved != self.last_written)
        else {
            return;
        };
        match storage::atomic_json(path, &self.saved) {
            Ok(()) => self.last_written = self.saved,
            Err(error) => eprintln!("Cannot save window placement: {error:#}"),
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.path.is_some()
    }
}

#[derive(Clone, Copy, Debug)]
struct WorkArea {
    rect: (f64, f64, f64, f64),
    scale: f64,
}

impl WorkArea {
    fn distance(self, point: Point) -> f64 {
        let (left, top, right, bottom) = self.rect;
        let x = f64::from(point.0);
        let y = f64::from(point.1);
        (x - x.clamp(left, right)).hypot(y - y.clamp(top, bottom))
    }

    fn fit(
        self,
        corner: Point,
        size: (f64, f64),
        minimum: (f64, f64),
        frame: (f64, f64),
    ) -> (Point, PhysicalSize<u32>, PhysicalSize<u32>) {
        let (left, top, right, bottom) = self.rect;
        let usable = (
            (right - left - frame.0).max(1.),
            (bottom - top - frame.1).max(1.),
        );
        let min = (
            (minimum.0 * self.scale).min(usable.0),
            (minimum.1 * self.scale).min(usable.1),
        );
        let width = (size.0 * self.scale).clamp(min.0, usable.0).floor();
        let height = (size.1 * self.scale).clamp(min.1, usable.1).floor();
        let position = (
            f64::from(corner.0)
                .clamp(left, (right - width - frame.0).max(left))
                .round() as i32,
            f64::from(corner.1)
                .clamp(top, (bottom - height - frame.1).max(top))
                .round() as i32,
        );
        (
            position,
            PhysicalSize::new(width as u32, height as u32),
            PhysicalSize::new(min.0.floor() as u32, min.1.floor() as u32),
        )
    }

    fn center(self, size: (f64, f64)) -> Point {
        let (left, top, right, bottom) = self.rect;
        (
            ((left + right - size.0 * self.scale) * 0.5).round() as i32,
            ((top + bottom - size.1 * self.scale) * 0.5).round() as i32,
        )
    }
}

fn nearest(areas: &[WorkArea], position: Point) -> Option<WorkArea> {
    areas
        .iter()
        .copied()
        .min_by(|a, b| a.distance(position).total_cmp(&b.distance(position)))
}

fn areas(window: &Window) -> Vec<WorkArea> {
    #[cfg(target_os = "linux")]
    let desktop = linux_work_area(window);
    window
        .available_monitors()
        .filter_map(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            if size.width == 0 || size.height == 0 {
                return None;
            }
            let (x, y) = (f64::from(pos.x), f64::from(pos.y));
            let rect = (x, y, x + f64::from(size.width), y + f64::from(size.height));
            #[cfg(windows)]
            let rect = crate::tray::work_area(((rect.0 + rect.2) / 2., (rect.1 + rect.3) / 2.))
                .unwrap_or(rect);
            #[cfg(target_os = "linux")]
            let rect = desktop
                .and_then(|work| {
                    let shared = (
                        rect.0.max(work.0),
                        rect.1.max(work.1),
                        rect.2.min(work.2),
                        rect.3.min(work.3),
                    );
                    (shared.0 < shared.2 && shared.1 < shared.3).then_some(shared)
                })
                .unwrap_or(rect);
            Some(WorkArea {
                rect,
                scale: monitor.scale_factor(),
            })
        })
        .collect()
}

fn window_point(window: &Window) -> Option<Point> {
    window.outer_position().ok().map(|pos| (pos.x, pos.y))
}

pub(super) fn observed(window: &Window) -> Option<NormalBounds> {
    let pos = window_point(window)?;
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    if window.is_minimized() == Some(true)
        || window.is_visible() == Some(false)
        || window.is_maximized()
        || size.width < 220.
        || size.height < 160.
    {
        return None;
    }
    // Preserve a partly offscreen drag, but skip rectangles that cannot expose any title bar.
    let outer = window.outer_size();
    let usable = areas(window).iter().any(|area| {
        let (left, top, right, bottom) = area.rect;
        let x = f64::from(pos.0);
        let y = f64::from(pos.1);
        (x + f64::from(outer.width)).min(right) - x.max(left) >= 48.
            && (y + 40.).min(bottom) - y.max(top) >= 16.
    });
    usable.then_some(NormalBounds {
        position: pos,
        size: (size.width, size.height),
        maximized: false,
    })
}

pub(super) fn restore(
    window: &Window,
    saved: Option<NormalBounds>,
    default: (f64, f64),
    minimum: (f64, f64),
    anchor: Option<(f64, f64)>,
) {
    window.set_maximized(false);
    let valid = saved.filter(|bounds| {
        (220.0..=32768.).contains(&bounds.size.0) && (160.0..=32768.).contains(&bounds.size.1)
    });
    let size = valid.map_or(default, |v| v.size);
    let work_areas = areas(window);
    let reference = valid
        .map(|v| v.position)
        .or_else(|| anchor.map(|(x, y)| (x.round() as i32, y.round() as i32)))
        .or_else(|| window_point(window));
    let area = reference
        .and_then(|point| nearest(&work_areas, point))
        .or_else(|| work_areas.first().copied());
    let Some(area) = area else {
        window.set_min_inner_size(Some(LogicalSize::new(minimum.0, minimum.1)));
        let _ = window.request_inner_size(LogicalSize::new(size.0, size.1));
        return;
    };
    let inner = window.inner_size();
    let outer = window.outer_size();
    let estimated_frame = if window.is_decorated() {
        (16., 40.)
    } else {
        (0., 0.)
    };
    let frame = (
        f64::from(outer.width.saturating_sub(inner.width)).max(estimated_frame.0),
        f64::from(outer.height.saturating_sub(inner.height)).max(estimated_frame.1),
    );
    let corner = if let Some(bounds) = valid {
        bounds.position
    } else if let Some(click) = anchor {
        crate::tray::popup_origin(
            click,
            (size.0 * area.scale + frame.0, size.1 * area.scale + frame.1),
            area.rect,
        )
    } else {
        area.center(size)
    };
    let ((x, y), size, min) = area.fit(corner, size, minimum, frame);
    window.set_min_inner_size(Some(min.to_logical::<f64>(area.scale)));
    window.set_outer_position(PhysicalPosition::new(x, y));
    let _ = window.request_inner_size(size);
    window.set_maximized(valid.is_some_and(|bounds| bounds.maximized));
}

pub(super) fn place_popup(
    window: &Window,
    saved: Option<Point>,
    anchor: (f64, f64),
    wanted: (u32, u32),
) {
    let position = saved.unwrap_or((anchor.0.round() as i32, anchor.1.round() as i32));
    let work_areas = areas(window);
    let Some(area) = nearest(&work_areas, position) else {
        return;
    };
    let wanted = (f64::from(wanted.0), f64::from(wanted.1));
    let corner = saved.unwrap_or_else(|| {
        crate::tray::popup_origin(
            anchor,
            (wanted.0 * area.scale, wanted.1 * area.scale),
            area.rect,
        )
    });
    let ((x, y), size, _) = area.fit(corner, wanted, (240., 220.), (0., 0.));
    if window.inner_size() != size {
        let _ = window.request_inner_size(size);
    }
    if window_point(window) != Some((x, y)) {
        window.set_outer_position(PhysicalPosition::new(x, y));
    }
}

#[cfg(target_os = "linux")]
fn linux_work_area(window: &Window) -> Option<(f64, f64, f64, f64)> {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let handle = window.display_handle().ok()?;
    let RawDisplayHandle::Xlib(connection) = handle.as_raw() else {
        return None;
    };
    let display = connection.display?.as_ptr().cast();
    let xlib = x11_dl::xlib::Xlib::open().ok()?;
    // The Winit display is live here and read from its owning event-loop thread.
    let root = unsafe { (xlib.XRootWindow)(display, connection.screen) };
    let read = |property: &std::ffi::CStr, offset, length| {
        let mut data = std::ptr::null_mut();
        let (mut value_type, mut bits, mut count, mut after) = (0, 0, 0, 0);
        // Xlib returns a separately allocated array, with CARDINAL values padded to c_ulong.
        unsafe {
            let atom = (xlib.XInternAtom)(display, property.as_ptr(), 1);
            if atom == 0 {
                return None;
            }
            let status = (xlib.XGetWindowProperty)(
                display,
                root,
                atom,
                offset,
                length,
                0,
                x11_dl::xlib::XA_CARDINAL,
                &mut value_type,
                &mut bits,
                &mut count,
                &mut after,
                &mut data,
            );
            if data.is_null() {
                return None;
            }
            let values = (status == 0 && value_type == x11_dl::xlib::XA_CARDINAL && bits == 32)
                .then(|| {
                    std::slice::from_raw_parts(data.cast::<std::ffi::c_ulong>(), count as usize)
                        .to_vec()
                });
            (xlib.XFree)(data.cast());
            values
        }
    };
    let desktop = read(c"_NET_CURRENT_DESKTOP", 0, 1)
        .and_then(|v| v.first().copied())
        .filter(|&n| n <= 1024)
        .unwrap_or(0);
    let work = read(c"_NET_WORKAREA", (desktop * 4) as _, 4)?;
    let [x, y, width, height] = work[..] else {
        return None;
    };
    if width == 0 || height == 0 {
        return None;
    }
    // Some compositors expose negative coordinates in the lower 32 bits.
    let (x, y) = (f64::from(x as i32), f64::from(y as i32));
    Some((x, y, x + width as f64, y + height as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_negative_coordinates_and_refits_missing_monitor_geometry() {
        let left = WorkArea {
            rect: (-1920., 36., 0., 1080.),
            scale: 1.,
        };
        let right = WorkArea {
            rect: (0., 0., 2400., 1300.),
            scale: 1.5,
        };
        let point = (-1700, 10);
        let size = (960., 680.);
        let min = (760., 540.);
        let frame = (16., 48.);
        let (position, bounds, _) = nearest(&[left, right], point)
            .unwrap()
            .fit(point, size, min, frame);
        assert_eq!(position, (-1700, 36));
        assert_eq!(bounds, PhysicalSize::new(960, 680));
        let (position, bounds, _) = nearest(&[right], point)
            .unwrap()
            .fit(point, size, min, frame);
        assert_eq!(position, (0, 10));
        assert_eq!(bounds, PhysicalSize::new(1440, 1020));
    }

    #[test]
    fn clamps_minimum_and_title_to_a_smaller_work_area() {
        let work = WorkArea {
            rect: (0., 44., 710., 490.),
            scale: 1.25,
        };
        let (position, bounds, min) =
            work.fit((9000, 9000), (960., 680.), (760., 540.), (16., 40.));
        assert_eq!(position, (0, 44));
        assert_eq!(bounds, PhysicalSize::new(694, 406));
        assert_eq!(min, bounds);
    }
}
