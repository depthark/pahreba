//! The screen of a terminal: drawn again, attacked, and read as text.
#![allow(clippy::unwrap_used)]

use std::{
    fmt::Write,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    grid::{Cursor, Dimensions, Grid},
    index::{Column, Line},
    term::{
        TermMode,
        cell::{Cell, Flags},
    },
};
use pahreba_contracts::SessionState;

use crate::{
    StatusRules,
    emulator::Emulator,
    replay::replay,
    resume::{Resume, mac_of},
    text::{TextRange, text, with_primary},
    vt::MAX_COMBINING,
};

const TOKEN: &str = "test-token-test-token-1";

fn emulator(cols: u16, rows: u16) -> Emulator {
    Emulator::new(cols, rows, 1 << 20, StatusRules::default(), Resume::new(Some(TOKEN.into()), "/w".into()))
}

fn fed(cols: u16, rows: u16, input: &str) -> Emulator {
    let mut emulator = emulator(cols, rows);
    emulator.feed(input.as_bytes());
    emulator
}

fn screen_text(emulator: &mut Emulator) -> String {
    text(&mut emulator.vt().term, TextRange::All)
}

// What two terminals must have in common to look and behave the same.

fn style(cell: &Cell) -> String {
    let flags =
        cell.flags - (Flags::WRAPLINE | Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
    // The colour of an underline that is not there cannot be seen.
    let underline = cell.underline_color().filter(|_| flags.intersects(Flags::ALL_UNDERLINES));
    format!("{:?}/{:?}/{:?}/{underline:?}", cell.fg, cell.bg, flags)
}

fn grid_state(grid: &Grid<Cell>, first: i32) -> Vec<String> {
    let (columns, lines) = (grid.columns(), i32::try_from(grid.screen_lines()).unwrap());
    (first..lines)
        .map(|index| {
            let row = &grid[Line(index)];
            let mut out = String::new();
            // A cursor waiting to wrap is drawn by printing its cell again, which forgets that the line
            // had wrapped there before. It takes a restored cursor to get into that state.
            let waiting =
                [&grid.cursor, &grid.saved_cursor].iter().any(|c| waits_to_wrap(grid, c) && c.point.line.0 == index);
            // The filler before a wide character that did not fit is made by the receiving terminal,
            // in the colours of that character. After a reflow ours may have other colours.
            let filler = index + 1 < lines
                && grid[Line(index + 1)][Column(0)].flags.contains(Flags::WIDE_CHAR)
                && grid[Line(index + 1)][Column(1)].flags.contains(Flags::WIDE_CHAR_SPACER);
            for column in 0..columns {
                let cell = &row[Column(column)];
                let spacer = cell.flags.contains(Flags::WIDE_CHAR_SPACER);
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                let paired_spacer = spacer && column > 0 && row[Column(column - 1)].flags.contains(Flags::WIDE_CHAR);
                let paired_wide =
                    wide && column + 1 < columns && row[Column(column + 1)].flags.contains(Flags::WIDE_CHAR_SPACER);
                if filler && !waiting && column + 1 == columns && cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                    out.push_str("|~");
                    continue;
                }
                if paired_spacer {
                    out.push_str("|>");
                    continue;
                }
                let orphan = spacer || (wide && !paired_wide);
                let c = if orphan || cell.c == '\t' { ' ' } else { cell.c };
                let marks = if orphan { None } else { cell.zerowidth() };
                let _ = write!(
                    out,
                    "|{c}{:?}{} {}",
                    marks.unwrap_or_default(),
                    if paired_wide { "W" } else { "" },
                    style(cell)
                );
            }
            let wraps = !waiting && index + 1 < lines && row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
            format!("{out}{}", if wraps { " wraps" } else { "" })
        })
        .collect()
}

fn cursor_state(grid: &Grid<Cell>, cursor: &Cursor<Cell>, inside: (i32, i32)) -> String {
    let bottom = i32::try_from(grid.screen_lines()).unwrap() - 1;
    let line = cursor.point.line.0.clamp(0, bottom).clamp(inside.0, inside.1.min(bottom));
    let column = cursor.point.column.0.min(grid.columns() - 1);
    format!("{line},{column} {} {:?}", style(&cursor.template), cursor.charsets)
}

