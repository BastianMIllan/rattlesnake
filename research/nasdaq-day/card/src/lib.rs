// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Ed25519 signature checks on a graphics card (NVIDIA, through the driver's own library, which is looked for at run time).
//!
//! The answer for a signature is that of `verify_strict` of ed25519-dalek; `kernel/kernel.c` says how. A caller that needs certainty about a refusal checks
//! that signature again on the processor: whatever goes wrong on the way to the card and back becomes "not right", never "right".
//!
//! ```no_run
//! let mut card = sigcard::Card::open(35_000, 12 << 20, 3)?; // most signatures and most bytes of a batch, batches
//! card.warm(std::time::Duration::from_millis(400))?; // only if the first batch has to be as fast as the others
//! let batch = card.free().unwrap();
//! let (bytes, rows) = card.fill(batch);
//! // bytes: whole transactions, or a whole block as it came. rows: where the 64 bytes of a signature, the 32 bytes of its key and its message begin in
//! // `bytes`, and how long the message is.
//! # let (used, signatures) = (0, 0);
//! card.start(batch, used, signatures);
//! while let Some(done) = card.wait() { // or `poll`, which does not wait
//!     assert!(done.answers.iter().all(|right| *right == 1));
//! }
//! # Ok::<(), String>(())
//! ```
//! All calls come from one thread, and none of them waits for the card except `open`, `warm`, `wait` and `drop`.

mod cuda;

use {
    cuda::{Address, Any, Api},
    std::{
        collections::VecDeque,
        ffi::{CStr, CString, c_int, c_uint},
        ptr::null_mut,
        time::{Duration, Instant},
    },
};

/// The program for the card, made from kernel/kernel.c by kernel/make.sh. The driver compiles it for the card that is there.
const PROGRAM: &str = include_str!("../kernel/kernel.ptx");
/// entries of the table of the base point, and bytes of each
const BASE: (usize, usize) = ((1 << 14) + 1, 96);
/// bytes on the card for each signature: 17 entries of 128 bytes, and a point with the 32 bytes of R
const TABLE: usize = 17 * 128;
const POINT: usize = 128;
/// signatures that share a division, as in kernel.c
const SHARE: usize = 16;
/// Room behind the last byte: the number of the launch stands there, and the program reads whole words.
const BEHIND: usize = 256;
/// in front of the answers: the number of the launch and how many signatures it had
const HEAD: usize = 16;
/// Signatures of one launch, at most. The card also draws the screen, and a launch keeps it from that: this many take an RTX 4070 SUPER less than 20 ms.
const MOST: usize = 1 << 18;
/// The card's memory that all batches together may take
const MEMORY: usize = 2 << 30;
/// Signatures with their answers, made by `check known`: each is 64 bytes, the key (32), length of the message (2), answer (1), message.
const KNOWN: &[u8] = include_bytes!("../kernel/known.bin");
/// threads of a block
const BLOCK: usize = 128;
/// how long `wait` sleeps before it asks again
const PAUSE: Duration = Duration::from_micros(50);
/// A card that has not answered so long after a start does not work any more. A batch takes some milliseconds, and up to 0.3 seconds after a rest.
const PATIENCE: Duration = Duration::from_secs(2);

struct Batch {
    bytes: *mut u8,
    rows: *mut [u32; 4],
    answers: *mut u8,
    bytes_there: Address,
    rows_there: Address,
    points_there: Address,
    tables_there: Address,
    answers_there: Address,
    stream: Any,
    event: Any,
    launch: u32,
    signatures: usize,
    /// the card has this batch and will say when it is done
    asked: bool,
    since: Instant,
}

pub struct Card {
    api: Api,
    context: Any,
    check: Any,
    finish: Any,
    base: Address,
    batches: Vec<Batch>,
    free: Vec<usize>,
    running: VecDeque<usize>,
    /// the batch whose answers were handed out last: it is free again at the next call
    shown: Option<usize>,
    most_signatures: usize,
    most_bytes: usize,
    launches: u32,
    broken: Option<String>,
    /// It has not answered in time, and may still write into its batches: nobody reads or frees them any more.
    silent: bool,
    /// the answers of a card that does not work
    nothing: Vec<u8>,
    /// for tests: this step of every start is left out (1 to 5: both copies to the card, both programs, the copy of the answers)
    #[doc(hidden)]
    pub leave_out: usize,
    pub name: String,
}

