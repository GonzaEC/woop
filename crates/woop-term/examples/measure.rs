//! Measures the terminal core in a release build, to compare versions:
//!
//! ```sh
//! cargo run --release -p woop-term --example measure
//! ```
//!
//! Each figure is the best of several runs. Compare versions in rounds that
//! alternate them: the same machine differs from one minute to the next.

use std::hint::black_box;
use std::time::Instant;

use woop_term::{Query, Terminal, TerminalSize};

/// The shortest time `run` takes, in microseconds.
fn best(times: usize, mut run: impl FnMut()) -> f64 {
    (0..times)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1e6
        })
        .fold(f64::MAX, f64::min)
}

/// Megabytes per second of output that repeats `line`.
fn throughput(line: &str) -> f64 {
    let piece = line.repeat(64 * 1024 / line.len());
    let time = best(5, || {
        let mut terminal = Terminal::new(TerminalSize::new(50, 200));
        for _ in 0..100 {
            terminal.advance(piece.as_bytes());
        }
    });
    (piece.len() * 100) as f64 / time
}

fn with_blocks(size: TerminalSize) -> Terminal {
    let mut terminal = Terminal::new(size);
    for index in 0..2_000 {
        let run = format!(
            "\x1b]133;A\x07C:\\dir> \x1b]133;B\x07cmd {index}\r\n\x1b]133;C\x07one\r\ntwo\r\nthree\r\n\x1b]133;D;0\x07"
        );
        terminal.advance(run.as_bytes());
    }
    terminal
}

fn main() {
    for (name, line) in [
        (
            "ascii",
            "the quick brown fox jumps over the lazy dog 0123456789 -> file.rs:12\r\n",
        ),
        (
            "accents",
            "ñandú café über señal — ├── módulo «texto» àèìòù línea de prueba\r\n",
        ),
        (
            "wide",
            "日本語のテキスト表示と折り返しの確認をするための行です\r\n",
        ),
        (
            "colours",
            "\x1b[32mok\x1b[0m \x1b[1;34mname\x1b[0m \x1b[38;5;208mvalue\x1b[0m 12 ms\r\n",
        ),
        (
            "marks",
            "\x1b]133;A;woop=0123456789abcdef0123456789abcdef;cwd=/home/user/project\x07$ \x1b]133;B\x07\r\n",
        ),
    ] {
        println!("{name:<28} {:>8.1} MB/s", throughput(line));
    }
    for (rows, cols) in [(24, 80), (50, 200), (100, 300)] {
        let terminal = with_blocks(TerminalSize::new(rows, cols));
        let time = best(400, || drop(black_box(terminal.screen())));
        println!("{:<28} {time:>8.1} us", format!("snapshot {rows}x{cols}"));
    }
    for (rows, cols) in [(50, 200), (100, 300)] {
        let terminal = with_blocks(TerminalSize::new(rows, cols));
        let mut screen = terminal.screen();
        let time = best(400, || terminal.screen_into(black_box(&mut screen)));
        println!(
            "{:<28} {time:>8.1} us",
            format!("next snapshot {rows}x{cols}")
        );
    }
    let mut folded = with_blocks(TerminalSize::new(50, 200));
    let ids: Vec<u64> = folded.blocks().iter().map(woop_term::Block::id).collect();
    for id in ids {
        folded.toggle_collapsed(id);
    }
    let time = best(400, || drop(black_box(folded.screen())));
    println!("{:<28} {time:>8.1} us", "snapshot, 2000 collapsed");
    let mut long = Terminal::new(TerminalSize::new(50, 200));
    for index in 0..12_000 {
        let line = format!("line {index} the quick brown fox jumps over the lazy dog\r\n");
        long.advance(line.as_bytes());
    }
    let query = Query::new("lazy cat").expect("text");
    let time = best(20, || {
        black_box(long.find(&query, -1));
    });
    println!("{:<28} {time:>8.1} us", "search, 10000 lines");
}
