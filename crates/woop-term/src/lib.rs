//! Terminal emulation core.
//!
//! Parses VT/ANSI escape sequences, maintains the screen grid and scrollback,
//! and connects them to a shell running in a pseudo-terminal.
//!
//! - [`Terminal`] is the pure emulation state: feed it bytes, read the screen.
//! - [`Screen`] is a snapshot of the visible cells, ready to be drawn.
//! - [`Session`] runs a shell in a pseudo-terminal and keeps a [`Terminal`]
//!   up to date with its output.
//! - [`input`] translates key presses and pasted text into terminal input.

mod blocks;
mod guard;
// The same file as in `woop-config`, on which this crate may not depend.
pub mod input;
mod marks;
mod output;
mod screen;
mod search;
mod selection;
mod session;
pub mod shell_integration;
mod terminal;
#[cfg(unix)]
#[allow(dead_code)]
#[path = "../../woop-config/src/trust.rs"]
mod trust;

pub use blocks::{Block, BlockRows, BlockState, ScreenBlock};
pub use screen::{Cell, CellStyle, Color, Cursor, CursorShape, Screen};
pub use search::{Found, MAX_QUERY_CHARS, Query};
pub use selection::{SelectionKind, SelectionPoint};
pub use session::{MAX_PENDING_INPUT, Session};
pub use terminal::{
    CursorPosition, MIN_COLUMNS, Terminal, TerminalEvent, TerminalMode, TerminalSize,
};
pub use woop_pty::{ExitStatus, PtyError, ShellCommand, find_program};