// Every call makes the context of the card the one of its thread, so a card may move to another thread.
unsafe impl Send for Card {}

pub struct Done<'a> {
    pub batch: usize,
    /// one for each row: 1 = right
    pub answers: &'a [u8],
}

impl Card {
    /// `most_signatures` and `most_bytes`: of one batch. Waits until the card is ready (some seconds when the driver compiles the program for the first time).
    pub fn open(most_signatures: usize, most_bytes: usize, batches: usize) -> Result<Self, String> {
        if most_signatures == 0 || most_signatures > MOST || most_bytes == 0 || batches == 0 {
            return Err(format!("a card takes 1 to {MOST} signatures in a batch"));
        }
        let memory = (most_signatures * (TABLE + POINT + 17) + most_bytes + BEHIND).saturating_mul(batches);
        if most_bytes > MEMORY || memory > MEMORY {
            return Err(format!("{batches} batches of this size take {} MB of the card's memory, more than {}", memory >> 20, MEMORY >> 20));
        }
        let api = Api::load()?;
        let ok = |what: &str, code| api.check(what, code);
        unsafe {
            ok("cuInit", (api.init)(0))?;
            let mut device = 0;
            ok("cuDeviceGet", (api.device)(&mut device, 0))?;
            let mut name = [0; 128];
            ok("cuDeviceGetName", (api.device_name)(name.as_mut_ptr(), 127, device))?;
            let mut context = null_mut();
            ok("cuCtxCreate", (api.context)(&mut context, cuda::SCHED_BLOCKING_SYNC, device))?;
            // from here on `drop` gives everything back that belongs to the context
            let mut card = Self {
                api,
                context,
                check: null_mut(),
                finish: null_mut(),
                base: 0,
                batches: vec![],
                free: (0..batches).rev().collect(),
                running: VecDeque::new(),
                shown: None,
                most_signatures,
                most_bytes,
                launches: 0,
                broken: None,
                silent: false,
                nothing: vec![0; most_signatures],
                leave_out: 0,
                name: CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned(),
            };
            let module = card.program(PROGRAM)?;
            let base_table = card.function(module, "base_table")?;
            (card.check, card.finish) = (card.function(module, "check")?, card.function(module, "finish")?);
            card.base = card.take(BASE.0 * BASE.1)?;
            for _ in 0..batches {
                let batch = card.batch()?;
                card.batches.push(batch);
            }
            let stream = card.batches[0].stream;
            let (mut base, mut count) = (card.base, BASE.0 as u32);
            card.launch(base_table, BASE.0, stream, &mut [(&raw mut base).cast(), (&raw mut count).cast()])?;
            // the known signatures need this table, and they wait for it: they are in the same stream
            card.known()?;
            Ok(card)
        }
    }

    /// Checks the known signatures, as many times as a batch has room for (up to 8,192 of them, so that every part of the card has some).
    fn known(&mut self) -> Result<(), String> {
        let mut list = vec![];
        let mut rest = KNOWN;
        while !rest.is_empty() {
            let end = 99 + u16::from_le_bytes([rest[96], rest[97]]) as usize;
            list.push(&rest[..end]);
            rest = &rest[end..];
        }
        let (mut at, mut n, mut want) = (0, 0, vec![]);
        let batch = self.free().unwrap();
        let (bytes, rows) = self.fill(batch);
        // 0 to 3 bytes between two cases, so that they begin at every place of a word
        for case in list.iter().cycle().take(8192) {
            let start = at + n % 4;
            if n == rows.len() || start + case.len() > bytes.len() {
                break;
            }
            bytes[start..start + case.len()].copy_from_slice(case);
            let start32 = start as u32;
            rows[n] = [start32, start32 + 64, start32 + 99, case.len() as u32 - 99];
            want.push(case[98]);
            at = start + case.len();
            n += 1;
        }
        self.start(batch, at, n);
        let same = self.wait().is_some_and(|done| done.answers == want);
        if !same && self.broken.is_none() {
            // from now on all answers are "not right"
            self.broken = Some("this card gives wrong answers".into());
        }
        self.broken.clone().map_or(Ok(()), Err)
    }

