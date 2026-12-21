use inflect_core::{InflectError, Result};
use std::io::Read;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::Instant;

#[cfg_attr(unix, allow(dead_code))]
pub(crate) const DEFAULT_MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

#[cfg_attr(unix, allow(dead_code))]
enum LineItem {
    Line(String),
    Eof,
    Err(InflectError),
}

#[cfg_attr(unix, allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TimedLine {
    Line(String),
    Eof,
    TimedOut,
}

#[cfg_attr(unix, allow(dead_code))]
pub(crate) struct TimedLineReader {
    rx: Option<Receiver<LineItem>>,
}

#[cfg_attr(unix, allow(dead_code))]
impl TimedLineReader {
    pub(crate) fn spawn<R: Read + Send + 'static>(thread_name: String, reader: R) -> Result<Self> {
        Self::spawn_with_limit(thread_name, reader, DEFAULT_MAX_LINE_BYTES)
    }

    pub(crate) fn spawn_with_limit<R: Read + Send + 'static>(
        thread_name: String,
        reader: R,
        max_line_bytes: usize,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<LineItem>();
        // The thread is detached. Dropping the reader never waits for it, even while another
        // process still holds the pipe's write end; the thread exits when the pipe closes or
        // its next send finds the receiver gone.
        thread::Builder::new()
            .name(thread_name)
            .spawn(move || read_loop(reader, tx, max_line_bytes))
            .map_err(|err| {
                InflectError::Io(format!("failed to start llama worker reader thread: {err}"))
            })?;
        Ok(Self { rx: Some(rx) })
    }

    /// A line already read is returned even when the deadline has passed, as a line already in
    /// the buffer is on Unix. A deadline is not an error: the caller decides what it means.
    pub(crate) fn read_line_until(&mut self, deadline: Instant) -> Result<TimedLine> {
        let Some(rx) = self.rx.as_ref() else {
            return Ok(TimedLine::Eof);
        };
        let item = match deadline.checked_duration_since(Instant::now()) {
            Some(remaining) if !remaining.is_zero() => match rx.recv_timeout(remaining) {
                Ok(item) => item,
                Err(RecvTimeoutError::Timeout) => return Ok(TimedLine::TimedOut),
                Err(RecvTimeoutError::Disconnected) => LineItem::Eof,
            },
            _ => match rx.try_recv() {
                Ok(item) => item,
                Err(TryRecvError::Empty) => return Ok(TimedLine::TimedOut),
                Err(TryRecvError::Disconnected) => LineItem::Eof,
            },
        };
        match item {
            LineItem::Line(line) => Ok(TimedLine::Line(line)),
            LineItem::Eof => {
                self.rx = None;
                Ok(TimedLine::Eof)
            }
            LineItem::Err(err) => Err(err),
        }
    }
}