/// A reflow can leave the flag on a cursor that is not at the end of its line; that is not copied.
fn waits_to_wrap(grid: &Grid<Cell>, cursor: &Cursor<Cell>) -> bool {
    cursor.input_needs_wrap && cursor.point.column.0 + 1 == grid.columns()
}

fn state(emulator: &mut Emulator) -> Vec<String> {
    let vt = emulator.vt();
    // With origin mode a cursor can be outside the region only by restoring it from before. No sequence
    // puts it back there without losing the saved cursor, so such a cursor moves into the region.
    let lines = vt.term.screen_lines();
    let region = vt.region.filter(|_| vt.term.mode().contains(TermMode::ORIGIN)).unwrap_or((1, lines));
    let last = i32::try_from(region.1.min(lines)).unwrap() - 1;
    let top = i32::try_from((region.0 - 1).min(lines - 1)).unwrap();
    let inside = (top, last.max(top));
    let reach = (i32::try_from(region.0).unwrap() - 1, i32::try_from(region.1).unwrap() - 1);
    let alternate = vt.term.mode().contains(TermMode::ALT_SCREEN);
    let mut all = with_primary(&mut vt.term, |grid| {
        let mut all = grid_state(grid, -i32::try_from(grid.history_size()).unwrap());
        let (inside, reach) = if alternate { ((0, i32::MAX), (0, i32::MAX)) } else { (inside, reach) };
        all.push(format!(
            "primary {} {}",
            cursor_state(grid, &grid.cursor, inside),
            waits_to_wrap(grid, &grid.cursor) && (reach.0..=reach.1).contains(&grid.cursor.point.line.0)
        ));
        all
    });
    let grid = vt.term.grid();
    if vt.term.mode().contains(TermMode::ALT_SCREEN) {
        all.extend(grid_state(grid, 0));
        all.push(format!(
            "alternate {} {}",
            cursor_state(grid, &grid.cursor, inside),
            waits_to_wrap(grid, &grid.cursor) && (reach.0..=reach.1).contains(&grid.cursor.point.line.0)
        ));
    }
    all.push(format!("saved {}", cursor_state(grid, &grid.saved_cursor, (0, i32::MAX))));
    all.push(format!("{:?} {:?} {:?} {:?}", vt.term.mode(), vt.region, vt.cursor_style, vt.active_charset));
    all
}

/// Draws a terminal again into an empty one and compares the two.
fn assert_redrawn(original: &mut Emulator, context: &str) {
    let (cols, rows) = original.size();
    let bytes = replay(original.vt());
    let mut copy = emulator(cols, rows);
    copy.feed(&bytes);
    let (want, got) = (state(original), state(&mut copy));
    for (line, (w, g)) in want.iter().zip(&got).enumerate() {
        let differs: Vec<_> = w.split('|').zip(g.split('|')).enumerate().filter(|(_, (a, b))| a != b).take(3).collect();
        assert!(
            w == g,
            "{context}: line {line} of {cols}x{rows}, cells {differs:?}; replay {:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
    assert_eq!(want.len(), got.len(), "{context}: {:?}", String::from_utf8_lossy(&bytes));
}

/// xorshift: repeatable without a dependency.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const PIECES: &[&str] = &[
    "a",
    "hello ",
    "x = 1;",
    "ľščťžýáíé",
    "Ž",
    "日本語",
    "漢",
    "👩\u{200d}💻",
    "🙂",
    "e\u{301}",
    "\u{301}",
    " ",
    "    ",
    "\r\n",
    "\r\n",
    "\r\n",
    "\n",
    "\r",
    "\t",
    "\x08",
    "\x1b[0m",
    "\x1b[1m",
    "\x1b[2;3m",
    "\x1b[4:3m",
    "\x1b[7m",
    "\x1b[8;9m",
    "\x1b[31;44m",
    "\x1b[92;103m",
    "\x1b[38;5;200m",
    "\x1b[48;2;1;2;3m",
    "\x1b[58;5;9m",
    "\x1b[39;49m",
    "\x1b[K",
    "\x1b[1K",
    "\x1b[J",
    "\x1b[2J",
    "\x1b[3J",
    "\x1b[A",
    "\x1b[3B",
    "\x1b[5C",
    "\x1b[2D",
    "\x1b[H",
    "\x1b[2;3H",
    "\x1b[99;99H",
    "\x1b[3@",
    "\x1b[2P",
    "\x1b[4X",
    "\x1b[2L",
    "\x1b[M",
    "\x1b[S",
    "\x1b[2T",
    "\x1b[7b",
    "\x1bM",
    "\x1bD",
    "\x1b7",
    "\x1b8",
    "\x1b#8",
    "\x1bc",
];
const SETTINGS: &[&str] = &[
    "\x1b[?1049h",
    "\x1b[?1049l",
    "\x1b[2;5r",
    "\x1b[r",
    "\x1b[?6h",
    "\x1b[?6l",
    "\x1b[?7l",
    "\x1b[?7h",
    "\x1b[4h",
    "\x1b[4l",
    "\x1b[?25l",
    "\x1b[?25h",
    "\x1b[?1h",
    "\x1b=",
    "\x1b>",
    "\x1b[?1000h",
    "\x1b[?1002h",
    "\x1b[?1003l",
    "\x1b[?1006h",
    "\x1b[?2004h",
    "\x1b[?2004l",
    "\x1b[?1004h",
    "\x1b[3 q",
    "\x1b(0",
    "\x1b(B",
    "\x1b)0",
    "\x0e",
    "\x0f",
    "\x1b[20h",
];

#[test]
fn random_output_is_drawn_again_the_same() {
    for seed in 1..1500u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        // From 4: on narrower ones, redrawing a cursor that waits on a wide character touches the line above.
        let cols = u16::try_from(4 + random.below(20)).unwrap();
        let rows = u16::try_from(1 + random.below(8)).unwrap();
        let mut original = emulator(cols, rows);
        let mut input = String::new();
        for _ in 0..random.below(200) {
            let from = if random.below(8) == 0 { SETTINGS } else { PIECES };
            input.push_str(random.pick(from));
        }
        original.feed(input.as_bytes());
        assert_redrawn(&mut original, &format!("seed {seed}, input {input:?}"));
    }
}

