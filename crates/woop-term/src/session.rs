//! A shell running in a pseudo-terminal, connected to a [`Terminal`].

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use woop_pty::{ExitStatus, Pty, PtyError, Result, ShellCommand};

use crate::output::{self, Left};
use crate::shell_integration::MarkToken;
use crate::terminal::{Terminal, TerminalEvent, TerminalSize};

const READ_BUFFER_SIZE: usize = 32 * 1024;

/// Most output waiting between the reader thread and the owner, however
/// many reads brought it. When it is full the reader stops reading, so a
/// process that floods the terminal blocks on its own writes instead of
/// making Woop's memory grow.
const OUTPUT_QUEUE_BYTES: usize = 2 * BYTES_PER_PUMP;

/// Most output applied by one [`Session::pump`], so that a process producing
/// output faster than it can be parsed never keeps the owner busy for long:
/// a frame can be drawn between pumps. Remaining output triggers another
/// notification.
const BYTES_PER_PUMP: usize = 128 * 1024;

/// How long one [`Session::pump`] goes on applying output. Some output is
/// far slower to apply than its size suggests: line feeds alone take about
/// a microsecond each.
const TIME_PER_PUMP: Duration = Duration::from_millis(4);

/// The same for a session that is not shown. Each flooding session takes
/// this at every frame, however many there are.
const TIME_PER_HIDDEN_PUMP: Duration = Duration::from_millis(1);

/// Output is applied in pieces of at most this size, between which the time
/// is looked at.
const PIECE: usize = 1024;

/// Most input waiting for the process at once. Writes are done on a
/// separate thread, because they block while the process is not reading;
/// beyond this backlog, new input is refused instead of piling up.
pub const MAX_PENDING_INPUT: usize = 16 * 1024 * 1024;

/// Most bytes of replies to terminal queries written per pump. Replies are
/// produced by program output, so a flood of queries must not turn into an
/// unbounded amount of input; replies past the budget are dropped.
const REPLY_BYTES_PER_PUMP: usize = 16 * 1024;

type Notify = Arc<dyn Fn() + Send + Sync>;

/// Input for the process, written by a dedicated thread so the owner never
/// blocks on a process that does not read.
struct InputQueue {
    sender: mpsc::Sender<Vec<u8>>,
    /// Memory held by queued input: its bytes plus [`CHUNK_OVERHEAD`] per
    /// chunk.
    pending: Arc<AtomicUsize>,
    /// Set when the session closes: input still queued is then discarded,
    /// never written, since the process it was meant for is gone and
    /// whatever still reads the pseudo-terminal must not receive it.
    closed: Arc<AtomicBool>,
    /// Cleared when the writer thread stops because the input was closed.
    alive: Arc<AtomicBool>,
}

/// Memory counted for each queued chunk besides its bytes, so that many
/// tiny writes cannot hold far more memory than the backlog limit says.
const CHUNK_OVERHEAD: usize = 64;

/// Queued input is written in pieces of this size, checking between pieces
/// whether the session was closed, so a long paste stops soon after.
const WRITE_PIECE: usize = 4 * 1024;

impl InputQueue {
    fn start(mut writer: Box<dyn Write + Send>) -> std::io::Result<Self> {
        let (sender, chunks) = mpsc::channel::<Vec<u8>>();
        let pending = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let (written, stop, running) = (
            Arc::clone(&pending),
            Arc::clone(&closed),
            Arc::clone(&alive),
        );
        thread::Builder::new()
            .name("woop-pty-writer".into())
            .spawn(move || {
                // Ends when the session is dropped (the channel closes) or the
                // process input is closed (a write fails). A write the
                // process never reads still blocks until it exits.
                'chunks: for chunk in chunks {
                    written.fetch_sub(chunk.len() + CHUNK_OVERHEAD, Ordering::AcqRel);
                    for piece in chunk.chunks(WRITE_PIECE) {
                        if stop.load(Ordering::Acquire) {
                            continue 'chunks;
                        }
                        if writer
                            .write_all(piece)
                            .and_then(|()| writer.flush())
                            .is_err()
                        {
                            break 'chunks;
                        }
                    }
                }
                running.store(false, Ordering::Release);
            })?;
        Ok(Self {
            sender,
            pending,
            closed,
            alive,
        })
    }

    /// Queues `bytes` without blocking, or refuses them if the backlog is
    /// full or the process input is closed.
    fn send(&self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if !self.alive.load(Ordering::Acquire) {
            return Err(PtyError::Stream("the process input is closed".into()));
        }
        let cost = bytes.len() + CHUNK_OVERHEAD;
        let before = self.pending.fetch_add(cost, Ordering::AcqRel);
        if before + cost > MAX_PENDING_INPUT {
            self.pending.fetch_sub(cost, Ordering::AcqRel);
            return Err(PtyError::InputBacklog(bytes.len()));
        }
        self.sender.send(bytes.to_vec()).map_err(|_| {
            self.pending.fetch_sub(cost, Ordering::AcqRel);
            PtyError::Stream("the process input is closed".into())
        })
    }

    /// Discards input that is still queued instead of writing it.
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// Separates replies from other events, keeping at most `budget` bytes of
/// replies.
fn split_replies(events: Vec<TerminalEvent>, budget: usize) -> (Vec<u8>, Vec<TerminalEvent>) {
    let mut replies = Vec::new();
    let mut others = Vec::new();
    let mut full = false;
    for event in events {
        match event {
            TerminalEvent::Reply(reply) => {
                // Once one reply does not fit, later ones are dropped too, so
                // the program never receives answers out of order.
                if !full && replies.len() + reply.len() <= budget {
                    replies.extend_from_slice(reply.as_bytes());
                } else {
                    full = true;
                }
            }
            other => others.push(other),
        }
    }
    (replies, others)
}