    unsafe fn program(&self, text: &str) -> Result<Any, String> {
        let text = CString::new(text).unwrap();
        let mut log = vec![0u8; 1 << 14];
        let mut names = [cuda::JIT_ERROR_LOG, cuda::JIT_ERROR_LOG_SIZE];
        let mut values = [log.as_mut_ptr().cast(), log.len() as Any];
        let mut module = null_mut();
        let code = unsafe { (self.api.module)(&mut module, text.as_ptr().cast(), 2, names.as_mut_ptr(), values.as_mut_ptr()) };
        self.api.check("the program for the card", code).map_err(|e| format!("{e} {}", String::from_utf8_lossy(&log).trim_end_matches('\0')))?;
        Ok(module)
    }

    unsafe fn function(&self, module: Any, name: &str) -> Result<Any, String> {
        let mut function = null_mut();
        self.api.check(name, unsafe { (self.api.function)(&mut function, module, CString::new(name).unwrap().as_ptr()) })?;
        Ok(function)
    }

    unsafe fn take(&self, bytes: usize) -> Result<Address, String> {
        let mut at = 0;
        self.api.check("memory of the card", unsafe { (self.api.take)(&mut at, bytes) })?;
        Ok(at)
    }

    unsafe fn batch(&self) -> Result<Batch, String> {
        let pinned = |bytes: usize| {
            let mut at = null_mut();
            self.api.check("memory for the copies", unsafe { (self.api.take_pinned)(&mut at, bytes, 0) })?;
            unsafe { at.cast::<u8>().write_bytes(0, bytes) };
            Ok::<_, String>(at)
        };
        let n = self.most_signatures;
        let (mut stream, mut event) = (null_mut(), null_mut());
        unsafe {
            self.api.check("cuStreamCreate", (self.api.stream)(&mut stream, 0))?;
            self.api.check("cuEventCreate", (self.api.event)(&mut event, cuda::EVENT_DISABLE_TIMING))?;
            Ok(Batch {
                bytes: pinned(self.most_bytes + BEHIND)?.cast(),
                rows: pinned((n + 1) * 16)?.cast(),
                answers: pinned(HEAD + n)?.cast(),
                bytes_there: self.take(self.most_bytes + BEHIND)?,
                rows_there: self.take((n + 1) * 16)?,
                points_there: self.take(n * POINT)?,
                tables_there: self.take(n * TABLE)?,
                answers_there: self.take(HEAD + n)?,
                stream,
                event,
                launch: 0,
                signatures: 0,
                asked: false,
                since: Instant::now(),
            })
        }
    }

    unsafe fn launch(&self, function: Any, threads: usize, stream: Any, arguments: &mut [Any]) -> Result<(), String> {
        let blocks = threads.div_ceil(BLOCK) as c_uint;
        let code = unsafe { (self.api.launch)(function, blocks, 1, 1, BLOCK as c_uint, 1, 1, 0, stream, arguments.as_mut_ptr(), null_mut()) };
        self.api.check("cuLaunchKernel", code)
    }

    /// Keeps the card busy with the known signatures for so long. A card that has done nothing for some seconds saves power: its first launches take more than
    /// ten times as long, and it needs about a third of a second of work to come back to its full speed. No batch may be running.
    pub fn warm(&mut self, time: Duration) -> Result<(), String> {
        assert!(self.running.is_empty(), "a batch is running");
        let clock = Instant::now();
        while clock.elapsed() < time {
            self.known()?;
        }
        Ok(())
    }

    /// A batch that can be filled, if there is one: the same one until it is started. Then it is taken until its answers have been handed out.
    pub fn free(&mut self) -> Option<usize> {
        self.put_back();
        self.free.last().copied()
    }

    fn put_back(&mut self) {
        if let Some(batch) = self.shown.take() {
            self.free.push(batch);
        }
    }

    /// The memory of a free batch, with what the last launch left in it: `bytes` holds whole transactions one after the other, a row says where the 64 bytes of
    /// a signature, the 32 bytes of its key and its message begin in `bytes`, and how long the message is.
    pub fn fill(&mut self, batch: usize) -> (&mut [u8], &mut [[u32; 4]]) {
        assert!(self.free.contains(&batch), "this batch is not free");
        let b = &self.batches[batch];
        unsafe { (std::slice::from_raw_parts_mut(b.bytes, self.most_bytes), std::slice::from_raw_parts_mut(b.rows, self.most_signatures)) }
    }

