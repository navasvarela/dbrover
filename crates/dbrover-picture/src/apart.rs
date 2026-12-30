//! An SVG kept in a database's cell, drawn in a process of its own (`docs/value-viewers.md`,
//! "The image view").
//!
//! usvg and resvg draw an SVG with calls inside calls, and nothing in Rust recovers from a thread
//! that runs out of stack, nor can the app tell beforehand how much an SVG needs. So it starts
//! another process to draw it, and one that stops is a picture that can't be drawn.
//!
//! The process reads the SVG from its standard input until that closes. It answers on its
//! standard output, and with its exit code: [`DRAWN`] with the width and the height, four bytes
//! each, the least significant first, then the pixels; or [`REFUSED`] with why, as text.

use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::{Fonts, MAX_PIXELS, Pixels, svg_pixels};

const DRAWN: i32 = 0;
const REFUSED: i32 = 1;
const TOOK_TOO_LONG: i32 = 2;

/// How long an SVG may take to draw, far past what a large map or drawing needs. The process
/// ends itself then, so one never outlives the app by more.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// The stack an SVG is drawn on: its elements are drawn by calls inside calls, and the main
/// thread has as little as 1 MB, on Windows.
const STACK_BYTES: usize = 64 << 20;

const BYTES_PER_PIXEL: usize = 4;
const SIDE_BYTES: usize = size_of::<u32>();
const HEADER_BYTES: usize = 2 * SIDE_BYTES;

/// Why another process gave no pixels.
#[derive(Debug, thiserror::Error)]
pub enum ApartError {
    #[error("the process that draws SVGs can't be started: {0}")]
    Start(#[source] io::Error),
    #[error("the process that draws SVGs can't be read: {0}")]
    Read(#[source] io::Error),
    /// What the process said of the SVG.
    #[error("{0}")]
    Refused(String),
    #[error("it took longer than {} seconds to draw", TIME_LIMIT.as_secs())]
    TookTooLong,
    #[error("the process that draws SVGs stopped while drawing it")]
    Stopped,
}

/// Draws `svg` as [`svg_pixels`] does with the bundled fonts, in the process `command` starts,
/// which runs [`serve_svg`].
///
/// # Errors
///
/// [`ApartError`], whatever becomes of the process.
pub fn svg_pixels_apart(mut command: Command, svg: &str) -> Result<Pixels, ApartError> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Without it, Windows opens a console window for the process.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(ApartError::Start)?;
    let answer = ask(&mut child, svg);
    // Ends one whose answer couldn't be read; one that has answered is ending already.
    if answer.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(ApartError::Read)?;
    let answer = answer.map_err(ApartError::Read)?;
    match status.code() {
        Some(DRAWN) => pixels_of(answer).ok_or(ApartError::Stopped),
        Some(REFUSED) if !answer.is_empty() => Err(ApartError::Refused(
            String::from_utf8_lossy(&answer).into_owned(),
        )),
        Some(TOOK_TOO_LONG) => Err(ApartError::TookTooLong),
        _ => Err(ApartError::Stopped),
    }
}

/// Gives the process its SVG and reads what it answers. The process writes nothing until it has
/// read it all, so neither waits for the other.
fn ask(child: &mut Child, svg: &str) -> io::Result<Vec<u8>> {
    // Closed once written, which ends the SVG. A process that stopped before reading all of it
    // is told by its exit code.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(svg.as_bytes());
    }
    let mut answer = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let most = MAX_PIXELS * BYTES_PER_PIXEL as u64 + HEADER_BYTES as u64;
        stdout.take(most).read_to_end(&mut answer)?;
    }
    Ok(answer)
}

/// The pixels of an answer; `None` for one that isn't whole.
fn pixels_of(mut answer: Vec<u8>) -> Option<Pixels> {
    let (width, rest) = answer.split_first_chunk::<SIDE_BYTES>()?;
    let (height, rgba) = rest.split_first_chunk::<SIDE_BYTES>()?;
    let (width, height) = (u32::from_le_bytes(*width), u32::from_le_bytes(*height));
    let pixels = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    if pixels == 0 || pixels.checked_mul(BYTES_PER_PIXEL)? != rgba.len() {
        return None;
    }
    answer.drain(..HEADER_BYTES);
    Some(Pixels {
        width,
        height,
        rgba: answer,
    })
}

