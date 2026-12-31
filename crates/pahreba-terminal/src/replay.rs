//! Bytes that draw the whole terminal again: scrollback, screen, cursor and modes.

use std::fmt::Write;

use alacritty_terminal::{
    grid::{Cursor, Dimensions, Grid, Row},
    index::{Column, Line},
    term::{
        TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{CharsetIndex, Color, CursorShape, NamedColor, StandardCharset},
};

use crate::{text::with_primary, vt::Vt};

/// Places where a client may write a line of its own above the screen. Terminals skip over an OSC
/// they do not know. `ABOVE`: a line here pushes the screen down by one, which its empty last line
/// allows. `WITHIN`: the screen is full, so the line takes the place of the oldest one, which moves
/// up into the scrollback. `SPARE` stands before the empty last line, which is then left out.
const ABOVE: &[u8] = b"\x1b]7999;above\x1b\\";
const WITHIN: &[u8] = b"\x1b]7999;within\x1b\\";
const SPARE: &[u8] = b"\x1b]7999;spare\x1b\\\r\n";

/// `screen`, the data of a `SessionEvent::Screen`, with `line` shown above the terminal. `line` is
/// plain text of the caller, and `height` the rows that it takes.
#[must_use]
pub fn with_line(screen: &[u8], line: &str, height: usize) -> Vec<u8> {
    let find = |within: &[u8], mark: &[u8]| within.windows(mark.len()).position(|part| part == mark);
    let line = format!("{line}\r\n").into_bytes();
    let (at, pushed) = match (find(screen, ABOVE), find(screen, WITHIN)) {
        (Some(at), _) => (at, true),
        (None, Some(at)) => (at, false),
        (None, None) => (0, false),
    };
    let mut out = screen.to_vec();
    out.splice(at..at, line);
    if pushed {
        if let Some(at) = find(&out, SPARE) {
            out.drain(at..at + SPARE.len());
        }
        // The cursor was placed by its line in the session, which is now lower here.
        let _ = std::io::Write::write_fmt(&mut out, format_args!("\x1b[{}B", height.max(1)));
    }
    out
}

/// What a new, empty terminal of the same size has to be sent to look and behave like this one.
/// The title is left out. Empty rows at the end are not sent when nothing has scrolled away, so that
/// a screen reader does not read them one by one.
pub(crate) fn replay(vt: &mut Vt) -> Vec<u8> {
    let alternate = vt.term.mode().contains(TermMode::ALT_SCREEN);
    let mut out = String::new();
    let primary = with_primary(&mut vt.term, |grid| {
        let first = -i32::try_from(grid.history_size()).unwrap_or(i32::MAX);
        rows(&mut out, grid, first, !alternate);
        if alternate {
            saved_cursor(&mut out, grid);
            place(&mut out, grid, &grid.cursor, Reach::default());
        }
        grid.cursor.clone()
    });
    if alternate {
        // Entering copies the cursor of the primary screen, which is in place now.
        charsets(&mut out, &primary);
        out.push_str("\x1b[?1049h");
        charsets(&mut out, &Cursor::default());
        out.push_str("\x1b[0m\x1b[H\x1b[2J");
        rows(&mut out, vt.term.grid(), 0, true);
    }
    // The saved cursor first: it is an absolute position. The scroll region only after the text,
    // which it would stop from scrolling.
    saved_cursor(&mut out, vt.term.grid());
    let reach = region(&mut out, vt);
    place(&mut out, vt.term.grid(), &vt.term.grid().cursor, reach);
    settings(&mut out, vt);
    out.into_bytes()
}

/// The lines the cursor can be sent to: all of them, or with origin mode those of the region.
#[derive(Clone, Copy)]
struct Reach {
    /// Positions are counted from this line.
    top: i32,
    bottom: i32,
}

impl Default for Reach {
    fn default() -> Self {
        Self { top: 0, bottom: i32::MAX }
    }
}

/// Sets scroll region and origin mode.
fn region(out: &mut String, vt: &Vt) -> Reach {
    if let Some((top, bottom)) = vt.region {
        let _ = write!(out, "\x1b[{top};{bottom}r");
    }
    if !vt.term.mode().contains(TermMode::ORIGIN) {
        return Reach::default();
    }
    out.push_str("\x1b[?6h");
    let line = |n: usize| i32::try_from(n).unwrap_or(i32::MAX) - 1;
    vt.region.map_or_else(Reach::default, |(top, bottom)| Reach { top: line(top), bottom: line(bottom) })
}

/// Draws rows one under the other. A wrapped row is filled to its end and the next character makes
/// the receiving terminal wrap, so that it knows the two belong together. In the part that is seen
/// (`seen`) the places for a client's own line are marked.
fn rows(out: &mut String, grid: &Grid<Cell>, first: i32, seen: bool) {
    let last = i32::try_from(grid.screen_lines()).unwrap_or(i32::MAX) - 1;
    let columns = grid.columns();
    let cursor = grid.cursor.point.line.0.clamp(0, last);
    let empty = |index: i32| {
        let continues = index > first && grid[Line(index - 1)][Column(columns - 1)].flags.contains(Flags::WRAPLINE);
        !continues && (0..columns).all(|column| is_blank(&grid[Line(index)][Column(column)]))
    };
    let history = first < 0;
    let spare = cursor < last && empty(last);
    let stop = if history { last } else { (cursor + 1..=last).rev().find(|&index| !empty(index)).unwrap_or(cursor) };
    let mut unmarked = seen;
    let mut wrapped = false;
    for index in first..=stop {
        if unmarked && spare && index == 0 {
            push_mark(out, ABOVE);
            unmarked = false;
        }
        let row = &grid[Line(index)];
        let wraps = index < last && row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
        let mut end =
            if wraps { columns } else { (0..columns).rev().find(|&c| !is_blank(&row[Column(c)])).map_or(0, |c| c + 1) };
        // Something has to be written for the wrap to happen.
        if wrapped {
            end = end.max(1);
        }
        let mut style = Style::default();
        for column in 0..end {
            let cell = &row[Column(column)];
            if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) && column + 1 == columns && wraps {
                // Written by the receiver itself when the wide character below does not fit.
                let below = &grid[Line(index + 1)];
                if below[Column(0)].flags.contains(Flags::WIDE_CHAR)
                    && below[Column(1)].flags.contains(Flags::WIDE_CHAR_SPACER)
                {
                    continue;
                }
            }
            style.change_to(out, cell);
            put(out, printed(row, column, columns));
        }
        if style != Style::default() {
            out.push_str("\x1b[0m");
        }
        if !wraps {
            // A line scrolled in by a wrap has the colour of the text that wrapped.
            if wrapped && end < columns {
                out.push_str("\x1b[K");
            }
            if index < stop {
                if seen && spare && history && index + 1 == last {
                    push_mark(out, SPARE);
                } else {
                    out.push_str("\r\n");
                }
                if unmarked && index >= 0 {
                    push_mark(out, WITHIN);
                    unmarked = false;
                }
            }
        }
        wrapped = wraps;
    }
}

