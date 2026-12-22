//! Test-only binary transport. Keep one loaded runner per bank fixture.
//! The adapter still checks each returned byte against the instruction context.
use super::{MEMO, Output, TOKEN};
use solana_pubkey::Pubkey;
use std::{
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};



static MEMO_WORKER: Mutex<Option<Worker>> = Mutex::new(None);
static TOKEN_WORKER: Mutex<Option<Worker>> = Mutex::new(None);

// The pinned experiment also accepts a full three-account Transfer frame.
const MAX_INPUT: usize = 1 << 20;
const LOG_LIMIT: usize = 10_000;
const PREFIX: &str = "Program log: ";
const MAX_MESSAGES: usize = LOG_LIMIT / PREFIX.len();

// The high bit marks one fixed TransferChecked frame. Only the four
// zero-filled, unmapped realloc reservations are absent from its body.
const GAP: usize = 10_240;
const COMPACT: usize = 904;
const TOKEN_TAG: u64 = (1u64 << 63) | COMPACT as u64;
pub(super) static COMPACT_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZERO_GAP: [u8; GAP] = [0; GAP];

fn compact_request(plain: &[u8], budget: u64) -> Option<[u8; 24 + COMPACT]> {
    if plain.len() != COMPACT + 4 * GAP || plain[..8] != 4u64.to_le_bytes() {
        return None;
    }
    let mut frame = [0u8; 24 + COMPACT];
    frame[..8].copy_from_slice(&budget.to_le_bytes());
    frame[8..16].copy_from_slice(&32768u64.to_le_bytes());
    frame[16..24].copy_from_slice(&TOKEN_TAG.to_le_bytes());
    let mut header = 8usize;
    let mut start = 0;
    for (i, len) in [165usize, 82, 165, 0].into_iter().enumerate() {
        let meta = plain.get(header..header + 88)?;
        let pointer = plain.len() - 32 + i * 8;
        if meta[0] != 255
            || meta[1..4].iter().any(|&b| b > 1)
            || meta[4..8] != [0; 4]
            || meta[80..88] != (len as u64).to_le_bytes()
            || plain[pointer..pointer + 8] != (super::INPUT + header as u64).to_le_bytes()
        {
            return None;
        }
        let end = header + 88 + len;
        let next = end + GAP;
        let rent = next.next_multiple_of(8);
        if plain.get(end..next)? != &ZERO_GAP[..]
            || plain.get(next..rent)?.iter().any(|&b| b != 0)
            || plain.get(rent..rent + 8)? != u64::MAX.to_le_bytes()
        {
            return None;
        }
        frame[24 + start - i * GAP..24 + end - i * GAP].copy_from_slice(&plain[start..end]);
        start = next;
        header = rent + 8;
    }
    let tail = plain.get(header..)?;
    if tail.len() != 88
        || tail[..8] != 10u64.to_le_bytes()
        || tail[8] != 12
        || &tail[18..50] != TOKEN.as_ref()
        || tail[50..56] != [0; 6]
    {
        return None;
    }
    frame[24 + start - 4 * GAP..].copy_from_slice(&plain[start..]);
    Some(frame)
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (first, rest) = bytes.split_at_checked(len)?;
    *bytes = rest;
    Some(first)
}

fn word(bytes: &mut &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(take(bytes, 8)?.try_into().ok()?))
}

fn size(bytes: &mut &[u8]) -> Option<usize> {
    usize::try_from(word(bytes)?).ok()
}

fn decode(
    mut bytes: &[u8],
    budget: u64,
    plain_len: usize,
    expected_regions: usize,
) -> Option<Output> {
    let code = word(&mut bytes)?;
    let units = word(&mut bytes)?;
    let steps = word(&mut bytes)?;
    let nmsg = size(&mut bytes)?;
    let nreg = size(&mut bytes)?;
    if units == 0
        || units > budget
        || steps > units
        || nmsg > MAX_MESSAGES
        || nreg != expected_regions
    {
        return None;
    }
    let mut messages = Vec::with_capacity(nmsg);
    let mut available = LOG_LIMIT;
    for _ in 0..nmsg {
        let n = size(&mut bytes)?;
        available = available.checked_sub(n)?;
        let msg = std::str::from_utf8(take(&mut bytes, n)?).ok()?;
        if !msg.starts_with(PREFIX) {
            return None;
        }
        messages.push(msg.to_owned());
    }
    let mut regions = Vec::with_capacity(nreg);
    let mut remaining = plain_len;
    for _ in 0..nreg {
        let address = word(&mut bytes)?;
        let len = size(&mut bytes)?;
        remaining = remaining.checked_sub(len)?;
        address.checked_add(len as u64)?;
        regions.push((address, take(&mut bytes, len)?.to_vec()));
    }
    if !bytes.is_empty() {
        return None;
    }
    Some(Output {
        units,
        steps,
        code,
        messages,
        regions,
    })
}