    /// Hands a filled batch to the card. If the card does not take it, all its answers are "not right" and `broken` says why.
    pub fn start(&mut self, batch: usize, bytes: usize, signatures: usize) {
        assert!(bytes <= self.most_bytes && signatures <= self.most_signatures, "more than this card was opened for");
        let place = self.free.iter().position(|b| *b == batch).expect("this batch is not free");
        self.free.remove(place);
        self.launches = self.launches % u32::MAX + 1; // never 0
        let b = &mut self.batches[batch];
        (b.launch, b.signatures, b.asked, b.since) = (self.launches, signatures, false, Instant::now());
        // The answers of an earlier launch are never taken for those of this one, and the program looks for the number of the launch behind the bytes and behind
        // the rows: if one of the copies did not take place, nothing is right.
        unsafe {
            b.answers.write_bytes(0, HEAD + signatures);
            b.bytes.add(bytes.next_multiple_of(4)).cast::<u32>().write(b.launch);
            b.rows.add(signatures).write([b.launch; 4]);
        }
        self.running.push_back(batch);
        if signatures == 0 || self.broken.is_some() {
            return;
        }
        match unsafe { self.send(batch, bytes, signatures) } {
            Ok(()) => self.batches[batch].asked = true,
            Err(e) => self.broken = Some(e),
        }
    }

    unsafe fn send(&self, batch: usize, bytes: usize, signatures: usize) -> Result<(), String> {
        let (api, b) = (&self.api, &self.batches[batch]);
        let ok = |what: &str, code| api.check(what, code);
        let (mut there, mut size, mut rows, mut count) = (b.bytes_there, bytes as u32, b.rows_there, signatures as u32);
        let (mut base, mut tables, mut points, mut answers) = (self.base, b.tables_there, b.points_there, b.answers_there);
        let stride = signatures.div_ceil(SHARE);
        let (mut apart, mut launch) = (stride as u32, b.launch);
        let [bytes_at, rows_at, base_at, tables_at, points_at] = [&raw mut there, &raw mut rows, &raw mut base, &raw mut tables, &raw mut points].map(|a| a.cast());
        let (size_at, count_at, apart_at, launch_at) = ((&raw mut size).cast(), (&raw mut count).cast(), (&raw mut apart).cast(), (&raw mut launch).cast());
        unsafe {
            ok("cuCtxSetCurrent", (api.context_use)(self.context))?;
            // if the last program ran only in part, a signature that it did not come to would have the answer of the launch before
            ok("clear the answers", (api.clear)(b.answers_there, 0, HEAD + signatures, b.stream))?;
            for step in (1..=5).filter(|step| *step != self.leave_out) {
                match step {
                    1 => ok("copy to the card", (api.to_card)(b.bytes_there, b.bytes.cast(), bytes.next_multiple_of(4) + 4, b.stream))?,
                    2 => ok("copy to the card", (api.to_card)(b.rows_there, b.rows.cast(), (signatures + 1) * 16, b.stream))?,
                    3 => self.launch(self.check, signatures, b.stream, &mut [bytes_at, size_at, rows_at, count_at, base_at, tables_at, points_at, launch_at])?,
                    4 => self.launch(self.finish, stride, b.stream, &mut [points_at, count_at, apart_at, (&raw mut answers).cast(), launch_at])?,
                    _ => ok("copy from the card", (api.from_card)(b.answers.cast(), b.answers_there, HEAD + signatures, b.stream))?,
                }
            }
            ok("cuEventRecord", (api.event_put)(b.event, b.stream))?;
            // the question makes the driver hand everything over now instead of collecting more
            match (api.stream_ready)(b.stream) {
                0 | cuda::NOT_READY => Ok(()),
                code => ok("cuStreamQuery", code),
            }
        }
    }