/// A process running in a pseudo-terminal, together with its screen state.
///
/// Output is read on a dedicated thread so a busy process never blocks the
/// caller. Call [`Session::pump`] to apply pending output to the
/// [`Terminal`].
pub struct Session {
    // First, so it is dropped first: a reader waiting for room must not hold
    // up the closing of the pseudo-terminal.
    output: output::Receiver,
    pty: Pty,
    input: InputQueue,
    terminal: Terminal,
    reader: Option<JoinHandle<()>>,
    pending: Arc<AtomicBool>,
    notify: Notify,
    closed: bool,
}

impl Session {
    /// Starts `command` in a new pseudo-terminal of the given size.
    pub fn spawn(command: &ShellCommand, size: TerminalSize) -> Result<Self> {
        Self::spawn_with_notifier(command, size, || {})
    }

    /// Starts `command` like [`Session::spawn`], calling `notify` from the
    /// reader thread when new output is waiting to be pumped.
    ///
    /// Notifications are coalesced: after one call, `notify` is not called
    /// again until [`Session::pump`] has run. It is also called once when the
    /// output closes. This lets an event loop sleep until there is work.
    pub fn spawn_with_notifier(
        command: &ShellCommand,
        size: TerminalSize,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        // The terminal clamps the size; the process must see the same one.
        let mut terminal = Terminal::new(size);
        // Marks count only once somebody gives the token they carry: nobody
        // knows this one.
        terminal.require_mark_token(&MarkToken::generate());
        let mut pty = Pty::spawn(command, terminal.size().into())?;
        let reader = pty.take_reader()?;
        let writer = pty
            .take_writer()
            .ok_or_else(|| PtyError::Stream("the writer was taken".into()))?;
        let input = InputQueue::start(writer)?;
        let pending = Arc::new(AtomicBool::new(false));
        let notify: Notify = Arc::new(notify);
        let (output, reader) = start_reader(reader, Arc::clone(&pending), Arc::clone(&notify))?;

        Ok(Self {
            pty,
            input,
            terminal,
            output,
            reader: Some(reader),
            pending,
            notify,
            closed: false,
        })
    }

