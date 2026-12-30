//! `dbrover draw-svg`: draws an SVG from a database's cell for the app, in a process of its own,
//! so one that can't be drawn ends that process and not the app (`docs/value-viewers.md`, "The
//! image view"). What the two say to each other is `dbrover_picture`'s.

use std::io;

use dbrover_picture::Pixels;

use crate::report_worker::limits;

/// The most memory the drawing may write to, on Linux: eight times what the largest picture
/// takes, since each group with an opacity, a mask or a filter is drawn on a picture of its own.
const MEMORY_LIMIT: u64 = 2 << 30;

/// Draws the SVG on standard input, and returns the process's exit code.
pub fn run() -> i32 {
    limits::limit_memory(Some(MEMORY_LIMIT));
    dbrover_picture::serve_svg(io::stdin().lock(), io::stdout().lock())
}

/// The pixels of `svg`, drawn by this program in another process.
///
/// # Errors
///
/// Why it couldn't be drawn.
#[cfg(not(test))]
pub fn svg_pixels(svg: &str) -> Result<Pixels, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("DbRover's own program can't be found: {error}"))?;
    let mut command = std::process::Command::new(executable);
    command.arg(crate::version::DRAW_SVG);
    dbrover_picture::svg_pixels_apart(command, svg)
        .inspect_err(|error| tracing::warn!("could not draw an SVG: {error}"))
        .map_err(|error| error.to_string())
}

/// The program that runs these tests has no `draw-svg`; `tests/draw_svg.rs` runs DbRover's.
#[cfg(test)]
pub fn svg_pixels(svg: &str) -> Result<Pixels, String> {
    dbrover_picture::svg_pixels(svg, &dbrover_picture::Fonts::bundled())
        .map_err(|error| error.to_string())
}