#[test]
fn a_resized_terminal_is_drawn_again_the_same() {
    for seed in 1..300u64 {
        let mut random = Random(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mut original = emulator(20, 5);
        for _ in 0..3 {
            let input: String = (0..80).map(|_| random.pick(PIECES)).collect();
            original.feed(input.as_bytes());
            original.resize(u16::try_from(4 + random.below(30)).unwrap(), u16::try_from(1 + random.below(10)).unwrap());
        }
        assert_redrawn(&mut original, &format!("seed {seed}"));
    }
}

#[test]
fn narrowing_and_widening_reflows_lines() {
    let mut emulator = fed(20, 4, "one two three four five\r\nshort\r\n");
    emulator.resize(8, 4);
    assert_eq!(screen_text(&mut emulator), "one two three four five\nshort\n");
    emulator.resize(40, 4);
    assert_eq!(screen_text(&mut emulator), "one two three four five\nshort\n");
}

#[test]
fn a_full_screen_program_leaves_the_shell_as_it_was() {
    let shell = "\x1b[32m$\x1b[0m less file\r\n";
    let editor = "\x1b[?1049h\x1b[?1h\x1b=\x1b[1;4r\x1b[H\x1b[2Jfile contents\r\n~\r\n\x1b[7m-- END --\x1b[0m\x1b[2;1H";
    let mut emulator = fed(30, 5, &format!("{shell}{editor}"));
    assert_redrawn(&mut emulator, "inside");
    let mut copy = fed(30, 5, &String::from_utf8(replay(emulator.vt())).unwrap());
    for terminal in [&mut emulator, &mut copy] {
        assert!(text(&mut terminal.vt().term, TextRange::Screen).starts_with("file contents\n~\n-- END --"));
        terminal.feed(b"\x1b[r\x1b[?1l\x1b>\x1b[?1049l");
        assert_eq!(screen_text(terminal), "$ less file\n");
    }
    assert_eq!(state(&mut emulator), state(&mut copy));
}

#[test]
fn text_is_plain_and_can_be_cut() {
    let mut emulator = fed(
        10,
        3,
        "\x1b[31mred\x1b[0m\ttab\r\na long line that wraps\r\nŽltý kôň 日本\x1b]0;t\x07\r\n\u{202e}x\r\n\r\n",
    );
    assert_eq!(screen_text(&mut emulator), "red     tab\na long line that wraps\nŽltý kôň 日本\nx\n");
    assert_eq!(text(&mut emulator.vt().term, TextRange::Last(2)), "Žltý kôň 日本\nx\n");
}

#[test]
fn characters_split_between_pieces_are_whole() {
    let input = "Žltý kôň 👩\u{200d}💻 日本\x1b[31m!\x1b]0;názov\x1b\\";
    let mut whole = fed(40, 3, input);
    for size in 1..6 {
        let mut split = emulator(40, 3);
        let client: Vec<u8> = input.as_bytes().chunks(size).flat_map(|piece| split.feed(piece).client).collect();
        assert_eq!(state(&mut split), state(&mut whole), "{size}");
        assert_eq!(split.shown().title.as_deref(), Some("názov"));
        let mut viewer = emulator(40, 3);
        viewer.feed(&client);
        assert_eq!(state(&mut viewer), state(&mut whole), "what clients got, {size}");
    }
}

#[test]
fn nothing_the_program_wrote_is_typed_back_to_it() {
    let asked = "\x1b]0;rm -rf /\x07\x1b[21t\x1b[20t\x1bP$qm\x1b\\\x1bP+q544e\x1b\\\x1b]52;c;?\x07\x1b]52;c;ZXZpbA==\x07\
                 \x1b]10;?\x07\x1b]4;1;?\x07\x1b_Gi=1,a=q;\x1b\\\x05\x1b[?u\x1b[>q\x1b[x\u{9b}21t\u{9d}52;c;?\x07\u{90}$qm\u{9c}";
    let fed = emulator(80, 24).feed(asked.as_bytes());
    assert_eq!(String::from_utf8_lossy(&fed.reply), "");
    let client = String::from_utf8(fed.client).unwrap();
    for forbidden in [
        "[21t", "[20t", "\u{9b}", "\u{9d}", "\u{90}", "\x1bP", "+q", "]52", "]10", "]4;", "_G", "\x05", "[?u", "[>q",
        "[x",
    ] {
        assert!(!client.contains(forbidden), "{forbidden:?} reached the clients: {client:?}");
    }
}

#[test]
fn queries_are_answered_once_by_the_session_and_not_by_clients() {
    let fed = emulator(80, 24).feed(b"ab\x1b[c\x1b[5n\x1b[6n\x1b]7501;?\x1b\\\x1bZ");
    let reply = String::from_utf8(fed.reply).unwrap();
    for answer in ["\x1b[?6c", "\x1b[0n", "\x1b[1;3R", "\x1b]7501;?:states=idle"] {
        assert!(reply.contains(answer), "{answer:?} in {reply:?}");
    }
    let client = String::from_utf8(fed.client).unwrap().replace('\x18', "");
    assert_eq!(client, "ab");
}

#[test]
fn titles_and_status_come_from_the_output() {
    let mut emulator = fed(80, 24, "\x1b]0;build \u{202e}ok\x07\x1b]7501;state=blocked:kind=permission\x1b\\");
    assert_eq!(emulator.shown().title.as_deref(), Some("build ok"));
    assert_eq!(emulator.shown().state, SessionState::Blocked);
    emulator.feed(b"\x1b]133;A\x07");
    assert_eq!(emulator.shown().state, SessionState::Idle);
    emulator.feed(b"\x1b]7501;state=working\x07\x1bc");
    assert_eq!(emulator.shown().state, SessionState::Idle);
    emulator.feed(format!("\x1b]2;{}\x07", "x".repeat(5000)).as_bytes());
    assert_eq!(emulator.shown().title.unwrap().len(), 200);
}

#[test]
fn bell_and_notification_count_only_when_the_rules_say_so() {
    let ring = b"\x07\x1b]9;done\x07\x1b]777;notify;a;b\x07";
    let mut quiet = emulator(80, 24);
    quiet.feed(ring);
    assert_eq!(quiet.shown().state, SessionState::Idle);
    for input in [&b"\x07"[..], b"\x1b]9;hi\x07", b"\x1b]777;notify;a;b\x07"] {
        let rules = StatusRules { bell_needs_person: true, notification_needs_person: true, ..StatusRules::default() };
        let mut loud = Emulator::new(80, 24, 0, rules, Resume::new(None, String::new()));
        loud.feed(input);
        assert_eq!(loud.shown().state, SessionState::Blocked);
        loud.attended();
        assert_eq!(loud.shown().state, SessionState::Idle);
        loud.feed(b"\x1b]9;4;1;50\x07");
        assert_eq!(loud.shown().state, SessionState::Idle);
    }
}

#[test]
fn a_resume_command_is_only_stored() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let body = format!("pid=1:time={now}:argv=dmlt");
    let report = format!("\x1b]7577;{body}:mac={}\x1b\\", mac_of(&body, TOKEN));
    let mut emulator = emulator(80, 24);
    let fed = emulator.feed(report.as_bytes());
    assert_eq!(emulator.shown().resume, Some(vec!["vim".to_owned()]));
    assert!(fed.reply.is_empty() && !String::from_utf8(fed.client).unwrap().contains("7577"));
}