    /// Returns the terminal state.
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// Returns the terminal state for changes that do not involve the
    /// process, such as scrolling the view.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Sends input to the process, as if typed on a keyboard.
    ///
    /// Never blocks: input is written by a separate thread. If the process
    /// has stopped reading and too much input is already waiting, the input
    /// is refused with [`PtyError::InputBacklog`].
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.input.send(bytes)
    }

    /// Resizes both the pseudo-terminal and the screen.
    pub fn resize(&mut self, size: TerminalSize) -> Result<()> {
        // The terminal clamps the size; the process must see the same one.
        self.terminal.resize(size);
        self.pty.resize(self.terminal.size().into())
    }

    /// Applies output received so far to the terminal, without blocking.
    ///
    /// At most a fixed amount of output is applied per call, so a process
    /// that floods the terminal cannot keep the caller busy; if more is
    /// waiting, the notifier is called again so the caller pumps once more
    /// after handling other work (such as drawing a frame).
    ///
    /// Replies requested by the process (such as cursor position reports)
    /// are written back automatically. The remaining events are returned.
    pub fn pump(&mut self) -> Result<Vec<TerminalEvent>> {
        self.pump_for(TIME_PER_PUMP)
    }

    fn pump_for(&mut self, limit: Duration) -> Result<Vec<TerminalEvent>> {
        // Clear the flag before draining, so output that arrives meanwhile
        // triggers a fresh notification instead of being missed.
        self.pending.store(false, Ordering::Release);
        let terminal = &mut self.terminal;
        let start = Instant::now();
        let late = || start.elapsed() >= limit;
        match drain(&self.output, BYTES_PER_PUMP, late, |bytes| {
            terminal.advance(bytes)
        }) {
            Left::Nothing => {}
            Left::Closed => self.closed = true,
            Left::More => {
                if !self.pending.swap(true, Ordering::AcqRel) {
                    (self.notify)();
                }
            }
        }
        self.dispatch_events()
    }

    /// Applies output received so far to the terminal, like
    /// [`Session::pump`], of a session that is not shown: in less time, so
    /// that many of them leave some for the one that is.
    pub fn pump_hidden(&mut self) -> Result<Vec<TerminalEvent>> {
        self.pump_for(TIME_PER_HIDDEN_PUMP)
    }

    /// Processes output until `condition` holds or `timeout` elapses.
    ///
    /// Returns whether the condition was met.
    pub fn wait_until(
        &mut self,
        timeout: Duration,
        mut condition: impl FnMut(&Terminal) -> bool,
    ) -> Result<bool> {
        let deadline = Instant::now() + timeout;
        loop {
            self.pump()?;
            if condition(&self.terminal) {
                return Ok(true);
            }
            if self.closed {
                return Ok(false);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(false);
            }
            self.output.wait(remaining);
        }
    }

    /// Returns `true` once the pseudo-terminal output has been closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Returns the exit status if the process has finished, without blocking.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        self.pty.try_wait()
    }

    /// Terminates the process.
    pub fn kill(&mut self) -> Result<()> {
        self.pty.kill()
    }

    fn dispatch_events(&mut self) -> Result<Vec<TerminalEvent>> {
        let (replies, events) = split_replies(self.terminal.take_events(), REPLY_BYTES_PER_PUMP);
        // Replies are best effort: a process that floods queries and does
        // not read the answers loses them rather than stalling the owner.
        let _ = self.input.send(&replies);
        Ok(events)
    }
}

/// Starts the thread that reads the process output into a bounded queue.
fn start_reader(
    reader: Box<dyn Read + Send>,
    pending: Arc<AtomicBool>,
    notify: Notify,
) -> std::io::Result<(output::Receiver, JoinHandle<()>)> {
    let (sender, output) = output::queue(OUTPUT_QUEUE_BYTES);
    let handle = thread::Builder::new()
        .name("woop-pty-reader".into())
        .spawn(move || read_output(reader, sender, &pending, &*notify))?;
    Ok((output, handle))
}

/// Reads output until the process closes it or the owner goes away.
///
/// `send` blocks while the queue is full, which stops reading and applies
/// back-pressure to the process.
fn read_output(
    mut reader: Box<dyn Read + Send>,
    sender: output::Sender,
    pending: &AtomicBool,
    notify: &(dyn Fn() + Send + Sync),
) {
    let mut buffer = vec![0u8; READ_BUFFER_SIZE];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if !sender.send(&buffer[..read]) {
                    break;
                }
                if !pending.swap(true, Ordering::AcqRel) {
                    notify();
                }
            }
        }
    }
    // Disconnect the channel before the final notification, so the owner
    // observes the closed output when it pumps.
    drop(sender);
    notify();
}

