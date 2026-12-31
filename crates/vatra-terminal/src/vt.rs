//! Everything the parser asks the grid to do goes through here, so that what a program may not do
//! (titles, colours, clipboard, links, reports of its own text) is simply not connected.

use std::sync::{Arc, Mutex, PoisonError};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    grid::Dimensions,
    index::Column,
    term::cell::Flags,
    vte::ansi::{
        Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, LineClearMode, Mode, PrivateMode,
        StandardCharset, TabulationClearMode,
    },
};
use unicode_width::UnicodeWidthChar;

/// Combining characters kept on one cell. Real text needs a few, an attack wants millions.
pub(crate) const MAX_COMBINING: usize = 8;

/// Answers of the grid to the program (cursor position and the like). Nothing in them was chosen
/// by the program except numbers that the grid itself computed.
#[derive(Clone, Default)]
pub(crate) struct Replies(Arc<Mutex<Vec<u8>>>);

impl Replies {
    pub(crate) fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl EventListener for Replies {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            let mut buffer = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            // A program that only asks and never reads must not grow this.
            if buffer.len() < 4096 {
                buffer.extend_from_slice(text.as_bytes());
            }
        }
    }
}

/// The grid and the few settings it keeps to itself, which a redraw needs.
pub(crate) struct Vt {
    pub(crate) term: Term<Replies>,
    pub(crate) active_charset: CharsetIndex,
    /// Scroll region as `(top, bottom)`, counted from 1. `None` is the whole screen.
    pub(crate) region: Option<(usize, usize)>,
    pub(crate) cursor_style: Option<CursorStyle>,
    pub(crate) keypad: bool,
    pub(crate) bell: bool,
    /// A full reset happened.
    pub(crate) reset: bool,
    /// Output of the running command, between the shell marks C and D.
    pub(crate) capture: Option<crate::blocks::Capture>,
}

impl Vt {
    pub(crate) fn new(term: Term<Replies>) -> Self {
        Self {
            term,
            active_charset: CharsetIndex::G0,
            region: None,
            cursor_style: None,
            keypad: false,
            bell: false,
            reset: false,
            capture: None,
        }
    }

    fn capture(&mut self, act: impl FnOnce(&mut crate::blocks::Capture)) {
        if let Some(capture) = self.capture.as_mut()
            && !self.term.mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN)
        {
            act(capture);
        }
    }

    /// Would one more combining character make a cell too heavy?
    fn combining_full(&self) -> bool {
        let grid = self.term.grid();
        let mut column = grid.cursor.point.column;
        if !grid.cursor.input_needs_wrap {
            column.0 = column.saturating_sub(1);
        }
        let line = grid.cursor.point.line;
        if column.0 < grid.columns() && grid[line][column].flags.contains(Flags::WIDE_CHAR_SPACER) {
            column = Column(column.saturating_sub(1));
        }
        grid[line][column].zerowidth().is_some_and(|marks| marks.len() >= MAX_COMBINING)
    }
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $kind:ty),*);)*) => {
        $(fn $name(&mut self, $($arg: $kind),*) { Handler::$name(&mut self.term, $($arg),*); })*
    };
}

impl Handler for Vt {
    forward! {
        goto(line: i32, col: usize);
        goto_line(line: i32);
        goto_col(col: usize);
        insert_blank(count: usize);
        move_up(count: usize);
        move_down(count: usize);
        identify_terminal(intermediate: Option<char>);
        device_status(arg: usize);
        move_forward(count: usize);
        move_backward(count: usize);
        move_down_and_cr(count: usize);
        move_up_and_cr(count: usize);
        put_tab(count: u16);
        backspace();
        substitute();
        set_horizontal_tabstop();
        scroll_up(count: usize);
        scroll_down(count: usize);
        insert_blank_lines(count: usize);
        delete_lines(count: usize);
        erase_chars(count: usize);
        delete_chars(count: usize);
        move_backward_tabs(count: u16);
        move_forward_tabs(count: u16);
        save_cursor_position();
        restore_cursor_position();
        clear_line(mode: LineClearMode);
        clear_screen(mode: ClearMode);
        clear_tabs(mode: TabulationClearMode);
        set_tabs(interval: u16);
        reverse_index();
        terminal_attribute(attr: Attr);
        set_mode(mode: Mode);
        unset_mode(mode: Mode);
        set_private_mode(mode: PrivateMode);
        unset_private_mode(mode: PrivateMode);
        decaln();
        text_area_size_chars();
    }

    fn input(&mut self, c: char) {
        if c.width() == Some(0) && self.combining_full() {
            return;
        }
        self.capture(|capture| capture.push(c));
        Handler::input(&mut self.term, c);
    }

    fn linefeed(&mut self) {
        self.capture(crate::blocks::Capture::newline);
        Handler::linefeed(&mut self.term);
    }

    fn newline(&mut self) {
        self.capture(crate::blocks::Capture::newline);
        Handler::newline(&mut self.term);
    }

    fn carriage_return(&mut self) {
        self.capture(crate::blocks::Capture::carriage_return);
        Handler::carriage_return(&mut self.term);
    }

    fn bell(&mut self) {
        self.bell = true;
    }

    fn reset_state(&mut self) {
        self.reset = true;
        self.active_charset = CharsetIndex::G0;
        self.region = None;
        self.cursor_style = None;
        self.keypad = false;
        Handler::reset_state(&mut self.term);
    }

    fn set_scrolling_region(&mut self, top: usize, bottom: Option<usize>) {
        let lines = self.term.screen_lines();
        let end = bottom.unwrap_or(lines);
        // The same condition as the grid uses to accept a region. It is kept as asked, so that
        // asking again gives the same, also where it lies outside the screen.
        if top < end {
            self.region = (top > 1 || end < lines).then_some((top, end));
        }
        Handler::set_scrolling_region(&mut self.term, top, bottom);
    }

    fn set_active_charset(&mut self, index: CharsetIndex) {
        self.active_charset = index;
        Handler::set_active_charset(&mut self.term, index);
    }

    fn configure_charset(&mut self, index: CharsetIndex, charset: StandardCharset) {
        Handler::configure_charset(&mut self.term, index, charset);
    }

    fn set_cursor_style(&mut self, style: Option<CursorStyle>) {
        self.cursor_style = style;
    }

    fn set_cursor_shape(&mut self, shape: CursorShape) {
        self.cursor_style = Some(CursorStyle { shape, blinking: self.cursor_style.is_some_and(|s| s.blinking) });
    }

    fn set_keypad_application_mode(&mut self) {
        self.keypad = true;
        Handler::set_keypad_application_mode(&mut self.term);
    }

    fn unset_keypad_application_mode(&mut self) {
        self.keypad = false;
        Handler::unset_keypad_application_mode(&mut self.term);
    }
}