#[test]
fn shell_marks_give_command_output_and_exit() {
    let prompt = "\x1b]133;A\x07$ \x1b]133;B\x07";
    let mut emulator = fed(20, 4, prompt);
    // A line editor that redraws, a command longer than the screen is wide, scrolling output.
    emulator.feed(b"ecjo\x08\x08ho one two three four five\r\n\x1b]133;C\x07");
    for n in 0..30 {
        emulator.feed(format!("\x1b[32mline {n}\x1b[0m\r\n").as_bytes());
    }
    emulator.feed(b"10%\r100%\r\n\x1b]133;D;3\x07");
    emulator.feed(format!("{prompt}sleep 9\r\n\x1b]133;C\x07zz").as_bytes());
    let blocks = emulator.blocks();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].command, "echo one two three four five");
    assert!(blocks[0].output.starts_with("line 0\nline 1\n"), "{:?}", blocks[0].output);
    assert!(blocks[0].output.ends_with("line 29\n100%\n"), "{:?}", blocks[0].output);
    assert_eq!((blocks[0].exit, blocks[0].done), (Some(3), true));
    assert_eq!((blocks[1].command.as_str(), blocks[1].output.as_str(), blocks[1].done), ("sleep 9", "zz", false));
}

#[test]
fn blocks_are_limited() {
    let mut emulator = emulator(80, 24);
    for _ in 0..400 {
        emulator.feed(b"\x1b]133;C\x07");
        emulator.feed("y".repeat(10_000).as_bytes());
        emulator.feed(b"\x1b]133;D;0\x07");
    }
    let blocks = emulator.blocks();
    assert!(blocks.len() <= 200);
    assert!(blocks.iter().map(|b| b.output.len()).sum::<usize>() <= 1 << 20);
}