/// Applies at most `budget` bytes of `output`, stopping sooner, between
/// pieces, once `late` says so.
fn drain(
    output: &output::Receiver,
    budget: usize,
    mut late: impl FnMut() -> bool,
    mut apply: impl FnMut(&[u8]),
) -> Left {
    let mut piece = Vec::with_capacity(PIECE);
    let mut applied = 0;
    loop {
        let left = output.take(PIECE.min(budget - applied), &mut piece);
        applied += piece.len();
        apply(&piece);
        if left != Left::More || applied >= budget || late() {
            return left;
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Input not yet written must not reach whatever outlives the shell
        // on this pseudo-terminal.
        self.input.close();
        let _ = self.pty.kill();
        // The reader thread exits on its own once the pseudo-terminal closes;
        // it is detached rather than joined so dropping never blocks.
        drop(self.reader.take());
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("pty", &self.pty)
            .field("terminal", &self.terminal)
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A process that never stops writing.
    struct Flood {
        reads: Arc<AtomicUsize>,
    }

    impl Read for Flood {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let len = buffer.len().min(16);
            buffer[..len].fill(b'x');
            Ok(len)
        }
    }

    #[test]
    fn the_reader_stops_when_output_is_not_consumed() {
        let reads = Arc::new(AtomicUsize::new(0));
        let flood = Box::new(Flood {
            reads: Arc::clone(&reads),
        });
        let (output, reader) =
            start_reader(flood, Arc::new(AtomicBool::new(false)), Arc::new(|| {}))
                .expect("start reader");

        thread::sleep(Duration::from_millis(300));
        let read = reads.load(Ordering::SeqCst);
        // What fits in the queue, plus the read waiting to be sent.
        assert!(
            read <= OUTPUT_QUEUE_BYTES / 16 + 1,
            "{read} reads were buffered without being consumed"
        );

        // The reader thread ends once the owner goes away.
        drop(output);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !reader.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(reader.is_finished());
    }

    #[test]
    fn small_reads_do_not_fill_the_queue_early() {
        // Windows delivers about 100 bytes per read: the process must not
        // wait for a frame each few of them.
        let (output, _reader) = start_reader(
            Box::new(Flood {
                reads: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(AtomicBool::new(false)),
            Arc::new(|| {}),
        )
        .expect("start reader");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut most = 0;
        while most < BYTES_PER_PUMP && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
            let mut applied = 0;
            drain(
                &output,
                BYTES_PER_PUMP,
                || false,
                |bytes| applied += bytes.len(),
            );
            most = most.max(applied);
        }
        assert!(most >= BYTES_PER_PUMP, "only {most} bytes were waiting");
    }

    #[test]
    fn input_backlog_is_bounded_and_never_blocks() {
        /// A process that never reads: every write blocks forever.
        struct Stuck(mpsc::Receiver<()>);
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                let _ = self.0.recv();
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let (_keep_blocked, blocked) = mpsc::channel();
        let input = InputQueue::start(Box::new(Stuck(blocked))).expect("start writer");
        let chunk = vec![b'x'; 1024 * 1024];
        let start = Instant::now();
        let mut accepted = 0;
        for _ in 0..20 {
            if input.send(&chunk).is_ok() {
                accepted += chunk.len();
            }
        }

        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(accepted <= MAX_PENDING_INPUT);
        assert!(matches!(
            input.send(&chunk),
            Err(PtyError::InputBacklog(len)) if len == chunk.len()
        ));
    }

    #[test]
    fn replies_are_limited_per_pump() {
        let events = vec![
            TerminalEvent::Reply("12345".into()),
            TerminalEvent::Bell,
            TerminalEvent::Reply("678".into()),
            TerminalEvent::Reply("9".into()),
        ];

        let (replies, others) = split_replies(events, 6);

        // Only a prefix is kept: skipping one reply and sending a later one
        // would give the program answers out of order.
        assert_eq!(replies, b"12345");
        assert_eq!(others, [TerminalEvent::Bell]);
    }

    #[test]
    fn input_left_when_the_session_closes_is_discarded() {
        use std::sync::Mutex;

        /// Records what reaches the process; the first write waits.
        struct Recorder {
            written: Arc<Mutex<Vec<u8>>>,
            release: mpsc::Receiver<()>,
        }
        impl Write for Recorder {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                let _ = self.release.recv();
                self.written.lock().expect("lock").extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let written = Arc::new(Mutex::new(Vec::new()));
        let (release, released) = mpsc::channel();
        let input = InputQueue::start(Box::new(Recorder {
            written: Arc::clone(&written),
            release: released,
        }))
        .expect("start writer");
        input.send(b"typed before closing").expect("send");
        input.send(b"must never arrive").expect("send");
        // Let the writer pick up the first chunk, then close the session.
        thread::sleep(Duration::from_millis(100));
        input.close();
        drop(input);
        drop(release);

        thread::sleep(Duration::from_millis(200));
        let written = written.lock().expect("lock").clone();
        assert!(!written.windows(4).any(|w| w == b"must"), "{written:?}");
    }

    #[test]
    fn drain_applies_a_bounded_amount_of_output() {
        let (sender, output) = output::queue(1 << 20);
        assert!(sender.send(&[b'x'; 3 * PIECE]));
        let mut pieces = Vec::new();

        let budget = 2 * PIECE + 1;
        assert_eq!(
            drain(&output, budget, || false, |b| pieces.push(b.len())),
            Left::More
        );
        assert_eq!(pieces, [PIECE, PIECE, 1]);
        assert_eq!(drain(&output, budget, || false, |_| ()), Left::Nothing);

        drop(sender);
        assert_eq!(drain(&output, budget, || false, |_| ()), Left::Closed);
    }

    #[test]
    fn drain_stops_when_it_is_late_and_keeps_the_rest() {
        let (sender, output) = output::queue(1 << 20);
        assert!(sender.send(&[b'x'; 10 * PIECE]));
        let mut applied = 0;
        let mut looks = 0;
        let late = || {
            looks += 1;
            looks == 3
        };
        let left = drain(&output, BYTES_PER_PUMP, late, |b| applied += b.len());
        assert_eq!((left, applied), (Left::More, 3 * PIECE));
        // Always something, however late it is.
        drain(&output, BYTES_PER_PUMP, || true, |b| applied += b.len());
        assert_eq!(applied, 4 * PIECE);
        drain(&output, BYTES_PER_PUMP, || false, |b| applied += b.len());
        assert_eq!(applied, 10 * PIECE);
    }
}