/// The process's side: draws the SVG on `input` and writes the answer to `output`. Returns the
/// code to exit with.
///
/// Ends the process itself when the SVG takes longer than it may.
pub fn serve_svg(mut input: impl Read, mut output: impl Write) -> i32 {
    thread::spawn(|| {
        thread::sleep(TIME_LIMIT);
        std::process::exit(TOOK_TOO_LONG);
    });
    let mut svg = String::new();
    let drawn = match input.read_to_string(&mut svg) {
        Ok(_) => draw(svg),
        Err(error) => Err(error.to_string()),
    };
    let (code, written) = match drawn {
        Ok(pixels) => (DRAWN, write_pixels(&pixels, &mut output)),
        Err(problem) => (REFUSED, output.write_all(problem.as_bytes())),
    };
    match written.and_then(|()| output.flush()) {
        Ok(()) => code,
        // Nobody reads the answer any more.
        Err(_) => REFUSED,
    }
}

fn draw(svg: String) -> Result<Pixels, String> {
    let drawing = thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || svg_pixels(&svg, &Fonts::bundled()).map_err(|error| error.to_string()))
        .map_err(|error| error.to_string())?;
    drawing
        .join()
        .unwrap_or_else(|_| Err("it can't be drawn".to_owned()))
}

fn write_pixels(pixels: &Pixels, output: &mut impl Write) -> io::Result<()> {
    output.write_all(&pixels.width.to_le_bytes())?;
    output.write_all(&pixels.height.to_le_bytes())?;
    output.write_all(&pixels.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2">
        <rect width="4" height="2" fill="#ff0000"/></svg>"##;

    #[test]
    fn an_answer_reads_back_as_the_pixels_drawn() {
        let mut written = Vec::new();
        assert_eq!(serve_svg(RED.as_bytes(), &mut written), DRAWN);
        let pixels = pixels_of(written).unwrap();
        assert_eq!(pixels, svg_pixels(RED, &Fonts::bundled()).unwrap());
    }

    #[test]
    fn says_why_text_that_isnt_svg_isnt_drawn() {
        let mut written = Vec::new();
        assert_eq!(serve_svg("<html/>".as_bytes(), &mut written), REFUSED);
        assert!(!written.is_empty());
        assert_eq!(serve_svg([0xff].as_slice(), &mut Vec::new()), REFUSED);
    }

    #[test]
    fn an_answer_that_isnt_whole_holds_no_pixels() {
        let header = |width: u32, height: u32| [width.to_le_bytes(), height.to_le_bytes()].concat();
        let answers = [
            Vec::new(),
            vec![1, 0, 0],
            header(0, 0),
            header(1, 1),
            [header(1, 1), vec![0; 5]].concat(),
            header(u32::MAX, u32::MAX),
        ];
        for answer in answers {
            assert_eq!(pixels_of(answer.clone()), None, "{answer:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_process_that_ends_without_pixels_is_an_error() {
        let ends = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            svg_pixels_apart(command, RED).unwrap_err()
        };
        assert!(matches!(ends("cat >/dev/null"), ApartError::Stopped));
        assert!(matches!(ends("exit 0"), ApartError::Stopped));
        assert!(matches!(ends("kill -9 $$"), ApartError::Stopped));
        assert!(matches!(ends("exit 2"), ApartError::TookTooLong));
        let refused = ends("cat >/dev/null; printf 'not an SVG'; exit 1");
        assert_eq!(refused.to_string(), "not an SVG");
        let missing = Command::new("/nowhere/dbrover");
        assert!(matches!(
            svg_pixels_apart(missing, RED),
            Err(ApartError::Start(_))
        ));
    }
}