#[test]
fn hostile_amounts_stay_small() {
    let mut emulator = emulator(80, 24);
    for _ in 0..2000 {
        emulator.feed(format!("\x1b[1;1Ha{}", "\u{301}".repeat(100)).as_bytes());
    }
    let cell = &emulator.vt().term.grid()[Line(0)][Column(0)];
    assert!(cell.zerowidth().unwrap().len() <= MAX_COMBINING);
    // Endless sequences are not kept.
    emulator.feed(b"\x1b]0;");
    for _ in 0..1000 {
        assert!(emulator.feed(&[b'z'; 4096]).client.is_empty());
    }
    emulator.feed(b"\x07");
    assert_eq!(emulator.shown().title, None);
    let started = Instant::now();
    for _ in 0..2000 {
        emulator.feed(b"a\x1b[65535b");
    }
    assert!(started.elapsed() < Duration::from_secs(20), "repeat is not bounded: {:?}", started.elapsed());
    emulator.resize(u16::MAX, u16::MAX);
    assert_eq!(emulator.size(), (1000, 1000));
    emulator.resize(0, 0);
    assert_eq!(emulator.size(), (2, 1));
}

#[test]
fn scrollback_is_limited_in_bytes_at_every_width() {
    let mut emulator = emulator(80, 24);
    for _ in 0..5000 {
        emulator.feed(b"x\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    }
    for cols in [80, 400, 20] {
        emulator.resize(cols, 24);
        let history = emulator.vt().term.grid().history_size();
        assert!(history * usize::from(cols) * size_of::<Cell>() <= 1 << 20, "{history} lines of {cols}");
    }
}

/// Ten seconds of random bytes and broken sequences, split at random places.
#[test]
fn fuzz_never_panics_and_keeps_its_limits() {
    const PARTS: &[&str] = &[
        "\x1b",
        "[",
        "]",
        "P",
        "_",
        "?",
        ";",
        ":",
        "=",
        "0",
        "1",
        "9",
        "65535",
        "7501;",
        "7577;",
        "133;",
        "777;notify;",
        "state=blocked",
        "id=a/b",
        "mac=",
        "\x07",
        "\x1b\\",
        "\x18",
        "h",
        "l",
        "m",
        "r",
        "J",
        "K",
        "H",
        "b",
        "t",
        "@",
        "P",
        "L",
        "M",
        "S",
        "T",
        "X",
        "#8",
        "$p",
        " q",
        "(0",
        "\x0e",
        "\x0f",
        "\r",
        "\n",
        "\t",
        "\x08",
    ];
    let mut random = Random(0x5eed_5eed_5eed_5eed);
    let mut emulator = emulator(40, 10);
    let started = Instant::now();
    let mut rounds = 0u32;
    while started.elapsed() < Duration::from_secs(10) {
        let mut input = Vec::new();
        for _ in 0..random.below(400) {
            match random.below(10) {
                0 => input.push(u8::try_from(random.below(256)).unwrap()),
                1..=4 => input.extend_from_slice(random.pick(PARTS).as_bytes()),
                5..=7 => input.extend_from_slice(random.pick(PIECES).as_bytes()),
                _ => input.extend_from_slice(random.pick(SETTINGS).as_bytes()),
            }
        }
        let mut rest = input.as_slice();
        while !rest.is_empty() {
            let (piece, after) = rest.split_at(1 + random.below(rest.len()));
            emulator.feed(piece);
            rest = after;
        }
        rounds += 1;
        if rounds.is_multiple_of(97) {
            let (cols, rows) = (random.below(300), random.below(100));
            emulator.resize(u16::try_from(cols).unwrap(), u16::try_from(rows).unwrap());
        }
        if rounds.is_multiple_of(31) {
            let _ = replay(emulator.vt());
            let _ = screen_text(&mut emulator);
            let _ = emulator.blocks();
        }
        let grid = emulator.vt().term.grid();
        assert!(grid.history_size() * grid.columns() * size_of::<Cell>() <= 1 << 20);
        assert!(emulator.blocks().len() <= 201);
    }
    assert!(rounds > 100, "{rounds}");
}

/// A client's own line stands above the screen, the cursor stays on its text and no empty rows are
/// sent.
#[test]
fn a_line_of_the_client_stands_above_the_screen() {
    use crate::replay::with_line;
    let draw = |original: &mut Emulator, cols, rows| {
        let mut copy = emulator(cols, rows);
        copy.feed(&with_line(&replay(original.vt()), "HOW TO LEAVE", 1));
        // What the program writes next must land beside its cursor.
        copy.feed(b"NEXT");
        copy
    };
    let visible = |emulator: &mut Emulator| -> Vec<String> {
        text(&mut emulator.vt().term, TextRange::Screen).lines().map(str::to_owned).collect()
    };
    // A new shell, a screen with spare rows, one with scrollback and a spare row, and full ones.
    for (input, expected) in [
        ("$ ", vec!["HOW TO LEAVE", "$ NEXT"]),
        ("one\r\ntwo\r\n$ ", vec!["HOW TO LEAVE", "one", "two", "$ NEXT"]),
        ("1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[2;1H\x1b[J$ ", vec!["HOW TO LEAVE", "3", "$ NEXT"]),
        ("1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n$ ", vec!["HOW TO LEAVE", "5", "6", "$ NEXT"]),
        ("1\r\n2\r\n3\r\n$ ", vec!["HOW TO LEAVE", "2", "3", "$ NEXT"]),
    ] {
        let mut copy = draw(&mut fed(20, 4, input), 20, 4);
        let mut got = visible(&mut copy);
        while got.last().is_some_and(String::is_empty) {
            got.pop();
        }
        assert_eq!(got, expected, "{input:?}");
    }
    let bytes = replay(fed(20, 24, "$ ").vt());
    assert_eq!(bytes.iter().filter(|byte| **byte == b'\n').count(), 0, "{}", String::from_utf8_lossy(&bytes));
}
