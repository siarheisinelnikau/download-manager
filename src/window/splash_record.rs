//! App-native recording of the frames actually presented during startup.
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

// The standard opening takes about 105 frames. Bound memory and capture time even
// if the host requests extra redraws.
const FRAME_LIMIT: usize = 128;

#[derive(Default)]
pub(super) struct Recording {
    first: Option<Instant>,
    frames: Vec<Frame>,
    complete: bool,
}

struct Frame {
    seconds: f64,
    pixels: Vec<u32>,
    size: (u32, u32),
    splash: bool,
}

impl Recording {
    pub(super) fn observe(&mut self, now: Instant, pixels: &[u32], size: (u32, u32), splash: bool) {
        if self.complete || self.frames.len() == FRAME_LIMIT {
            return;
        }
        let first = *self.first.get_or_insert(now);
        self.frames.push(Frame {
            seconds: (now - first).as_secs_f64(),
            pixels: pixels.to_vec(),
            size,
            splash,
        });
        self.complete = !splash;
    }

    pub(super) fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if !self.complete || !self.frames.first().is_some_and(|frame| frame.splash) {
            return Err("The recording did not contain both the splash and the ready view".into());
        }
        let mut output = BufWriter::new(File::create(path.with_extension("bgrx"))?);
        let mut frames = Vec::with_capacity(self.frames.len());
        for frame in &self.frames {
            // The supported Windows and Ubuntu packages are little-endian. The
            // retained CPU framebuffer is already in BGRX byte order.
            output.write_all(bytemuck::cast_slice(&frame.pixels))?;
            frames.push(serde_json::json!({
                "at_seconds": frame.seconds, "width": frame.size.0,
                "height": frame.size.1, "splash": frame.splash
            }));
        }
        output.flush()?;
        std::fs::write(
            path.with_extension("frames.json"),
            serde_json::to_vec_pretty(&frames)?,
        )?;
        Ok(())
    }
}