    /// The answers of the batch that was started first, if the card has them. Does not wait: asking takes less than a microsecond.
    pub fn poll(&mut self) -> Option<Done<'_>> {
        self.put_back();
        self.ready().then(|| self.hand_out())
    }

    /// The same, but sleeps until they are there. None: no batch is running.
    pub fn wait(&mut self) -> Option<Done<'_>> {
        self.put_back();
        if self.running.is_empty() {
            return None;
        }
        // the driver's own way to wait keeps a core busy under WSL
        while !self.ready() {
            std::thread::sleep(PAUSE);
        }
        Some(self.hand_out())
    }

    /// The card is done with the oldest batch, or will never be.
    fn ready(&mut self) -> bool {
        let Some(b) = self.running.front().map(|batch| &self.batches[*batch]) else { return false };
        if !b.asked || self.silent {
            return true;
        }
        let code = unsafe {
            match (self.api.context_use)(self.context) {
                0 => (self.api.event_ready)(b.event),
                code => code,
            }
        };
        if code == cuda::NOT_READY {
            if b.since.elapsed() < PATIENCE {
                return false;
            }
            self.silent = true;
            self.broken = self.broken.take().or(Some(format!("the card has not answered for {} seconds", PATIENCE.as_secs())));
        } else if code != 0 {
            self.broken = self.broken.take().or(self.api.check("the card", code).err());
        }
        true
    }

    fn hand_out(&mut self) -> Done<'_> {
        let batch = self.running.pop_front().unwrap();
        self.shown = Some(batch);
        let b = &self.batches[batch];
        let head = unsafe { std::slice::from_raw_parts(b.answers.cast::<u32>(), 2) };
        if b.asked && self.broken.is_none() && head != [b.launch, b.signatures as u32] {
            self.broken = Some(format!("the card answered for launch {head:?} instead of {:?}", (b.launch, b.signatures)));
        }
        if self.broken.is_some() {
            return Done { batch, answers: &self.nothing[..b.signatures] };
        }
        Done { batch, answers: unsafe { std::slice::from_raw_parts(b.answers.add(HEAD), b.signatures) } }
    }

    /// Batches that were started and whose answers have not been handed out.
    pub fn running(&self) -> usize {
        self.running.len()
    }

    /// Why the card does not work any more. From then on every answer is "not right".
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// For tests: another program, compiled for this card.
    #[doc(hidden)]
    pub fn other(&self, program: &str) -> Result<usize, String> {
        unsafe { self.program(program) }.map(|module| module as usize)
    }

    /// For tests: runs `name` of a program that `other` compiled with `threads` threads. `arguments` are 32-bit numbers behind the places of `input` and
    /// `output`. Gives the time of the launch in seconds.
    #[doc(hidden)]
    pub fn experiment(&self, program: usize, name: &str, input: &[&[u32]], output: &mut [u32], threads: usize, arguments: &[u32]) -> Result<f64, String> {
        let ok = |what: &str, code| self.api.check(what, code);
        let stream = self.batches[0].stream;
        unsafe {
            let function = self.function(program as Any, name)?;
            let mut places = vec![];
            for i in input {
                let at = self.take(size_of_val(*i) + BEHIND)?;
                ok("copy to the card", (self.api.to_card)(at, i.as_ptr().cast(), size_of_val(*i), stream))?;
                places.push(at);
            }
            places.push(self.take(size_of_val(output))?);
            let mut arguments = arguments.to_vec();
            let mut all: Vec<Any> = places.iter_mut().map(|p| (p as *mut Address).cast()).chain(arguments.iter_mut().map(|a| (a as *mut u32).cast())).collect();
            ok("cuStreamSynchronize", (self.api.stream_wait)(stream))?;
            let clock = Instant::now();
            self.launch(function, threads, stream, &mut all)?;
            ok("cuStreamSynchronize", (self.api.stream_wait)(stream))?;
            let time = clock.elapsed().as_secs_f64();
            ok("copy from the card", (self.api.from_card)(output.as_mut_ptr().cast(), *places.last().unwrap(), size_of_val(output), stream))?;
            ok("cuStreamSynchronize", (self.api.stream_wait)(stream))?;
            for at in places {
                (self.api.give_back)(at);
            }
            Ok(time)
        }
    }

    /// How the driver compiled the program: registers of a thread, bytes of its own memory, and threads that a block may have, for `check` and `finish`.
    pub fn compiled(&self) -> [[i32; 3]; 2] {
        [self.check, self.finish].map(|function| {
            [4, 3, 0].map(|which: c_int| {
                let mut value = 0;
                unsafe { (self.api.attribute)(&mut value, which, function) };
                value
            })
        })
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        // every call of the driver might wait for it
        if self.silent {
            return;
        }
        unsafe {
            if (self.api.context_use)(self.context) == 0 {
                for b in &self.batches {
                    (self.api.stream_wait)(b.stream);
                    for at in [b.bytes.cast(), b.rows.cast(), b.answers.cast()] {
                        (self.api.give_back_pinned)(at);
                    }
                }
            }
            (self.api.context_end)(self.context);
        }
    }
}