#[cfg_attr(unix, allow(dead_code))]
fn read_loop<R: Read>(mut reader: R, tx: mpsc::Sender<LineItem>, max_line_bytes: usize) {
    const MAX_LINE_ERROR: &str = "local llama worker line exceeded maximum allowed length";
    let mut line_buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];

    loop {
        match reader.read(&mut chunk) {
            Ok(0) => {
                if !line_buf.is_empty() {
                    while matches!(line_buf.last(), Some(b'\n' | b'\r')) {
                        line_buf.pop();
                    }
                    let item = match String::from_utf8(std::mem::take(&mut line_buf)) {
                        Ok(line) => LineItem::Line(line),
                        Err(err) => LineItem::Err(InflectError::Llm(format!(
                            "invalid UTF-8 from llama worker: {err}"
                        ))),
                    };
                    if tx.send(item).is_err() {
                        return;
                    }
                }
                let _ = tx.send(LineItem::Eof);
                return;
            }
            Ok(n) => {
                let mut slice = &chunk[..n];
                while !slice.is_empty() {
                    if let Some(pos) = slice.iter().position(|&b| b == b'\n') {
                        if line_buf.len() + pos > max_line_bytes {
                            let _ = tx
                                .send(LineItem::Err(InflectError::Llm(MAX_LINE_ERROR.to_owned())));
                            return;
                        }
                        line_buf.extend_from_slice(&slice[..pos]);
                        while line_buf.last() == Some(&b'\r') {
                            line_buf.pop();
                        }
                        let raw = std::mem::take(&mut line_buf);
                        match String::from_utf8(raw) {
                            Ok(line) => {
                                if tx.send(LineItem::Line(line)).is_err() {
                                    return;
                                }
                            }
                            Err(err) => {
                                let _ = tx.send(LineItem::Err(InflectError::Llm(format!(
                                    "invalid UTF-8 from llama worker: {err}"
                                ))));
                                return;
                            }
                        }
                        slice = &slice[pos + 1..];
                    } else {
                        if line_buf.len() + slice.len() > max_line_bytes {
                            let _ = tx
                                .send(LineItem::Err(InflectError::Llm(MAX_LINE_ERROR.to_owned())));
                            return;
                        }
                        line_buf.extend_from_slice(slice);
                        break;
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => {
                let _ = tx.send(LineItem::Err(InflectError::Io(format!(
                    "failed reading llama worker output: {err}"
                ))));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::{self, ErrorKind};
    use std::sync::mpsc::{self, Sender};
    use std::time::Duration;

    enum ReadStep {
        Bytes(Vec<u8>),
        Err(ErrorKind),
        Eof,
    }

    struct ChannelReader {
        rx: mpsc::Receiver<ReadStep>,
        pending: VecDeque<u8>,
    }

    impl ChannelReader {
        fn pair() -> (Sender<ReadStep>, Self) {
            let (tx, rx) = mpsc::channel();
            (
                tx,
                Self {
                    rx,
                    pending: VecDeque::new(),
                },
            )
        }
    }

    impl Read for ChannelReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.pending.is_empty() {
                let n = buf.len().min(self.pending.len());
                for slot in &mut buf[..n] {
                    *slot = self.pending.pop_front().unwrap();
                }
                return Ok(n);
            }
            match self.rx.recv() {
                Ok(ReadStep::Bytes(bytes)) => {
                    if bytes.is_empty() {
                        return Ok(0);
                    }
                    let n = buf.len().min(bytes.len());
                    buf[..n].copy_from_slice(&bytes[..n]);
                    self.pending.extend(&bytes[n..]);
                    Ok(n)
                }
                Ok(ReadStep::Err(kind)) => Err(io::Error::new(kind, "injected read error")),
                Ok(ReadStep::Eof) | Err(_) => Ok(0),
            }
        }
    }

    fn deadline_in(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    #[test]
    fn reads_single_and_multiple_lines_across_chunks() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-multi".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"one\ntwo\nthree\n".to_vec()))
            .unwrap();
        tx.send(ReadStep::Bytes(b"four\n".to_vec())).unwrap();
        tx.send(ReadStep::Eof).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("one".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("two".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("three".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("four".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn reassembles_byte_by_byte_multibyte_utf8_line() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-utf8".to_owned(), r).unwrap();

        let text = "caf\u{00e9} \u{1f680} \u{65e5}\u{672c}\u{8a9e}";
        let mut raw = text.as_bytes().to_vec();
        raw.push(b'\n');
        for byte in raw {
            tx.send(ReadStep::Bytes(vec![byte])).unwrap();
        }
        tx.send(ReadStep::Eof).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line(text.to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn strips_crlf_and_split_crlf_and_handles_empty_lines() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-crlf".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"alpha\r\n".to_vec())).unwrap();
        tx.send(ReadStep::Bytes(b"beta\r".to_vec())).unwrap();
        tx.send(ReadStep::Bytes(b"\n\r\n\ngamma\r\r\n".to_vec()))
            .unwrap();
        tx.send(ReadStep::Eof).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("alpha".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("beta".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line(String::new())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line(String::new())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("gamma".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn clean_eof_returns_none_repeatedly() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-eof".to_owned(), r).unwrap();
        drop(tx);

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn eof_with_unterminated_trailing_line_returns_line_then_none() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-tail".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"{\"type\":\"done\"}".to_vec()))
            .unwrap();
        tx.send(ReadStep::Eof).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("{\"type\":\"done\"}".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn already_expired_deadline_returns_queued_line_then_times_out() {
        // The line is queued before the read, with no reader thread to wait for. The sender
        // stays alive, so an empty queue is a timeout and not an end of file.
        let (tx, rx) = mpsc::channel();
        tx.send(LineItem::Line("ready".to_owned())).unwrap();
        let mut reader = TimedLineReader { rx: Some(rx) };

        let expired = Instant::now() - Duration::from_millis(1);
        let started = Instant::now();
        assert_eq!(
            reader.read_line_until(expired).unwrap(),
            TimedLine::Line("ready".to_owned())
        );
        assert_eq!(
            reader.read_line_until(expired).unwrap(),
            TimedLine::TimedOut
        );
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "an expired deadline must not wait"
        );

        drop(tx);
        drop(reader);
    }

    #[test]
    fn stall_before_any_bytes_times_out_promptly() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-stall-start".to_owned(), r).unwrap();

        let started = Instant::now();
        let got = reader
            .read_line_until(deadline_in(100))
            .expect("stalled writer must time out");
        let elapsed = started.elapsed();
        assert_eq!(got, TimedLine::TimedOut);
        assert!(
            elapsed < Duration::from_millis(600),
            "timeout took too long: {elapsed:?}"
        );

        drop(tx);
        drop(reader);
    }

    #[test]
    fn stall_mid_line_times_out_then_recovers_if_line_finishes_later() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-stall-mid".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"partial-".to_vec())).unwrap();
        let got = reader
            .read_line_until(deadline_in(80))
            .expect("incomplete line must time out");
        assert_eq!(got, TimedLine::TimedOut);

        tx.send(ReadStep::Bytes(b"complete\n".to_vec())).unwrap();
        tx.send(ReadStep::Eof).unwrap();
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("partial-complete".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn stall_after_first_line_times_out_on_second_line() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-stall-second".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"ready\n".to_vec())).unwrap();
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("ready".to_owned())
        );

        let started = Instant::now();
        let got = reader
            .read_line_until(deadline_in(100))
            .expect("second line stall must time out");
        assert_eq!(got, TimedLine::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(600));

        drop(tx);
        drop(reader);
    }

    #[test]
    fn retries_transparently_on_interrupted_read() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-eintr".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"hel".to_vec())).unwrap();
        tx.send(ReadStep::Err(ErrorKind::Interrupted)).unwrap();
        tx.send(ReadStep::Bytes(b"lo\n".to_vec())).unwrap();
        tx.send(ReadStep::Eof).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("hello".to_owned())
        );
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn io_error_after_complete_line_delivers_line_then_error_then_none() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-io-after".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"first\n".to_vec())).unwrap();
        tx.send(ReadStep::Err(ErrorKind::BrokenPipe)).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Line("first".to_owned())
        );
        let err = reader
            .read_line_until(deadline_in(500))
            .expect_err("I/O error must surface");
        assert!(matches!(err, InflectError::Io(_)), "got {err:?}");
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn io_error_mid_line_surfaces_io_error_instead_of_truncated_line() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-io-mid".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(b"half-json".to_vec())).unwrap();
        tx.send(ReadStep::Err(ErrorKind::ConnectionReset)).unwrap();

        let err = reader
            .read_line_until(deadline_in(500))
            .expect_err("mid-line I/O error must not emit partial line");
        assert!(matches!(err, InflectError::Io(_)), "got {err:?}");
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        drop(reader);
    }

    #[test]
    fn invalid_utf8_line_and_eof_tail_return_llm_error() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-bad-utf8".to_owned(), r).unwrap();

        tx.send(ReadStep::Bytes(vec![0xff, 0xfe, b'\n'])).unwrap();
        let err = reader
            .read_line_until(deadline_in(500))
            .expect_err("invalid UTF-8 line must fail");
        assert!(matches!(err, InflectError::Llm(_)), "got {err:?}");
        drop(reader);

        let (tx2, r2) = ChannelReader::pair();
        let mut reader2 = TimedLineReader::spawn("test-bad-utf8-eof".to_owned(), r2).unwrap();
        tx2.send(ReadStep::Bytes(vec![0xff, 0xfe])).unwrap();
        tx2.send(ReadStep::Eof).unwrap();
        let err2 = reader2
            .read_line_until(deadline_in(500))
            .expect_err("invalid UTF-8 tail at EOF must fail");
        assert!(matches!(err2, InflectError::Llm(_)), "got {err2:?}");
        drop(reader2);
    }

    #[test]
    fn line_exceeding_max_bytes_returns_llm_error() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn_with_limit("test-limit".to_owned(), r, 16).unwrap();

        tx.send(ReadStep::Bytes(b"0123456789abcdef0123456789\n".to_vec()))
            .unwrap();
        let err = reader
            .read_line_until(deadline_in(500))
            .expect_err("oversized line must fail");
        assert!(matches!(err, InflectError::Llm(_)), "got {err:?}");
        drop(tx);
        drop(reader);
    }

    #[test]
    fn dropping_reader_while_writer_still_open_does_not_deadlock() {
        let (tx, r) = ChannelReader::pair();
        let reader = TimedLineReader::spawn("test-drop".to_owned(), r).unwrap();
        drop(reader);
        drop(tx);
    }

    #[test]
    fn reader_thread_exits_when_receiver_dropped_mid_flood() {
        use std::sync::{Arc, Condvar, Mutex};

        struct RepeatingLine {
            done: Arc<(Mutex<bool>, Condvar)>,
        }
        impl Read for RepeatingLine {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                const PAYLOAD: &[u8] = b"spam\n";
                let n = buf.len().min(PAYLOAD.len());
                buf[..n].copy_from_slice(&PAYLOAD[..n]);
                Ok(n)
            }
        }
        impl Drop for RepeatingLine {
            fn drop(&mut self) {
                let (lock, cvar) = &*self.done;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
            }
        }

        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let reader = TimedLineReader::spawn(
            "test-flood-drop".to_owned(),
            RepeatingLine {
                done: Arc::clone(&done),
            },
        )
        .unwrap();
        drop(reader);

        let (lock, cvar) = &*done;
        let guard = lock.lock().unwrap();
        let (finished, _) = cvar
            .wait_timeout_while(guard, Duration::from_millis(500), |done| !*done)
            .unwrap();
        assert!(
            *finished,
            "detached reader thread did not exit promptly mid-flood"
        );
    }

    // Failure modes covered:
    // 1. Cleanup blocks indefinitely when another process holds the pipe write end open.
    // 2. Detached reader thread fails to exit once the write end eventually closes.
    #[test]
    fn drop_does_not_block_while_writer_stays_open_and_detached_thread_exits_on_eof() {
        use std::sync::{Arc, Condvar, Mutex};

        struct TrackedReader {
            inner: ChannelReader,
            dropped: Arc<(Mutex<bool>, Condvar)>,
        }
        impl Read for TrackedReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.inner.read(buf)
            }
        }
        impl Drop for TrackedReader {
            fn drop(&mut self) {
                let (lock, cvar) = &*self.dropped;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
            }
        }

        let (tx, inner) = ChannelReader::pair();
        let dropped = Arc::new((Mutex::new(false), Condvar::new()));
        let mut reader = TimedLineReader::spawn(
            "test-close-detached".to_owned(),
            TrackedReader {
                inner,
                dropped: Arc::clone(&dropped),
            },
        )
        .unwrap();

        let got = reader
            .read_line_until(deadline_in(40))
            .expect("stalled writer must time out");
        assert_eq!(got, TimedLine::TimedOut);

        // Writer `tx` stays open (simulating a grandchild holding the pipe write end).
        let close_started = Instant::now();
        drop(reader);
        assert!(
            close_started.elapsed() < Duration::from_millis(200),
            "dropping the reader must detach and return immediately, took {:?}",
            close_started.elapsed()
        );

        // Once the pipe write end closes, the detached thread exits and drops the reader.
        drop(tx);
        let (lock, cvar) = &*dropped;
        let guard = lock.lock().unwrap();
        let (finished, _) = cvar
            .wait_timeout_while(guard, Duration::from_millis(500), |done| !*done)
            .unwrap();
        assert!(
            *finished,
            "detached reader thread must exit once the pipe write end closes"
        );
    }

    #[test]
    fn preserves_fifo_order_across_thousand_line_burst() {
        let (tx, r) = ChannelReader::pair();
        let mut reader = TimedLineReader::spawn("test-burst".to_owned(), r).unwrap();

        let producer = thread::spawn(move || {
            for i in 0..1000usize {
                tx.send(ReadStep::Bytes(format!("line-{i}\n").into_bytes()))
                    .unwrap();
            }
            tx.send(ReadStep::Eof).unwrap();
        });

        for i in 0..1000usize {
            assert_eq!(
                reader.read_line_until(deadline_in(2000)).unwrap(),
                TimedLine::Line(format!("line-{i}"))
            );
        }
        assert_eq!(
            reader.read_line_until(deadline_in(500)).unwrap(),
            TimedLine::Eof
        );
        producer.join().unwrap();
        drop(reader);
    }

    #[cfg(unix)]
    #[test]
    fn real_child_stdout_timeout_kill_and_join() {
        use std::process::{Command, Stdio};

        let mut child = Command::new("/bin/sh")
            .args(["-c", "printf 'ready\\n'; exec sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sh");
        let stdout = child.stdout.take().expect("stdout");
        let mut reader = TimedLineReader::spawn("test-child-pipe".to_owned(), stdout).unwrap();

        assert_eq!(
            reader.read_line_until(deadline_in(2000)).unwrap(),
            TimedLine::Line("ready".to_owned())
        );

        let started = Instant::now();
        let got = reader
            .read_line_until(deadline_in(100))
            .expect("stalled child must time out");
        assert_eq!(got, TimedLine::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(800));

        let _ = child.kill();
        let _ = child.wait();
        let close_started = Instant::now();
        drop(reader);
        assert!(
            close_started.elapsed() < Duration::from_millis(500),
            "closing reader after child kill took too long"
        );
    }

    #[cfg(unix)]
    #[test]
    fn real_child_with_grandchild_holding_stdout_does_not_hang_on_drop() {
        use std::process::{Command, Stdio};

        let mut child = Command::new("/bin/sh")
            .args(["-c", "sleep 30 & echo $!; exec sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sh");
        let stdout = child.stdout.take().expect("stdout");
        let mut reader = TimedLineReader::spawn("test-grandchild-pipe".to_owned(), stdout).unwrap();

        let TimedLine::Line(pid_line) = reader.read_line_until(deadline_in(2000)).unwrap() else {
            panic!("grandchild pid line");
        };
        let grandchild_pid: i32 = pid_line.trim().parse().expect("valid pid");

        let got = reader
            .read_line_until(deadline_in(60))
            .expect("stalled child must time out");
        assert_eq!(got, TimedLine::TimedOut);

        let _ = child.kill();
        let _ = child.wait();

        // Grandchild still holds stdout open; close must return immediately instead of hanging.
        let close_started = Instant::now();
        drop(reader);
        let close_elapsed = close_started.elapsed();

        unsafe {
            libc::kill(grandchild_pid as libc::pid_t, libc::SIGKILL);
        }

        assert!(
            close_elapsed < Duration::from_millis(200),
            "dropping the reader hung while grandchild held stdout open: {close_elapsed:?}"
        );
    }
}
