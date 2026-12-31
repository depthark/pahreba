//! Commands of a shell that sends the marks OSC 133: prompt (A), command (B), output (C), end (D).

use std::collections::VecDeque;

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line},
    term::cell::Flags,
    vte::ansi::{Handler, Hyperlink},
};

use crate::{clean::is_hidden, vt::Vt};

const MAX_BLOCKS: usize = 200;
/// Bytes of output kept for one command: the end of it.
const MAX_OUTPUT: usize = 64 * 1024;
/// Bytes kept for all commands together.
const MAX_TOTAL: usize = 1024 * 1024;
const MAX_COMMAND: usize = 8 * 1024;
/// How far above the cursor the typed command is looked for.
const MAX_COMMAND_LINES: i32 = 200;

/// One command as the shell marked it. All of it is foreign text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandBlock {
    pub command: String,
    /// The end of the output, at most 64 KB.
    pub output: String,
    pub exit: Option<i32>,
    pub done: bool,
}

/// Plain text of an output while it arrives. Redraws by cursor movement are not followed.
#[derive(Default)]
pub(crate) struct Capture {
    text: String,
    returned: bool,
}

impl Capture {
    pub(crate) fn push(&mut self, c: char) {
        if self.returned {
            // Text after a lone CR replaces the line: progress bars.
            let start = self.text.rfind('\n').map_or(0, |at| at + 1);
            self.text.truncate(start);
            self.returned = false;
        }
        if !is_hidden(c) {
            self.text.push(c);
        }
        if self.text.len() > 2 * MAX_OUTPUT {
            keep_end(&mut self.text);
        }
    }

    pub(crate) fn newline(&mut self) {
        self.returned = false;
        self.text.push('\n');
        if self.text.len() > 2 * MAX_OUTPUT {
            keep_end(&mut self.text);
        }
    }

    pub(crate) fn carriage_return(&mut self) {
        self.returned = true;
    }

    fn finish(mut self) -> String {
        keep_end(&mut self.text);
        self.text.shrink_to_fit();
        self.text
    }
}

fn keep_end(text: &mut String) {
    if text.len() > MAX_OUTPUT {
        let mut cut = text.len() - MAX_OUTPUT;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text.drain(..cut);
    }
}

#[derive(Default)]
pub(crate) struct Blocks {
    list: VecDeque<CommandBlock>,
    /// Number of the mark that the cells of the command being typed carry.
    mark: u64,
    typing: bool,
    running: Option<CommandBlock>,
}

impl Blocks {
    pub(crate) fn snapshot(&self, vt: &Vt) -> Vec<CommandBlock> {
        let mut blocks: Vec<_> = self.list.iter().cloned().collect();
        if let Some(mut running) = self.running.clone() {
            running.output = vt.capture.as_ref().map(|c| c.text.clone()).unwrap_or_default();
            keep_end(&mut running.output);
            blocks.push(running);
        }
        blocks
    }

    /// The body of an OSC 133, after `133;`.
    pub(crate) fn mark(&mut self, body: &str, vt: &mut Vt) {
        let mut fields = body.split(';');
        match fields.next() {
            Some("A") => self.finish(vt, None),
            Some("B") => {
                self.mark += 1;
                self.typing = true;
                // The command is found again by a link on every cell written from now on; a
                // redraw by the line editor or a scroll moves the link along with the text.
                Handler::set_hyperlink(&mut vt.term, Some(Hyperlink { id: Some(self.id()), uri: String::new() }));
            }
            Some("C") => {
                self.finish(vt, None);
                let command = if self.typing { self.typed(vt) } else { String::new() };
                self.stop_typing(vt);
                self.running = Some(CommandBlock { command, ..CommandBlock::default() });
                vt.capture = Some(Capture::default());
            }
            Some("D") => {
                self.stop_typing(vt);
                self.finish(vt, fields.next().and_then(|code| code.parse().ok()));
            }
            _ => {}
        }
    }

    fn id(&self) -> String {
        format!("pahreba-{}", self.mark)
    }

    fn stop_typing(&mut self, vt: &mut Vt) {
        if std::mem::take(&mut self.typing) {
            Handler::set_hyperlink(&mut vt.term, None);
        }
    }

    fn finish(&mut self, vt: &mut Vt, exit: Option<i32>) {
        let Some(mut block) = self.running.take() else { return };
        block.output = vt.capture.take().map(Capture::finish).unwrap_or_default();
        block.exit = exit;
        block.done = true;
        self.list.push_back(block);
        let mut total: usize = self.list.iter().map(|b| b.output.len() + b.command.len()).sum();
        while self.list.len() > MAX_BLOCKS || total > MAX_TOTAL {
            let Some(old) = self.list.pop_front() else { break };
            total -= old.output.len() + old.command.len();
        }
    }

    fn typed(&self, vt: &Vt) -> String {
        let id = self.id();
        let grid = vt.term.grid();
        let top = -i32::try_from(grid.history_size()).unwrap_or(i32::MAX);
        let cursor = grid.cursor.point.line.0;
        let mut lines = Vec::new();
        for line in (top.max(cursor - MAX_COMMAND_LINES)..=cursor).rev() {
            let row = &grid[Line(line)];
            let mut text = String::new();
            for column in 0..grid.columns() {
                let cell = &row[Column(column)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) || cell.hyperlink().is_none_or(|l| l.id() != id) {
                    continue;
                }
                text.push(cell.c);
                text.extend(cell.zerowidth().unwrap_or_default());
            }
            if text.is_empty() && !lines.is_empty() {
                break;
            }
            if !text.is_empty() {
                let wraps = row[Column(grid.columns() - 1)].flags.contains(Flags::WRAPLINE);
                lines.push((text, wraps));
            }
        }
        let mut command = String::new();
        for (text, wraps) in lines.into_iter().rev() {
            command.extend(text.chars().filter(|&c| !is_hidden(c)));
            if !wraps {
                command.truncate(command.trim_end().len());
                command.push('\n');
            }
        }
        command.truncate(command.trim_end().len());
        crate::clean::clean_lines(&command, MAX_COMMAND)
    }
}