fn push_mark(out: &mut String, mark: &[u8]) {
    out.push_str(&String::from_utf8_lossy(mark));
}

/// What to print for a cell, if anything. Halves of a wide character that lost their other half
/// become spaces, because no terminal can be told to make them.
enum Print<'a> {
    Nothing,
    Space,
    Cell(&'a Cell),
}

fn printed(row: &Row<Cell>, column: usize, columns: usize) -> Print<'_> {
    let cell = &row[Column(column)];
    let before = column.checked_sub(1).map(|c| &row[Column(c)]);
    let after = (column + 1 < columns).then(|| &row[Column(column + 1)]);
    if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
        let paired = before.is_some_and(|b| b.flags.contains(Flags::WIDE_CHAR));
        return if paired { Print::Nothing } else { Print::Space };
    }
    if cell.flags.contains(Flags::WIDE_CHAR) && !after.is_some_and(|a| a.flags.contains(Flags::WIDE_CHAR_SPACER)) {
        return Print::Space;
    }
    Print::Cell(cell)
}

fn put(out: &mut String, print: Print) {
    match print {
        Print::Nothing => {}
        Print::Space => out.push(' '),
        Print::Cell(cell) => {
            // A tab is stored in the cell it started in; it looks like a space.
            out.push(if cell.c == '\t' { ' ' } else { cell.c });
            out.extend(cell.zerowidth().unwrap_or_default());
        }
    }
}