struct Worker {
    binary: PathBuf,
    elf: PathBuf,
    secondary: Option<PathBuf>,
    child: Child,
    output: BufReader<ChildStdout>,
    request_buf: Vec<u8>,
    reply: Vec<u8>,
    compact: bool,
}

impl Worker {
    fn start(binary: &Path, elf: &Path, secondary: Option<&Path>) -> Option<Self> {
        let mut command = Command::new(binary);
        if let Some(second) = secondary {
            command.arg("jit-bank-pair").arg(elf).arg(second);
        } else {
            command.arg("jit-bank").arg(elf);
        }
        let mut child = command
            .env("MAINNET", "1")
            .env("JIT_METER", "1")
            .env("REGION_REPORT", "0")
            .env("MATERIALIZE", "0")
            .env("CASE_TIMES", "0")
            .env("REPORT_BINDINGS", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .ok()?;
        // Read the length and payload from one buffered stream. A
        // partially received header must still be completed by read_exact.
        let output = BufReader::with_capacity(2048, child.stdout.take()?);
        Some(Self {
            binary: binary.to_owned(),
            elf: elf.to_owned(),
            secondary: secondary.map(Path::to_path_buf),
            child,
            output,
            request_buf: Vec::new(),
            reply: Vec::new(),
            compact: false,
        })
    }

    fn request(&mut self, plain: &[u8], budget: u64, regions: usize) -> Option<Output> {
        let input = self.child.stdin.as_mut()?;
        let compact = if self.compact && regions == 9 {
            compact_request(plain, budget)
        } else {
            None
        };
        if let Some(frame) = compact {
            input.write_all(&frame).ok()?;
            COMPACT_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        } else {
            // Select the existing wire format before writing any request bytes.
            // Never replay an instruction after a failed compact exchange.
            let mut header = [0u8; 24];
            header[..8].copy_from_slice(&budget.to_le_bytes());
            header[8..16].copy_from_slice(&32768u64.to_le_bytes());
            let tag = if self.secondary.is_some() && matches!(regions, 7 | 9) {
                1u64 << 62
            } else {
                0
            };
            header[16..].copy_from_slice(&(tag | plain.len() as u64).to_le_bytes());
            // A small request fits in a single pipe write. Keep full token
            // frames on the two-slice path to avoid a large scratch copy.
            if plain.len() <= 1024 {
                self.request_buf.clear();
                self.request_buf.extend_from_slice(&header);
                self.request_buf.extend_from_slice(plain);
                input.write_all(&self.request_buf).ok()?;
            } else {
                input.write_all(&header).ok()?;
                input.write_all(plain).ok()?;
            }
        }
        input.flush().ok()?;

        self.read_answer(budget, plain.len(), regions)?
    }

    // Outer None signals a broken stream. An empty rejection is itself a
    // complete response and does not truncate any later frames in a group.
    fn read_answer(
        &mut self,
        budget: u64,
        plain_len: usize,
        regions: usize,
    ) -> Option<Option<Output>> {
        let output = &mut self.output;
        let mut length = [0u8; 8];
        output.read_exact(&mut length).ok()?;
        let n = usize::try_from(u64::from_le_bytes(length)).ok()?;
        // The leading size excludes itself. A zero frame rejects the request.
        if n == 0 {
            return Some(None);
        }
        let max = plain_len + LOG_LIMIT + 8 * (5 + MAX_MESSAGES + 2 * regions);
        if !(40..=max).contains(&n) {
            return None;
        }
        self.reply.resize(n, 0);
        output.read_exact(&mut self.reply).ok()?;
        decode(&self.reply, budget, plain_len, regions).map(Some)
    }

    fn request_stop(&mut self) -> bool {
        let Some(mut input) = self.child.stdin.take() else {
            return false;
        };
        if input
            .write_all(&[0; 24])
            .and_then(|_| input.flush())
            .is_err()
        {
            return false;
        }
        true
    }

    fn wait_for_exit(&mut self, deadline: Instant) -> bool {
        checked_exit(&mut self.child, deadline)
    }
}

// Wait on the owned, unreaped child. A readable pidfd is a wake-up,
// never a substitute for checking the actual exit status. An unsupported
// kernel or blocked syscall falls back to the same bounded status loop.
#[cfg(target_os = "linux")]
fn await_exit_notification(child: &Child, deadline: Instant) {
    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        io::Errno,
        process::{Pid, PidfdFlags, pidfd_open},
    };
    let Ok(fd) = pidfd_open(Pid::from_child(child), PidfdFlags::empty()) else {
        return;
    };
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        let Ok(timeout) = Timespec::try_from(remaining) else {
            return;
        };
        let mut events = [PollFd::new(&fd, PollFlags::IN)];
        match poll(&mut events, Some(&timeout)) {
            Err(Errno::INTR) => continue,
            _ => return,
        }
    }
}

