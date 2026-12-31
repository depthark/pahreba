//! Plain text of the grid, for `capture`, search and screen readers.

use alacritty_terminal::{
    Term,
    grid::{Dimensions, Grid},
    index::{Column, Line},
    term::{TermMode, cell::Cell, cell::Flags},
};

use crate::{clean::is_hidden, vt::Replies};

/// Which lines `text` returns. A line is one line on the screen, joined where the terminal wrapped it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRange {
    /// Scrollback and screen.
    All,
    /// Only what is visible.
    Screen,
    /// The last lines of `All`, after trailing empty lines are gone.
    Last(usize),
}

/// Runs `look` on the primary screen and its scrollback, also while the alternate screen is shown.
pub(crate) fn with_primary<T>(term: &mut Term<Replies>, look: impl FnOnce(&Grid<Cell>) -> T) -> T {
    if !term.mode().contains(TermMode::ALT_SCREEN) {
        return look(term.grid());
    }
    // The grid only offers its active side: swap, look, swap back. Entering the alternate screen
    // clears it, so a copy of the screen (it has no scrollback) is put back afterwards.
    let alternate = term.grid().clone();
    term.swap_alt();
    let result = look(term.grid());
    term.swap_alt();
    *term.grid_mut() = alternate;
    result
}

pub(crate) fn text(term: &mut Term<Replies>, range: TextRange) -> String {
    let mut lines = Vec::new();
    if range != TextRange::Screen {
        with_primary(term, |grid| push_lines(grid, true, &mut lines));
    }
    if range == TextRange::Screen || term.mode().contains(TermMode::ALT_SCREEN) {
        push_lines(term.grid(), false, &mut lines);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if let TextRange::Last(count) = range {
        lines.drain(..lines.len().saturating_sub(count));
    }
    lines.iter().flat_map(|line| [line.as_str(), "\n"]).collect()
}

fn push_lines(grid: &Grid<Cell>, history: bool, lines: &mut Vec<String>) {
    let first = if history { -i32::try_from(grid.history_size()).unwrap_or(i32::MAX) } else { 0 };
    let last = i32::try_from(grid.screen_lines()).unwrap_or(i32::MAX);
    let mut line = String::new();
    for index in first..last {
        let row = &grid[Line(index)];
        for column in 0..grid.columns() {
            let cell = &row[Column(column)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let marks = cell.zerowidth().unwrap_or_default();
            line.extend(
                std::iter::once(&cell.c)
                    .chain(marks)
                    .map(|&c| if c == '\t' { ' ' } else { c })
                    .filter(|&c| !is_hidden(c)),
            );
        }
        let wraps = row[Column(grid.columns() - 1)].flags.contains(Flags::WRAPLINE) && index + 1 < last;
        if !wraps {
            line.truncate(line.trim_end_matches(' ').len());
            lines.push(std::mem::take(&mut line));
        }
    }
}