fn is_blank(cell: &Cell) -> bool {
    let visible = Flags::INVERSE
        | Flags::ALL_UNDERLINES
        | Flags::STRIKEOUT
        | Flags::BOLD
        | Flags::DIM
        | Flags::ITALIC
        | Flags::HIDDEN;
    let halves = Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
    (cell.c == ' ' || cell.c == '\t')
        && cell.fg == Color::Named(NamedColor::Foreground)
        && cell.bg == Color::Named(NamedColor::Background)
        && !cell.flags.intersects(visible | halves)
        && cell.zerowidth().is_none_or(<[char]>::is_empty)
}

/// Colours and attributes as they are written.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    flags: Flags,
    fg: Color,
    bg: Color,
    underline: Option<Color>,
}

impl Default for Style {
    fn default() -> Self {
        Self::of(&Cell::default())
    }
}

const ATTRIBUTES: [(Flags, &str); 11] = [
    (Flags::BOLD, "1"),
    (Flags::DIM, "2"),
    (Flags::ITALIC, "3"),
    (Flags::UNDERLINE, "4"),
    (Flags::DOUBLE_UNDERLINE, "4:2"),
    (Flags::UNDERCURL, "4:3"),
    (Flags::DOTTED_UNDERLINE, "4:4"),
    (Flags::DASHED_UNDERLINE, "4:5"),
    (Flags::INVERSE, "7"),
    (Flags::HIDDEN, "8"),
    (Flags::STRIKEOUT, "9"),
];

impl Style {
    fn of(cell: &Cell) -> Self {
        let attributes = ATTRIBUTES.iter().fold(Flags::empty(), |all, (flag, _)| all | *flag);
        Self { flags: cell.flags & attributes, fg: cell.fg, bg: cell.bg, underline: cell.underline_color() }
    }

    fn change_to(&mut self, out: &mut String, cell: &Cell) {
        let next = Self::of(cell);
        if next != *self {
            next.write(out);
            *self = next;
        }
    }

    /// The whole style, starting from nothing.
    fn write(self, out: &mut String) {
        out.push_str("\x1b[0");
        for (flag, code) in ATTRIBUTES {
            if self.flags.contains(flag) {
                out.push(';');
                out.push_str(code);
            }
        }
        colour(out, self.fg, 30);
        colour(out, self.bg, 40);
        match self.underline {
            Some(Color::Indexed(n)) => _ = write!(out, ";58;5;{n}"),
            Some(Color::Spec(c)) => _ = write!(out, ";58;2;{};{};{}", c.r, c.g, c.b),
            _ => {}
        }
        out.push('m');
    }
}

/// `base` is 30 for the text and 40 for the background.
fn colour(out: &mut String, colour: Color, base: u16) {
    // Writing into a String cannot fail.
    let _ = match colour {
        Color::Named(name) => {
            let n = name as u16;
            match n {
                0..8 => write!(out, ";{}", base + n),
                8..16 => write!(out, ";{}", base + 60 + n - 8),
                _ => Ok(()),
            }
        }
        Color::Indexed(n) => write!(out, ";{};5;{n}", base + 8),
        Color::Spec(c) => write!(out, ";{};2;{};{};{}", base + 8, c.r, c.g, c.b),
    };
}

fn move_to(out: &mut String, line: i32, column: usize) {
    let _ = write!(out, "\x1b[{};{}H", line + 1, column + 1);
}

fn saved_cursor(out: &mut String, grid: &Grid<Cell>) {
    if grid.saved_cursor != Cursor::default() {
        place(out, grid, &grid.saved_cursor, Reach::default());
        charsets(out, &grid.saved_cursor);
        out.push_str("\x1b7");
        charsets(out, &Cursor::default());
    }
}