fn checked_exit(child: &mut Child, deadline: Instant) -> bool {
    #[cfg(target_os = "linux")]
    await_exit_notification(child, deadline);
    let mut pause = Duration::from_micros(50);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(pause.min(deadline.saturating_duration_since(Instant::now())));
                pause = (pause * 2).min(Duration::from_millis(2));
            }
            _ => return false,
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // A broken transport must not leave a child or a stale partial frame.
        // Always use the owned Child handle, including on protocol errors.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub(super) fn run(
    binary: &Path,
    memo: &Path,
    token: &Path,
    plain: &[u8],
    budget: u64,
    program: Pubkey,
) -> Option<Output> {
    let pair = true;
    let secondary = pair.then_some(token);
    let token_regions = if plain.get(..8) == Some(3u64.to_le_bytes().as_slice()) {
        7
    } else {
        9
    };
    let (slot, elf, regions) = if program == MEMO {
        (&MEMO_WORKER, memo, 1)
    } else if program == TOKEN && pair {
        (&MEMO_WORKER, memo, token_regions)
    } else if program == TOKEN {
        (&TOKEN_WORKER, token, token_regions)
    } else {
        return None;
    };
    if plain.is_empty() || plain.len() > MAX_INPUT || budget == 0 {
        return None;
    }
    let mut guard = slot.lock().ok()?;
    // Return the child to its slot only after a complete, validated response.
    // A failed request is never retried.
    let mut worker = guard
        .take()
        .or_else(|| Worker::start(binary, elf, secondary))?;
    if worker.binary != binary || worker.elf != elf || worker.secondary.as_deref() != secondary {
        return None;
    }
    let result = worker.request(plain, budget, regions)?;
    *guard = Some(worker);
    Some(result)
}

// In this serial fixture the paired worker is kept only after a valid
// complete response. A missing worker forces the ordinary binding path.
// Do not reap it here. Exit and broken-stream checks remain mandatory.
#[cfg(feature = "local-entries")]
pub(crate) fn has_pair() -> bool {
    MEMO_WORKER.lock().is_ok_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|worker| worker.secondary.is_some())
    })
}

pub(super) fn finish() -> bool {
    // Each worker is owned by this probe. Request both exits before waiting.
    // Report errors from either one and keep a common bounded deadline.
    let mut workers = [&MEMO_WORKER, &TOKEN_WORKER].map(|slot| {
        slot.lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut ok = true;
    for worker in workers.iter_mut().flatten() {
        ok &= worker.request_stop();
    }
    for worker in workers.iter_mut().flatten() {
        ok &= worker.wait_for_exit(deadline);
    }
    ok
}


pub(super) fn child_check(cpu:usize)->usize {
    let mut n=0;
    for lock in [&MEMO_WORKER,&TOKEN_WORKER] {
        if let Some(w)=lock.lock().unwrap().as_ref(){crate::affinity::child(&w.child,cpu);n+=1;}
    }
    n
}