/// Puts the cursor where it was, with the style that the next text gets.
fn place(out: &mut String, grid: &Grid<Cell>, cursor: &Cursor<Cell>, reach: Reach) {
    let top = reach.top;
    let line = cursor.point.line.0.clamp(0, i32::try_from(grid.screen_lines()).unwrap_or(1) - 1);
    let columns = grid.columns();
    let column = cursor.point.column.0.min(columns - 1);
    move_to(out, (line - top).max(0), column);
    // After a resize the flag can be left on a cursor that is not at the end; nothing to do then.
    // Outside the region with origin mode, the cell cannot be reached and must not be overwritten.
    if cursor.input_needs_wrap && column + 1 == columns && (top..=reach.bottom).contains(&line) {
        // Waiting to wrap cannot be asked for: print the last character again.
        let row = &grid[Line(line)];
        let mut at = column;
        let spacer = row[Column(at)].flags.contains(Flags::WIDE_CHAR_SPACER);
        if spacer && at > 0 && row[Column(at - 1)].flags.contains(Flags::WIDE_CHAR) {
            at -= 1;
        }
        move_to(out, (line - top).max(0), at);
        let cell = &row[Column(at)];
        Style::of(cell).write(out);
        put(out, printed(row, at, columns));
    }
    Style::of(&cursor.template).write(out);
}

fn charsets(out: &mut String, cursor: &Cursor<Cell>) {
    let all = [CharsetIndex::G0, CharsetIndex::G1, CharsetIndex::G2, CharsetIndex::G3];
    for (index, introducer) in all.into_iter().zip(['(', ')', '*', '+']) {
        let name = match cursor.charsets[index] {
            StandardCharset::Ascii => 'B',
            StandardCharset::SpecialCharacterAndLineDrawing => '0',
        };
        let _ = write!(out, "\x1b{introducer}{name}");
    }
}

/// Modes that start off, with the sequence that turns each on.
const SWITCHED_ON: [(TermMode, &str); 11] = [
    (TermMode::APP_CURSOR, "\x1b[?1h"),
    (TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000h"),
    (TermMode::MOUSE_DRAG, "\x1b[?1002h"),
    (TermMode::MOUSE_MOTION, "\x1b[?1003h"),
    (TermMode::FOCUS_IN_OUT, "\x1b[?1004h"),
    (TermMode::UTF8_MOUSE, "\x1b[?1005h"),
    (TermMode::SGR_MOUSE, "\x1b[?1006h"),
    (TermMode::BRACKETED_PASTE, "\x1b[?2004h"),
    (TermMode::LINE_FEED_NEW_LINE, "\x1b[20h"),
    (TermMode::INSERT, "\x1b[4h"),
    (TermMode::APP_KEYPAD, "\x1b="),
];

/// Modes that start on, with the sequence that turns each off.
const SWITCHED_OFF: [(TermMode, &str); 4] = [
    (TermMode::SHOW_CURSOR, "\x1b[?25l"),
    (TermMode::LINE_WRAP, "\x1b[?7l"),
    (TermMode::ALTERNATE_SCROLL, "\x1b[?1007l"),
    (TermMode::URGENCY_HINTS, "\x1b[?1042l"),
];

/// What is left: character sets, cursor shape and modes.
fn settings(out: &mut String, vt: &Vt) {
    let mode = *vt.term.mode();
    charsets(out, &vt.term.grid().cursor);
    if vt.active_charset == CharsetIndex::G1 {
        out.push('\x0e');
    }
    for (flag, sequence) in SWITCHED_ON {
        if mode.contains(flag) {
            out.push_str(sequence);
        }
    }
    for (flag, sequence) in SWITCHED_OFF {
        if !mode.contains(flag) {
            out.push_str(sequence);
        }
    }
    if let Some(style) = vt.cursor_style {
        let shape = match style.shape {
            CursorShape::Underline => 4,
            CursorShape::Beam => 6,
            _ => 2,
        };
        let _ = write!(out, "\x1b[{} q", shape - u8::from(style.blinking));
    }
}
