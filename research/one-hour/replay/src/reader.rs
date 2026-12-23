// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Reads the blocks from the disk, unpacks them and takes them apart, a few blocks ahead of the replay, on a thread of its own.

use {
    crate::{
        engine::Look,
        window::{Row, Window, forget},
    },
    bytes::Bytes,
    crossbeam_channel::{Receiver, bounded},
    solana_entry::{block_component::ParsedBlockComponent, entry::EntryView},
    std::{any::Any, fs::File, os::unix::fs::FileExt, sync::Arc},
};

pub struct Part {
    pub content: ParsedBlockComponent,
}

pub struct Block {
    pub slot: u64,
    pub parts: Vec<Part>,
    /// what the engine prepared when the block arrived
    pub prepared: Option<Box<dyn Any + Send>>,
}

/// A change of one bit somewhere in a block, to see that the replay notices it.
pub type Spoil = Arc<dyn Fn(u64, &mut Vec<Vec<u8>>) + Send + Sync>;

/// How many blocks may wait. A block has about 0.25 MB.
const AHEAD: usize = 64;

pub struct Reader {
    blocks: Receiver<Result<Block, String>>,
}

impl Reader {
    /// Nothing is read before something arrives in `go`: that is when the clock starts.
    pub fn start(window: Arc<Window>, go: Receiver<()>, look: Option<Look>, spoil: Option<Spoil>, #[cfg(feature = "refuse")] refuse: Option<Arc<crate::refuse::Refuse>>) -> Self {
        let path = window.dir.join("blocks.bin");
        // whatever an earlier run left in memory: the blocks come from the disk
        forget(&path);
        let file = File::open(&path).expect("blocks.bin");
        let (send, blocks) = bounded(AHEAD);
        std::thread::Builder::new()
            .name("reader".into())
            .spawn(move || {
                if go.recv().is_err() {
                    return;
                }
                #[cfg(feature = "refuse")]
                let rows: Vec<_> = window.blocks().collect();
                for row in window.blocks() {
                    #[cfg(feature = "refuse")]
                    if let Some(refuse) = &refuse {
                        let i = rows.iter().position(|r| r.slot == row.slot).unwrap();
                        let blocks = refuse.before(&rows, i, |row, spoil| read(&file, row, spoil).unwrap());
                        let any = !blocks.is_empty();
                        for mut block in blocks {
                            block.prepared = look.as_ref().and_then(|look| look(&block));
                            if send.send(Ok(block)).is_err() {
                                return;
                            }
                        }
                        // another version of a block comes only when the first one was refused
                        if any {
                            refuse.wait();
                        }
                    }
                    let block = read(&file, row, spoil.as_ref()).map(|mut block| {
                        block.prepared = look.as_ref().and_then(|look| look(&block));
                        block
                    });
                    let bad = block.is_err();
                    if send.send(block.map_err(|e| format!("slot {}: {e}", row.slot))).is_err() || bad {
                        return;
                    }
                }
            })
            .unwrap();
        Self { blocks }
    }
    pub fn next(&self) -> Option<Result<Block, String>> {
        self.blocks.recv().ok()
    }
}

fn read(file: &File, row: &Row, spoil: Option<&Spoil>) -> Result<Block, String> {
    let mut bytes = vec![0; row.len];
    file.read_exact_at(&mut bytes, row.at).map_err(|e| e.to_string())?;
    if row.packed {
        bytes = zstd::bulk::decompress(&bytes, row.unpacked).map_err(|e| e.to_string())?;
    }
    if bytes.len() != row.unpacked {
        return Err("wrong length".into());
    }
    // u32 number of parts, u32 length of each, zeros up to a multiple of 8, then the parts
    let number = |i: usize| bytes.get(4 * i..4 * i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("cut off");
    let count = number(0)?;
    if count != row.parts {
        return Err("wrong number of parts".into());
    }
    let lengths = (1..=count).map(number).collect::<Result<Vec<_>, _>>()?;
    let mut at = (4 + 4 * count).next_multiple_of(8);
    let mut parts = Vec::with_capacity(count);
    if let Some(spoil) = spoil {
        let mut raw = Vec::with_capacity(count);
        for len in lengths {
            raw.push(bytes.get(at..at + len).ok_or("cut off")?.to_vec());
            at += len;
        }
        spoil(row.slot, &mut raw);
        for part in raw {
            parts.push(take_apart(Bytes::from(part))?);
        }
    } else {
        // views into one buffer, nothing is copied
        let bytes = Bytes::from(bytes);
        for len in lengths {
            if at + len > bytes.len() {
                return Err("cut off".into());
            }
            parts.push(take_apart(bytes.slice(at..at + len))?);
            at += len;
        }
    }
    Ok(Block { slot: row.slot, parts, prepared: None })
}

/// The entries of one block, read outside of the replay.
pub fn block(window: &Window, slot: u64) -> Vec<EntryView<Bytes>> {
    let file = File::open(window.dir.join("blocks.bin")).expect("blocks.bin");
    let block = read(&file, window.row(slot), None).expect("a recorded block");
    block.parts.into_iter().flat_map(entries).collect()
}

/// None, if the part is a marker.
pub fn entries(part: Part) -> Vec<EntryView<Bytes>> {
    match part.content {
        ParsedBlockComponent::EntryBatch(entries) => entries,
        ParsedBlockComponent::BlockMarker(_) => vec![],
    }
}

pub fn take_apart(bytes: Bytes) -> Result<Part, String> {
    let content = solana_entry::block_component_parser::parse(bytes).map_err(|e| format!("a part of the block cannot be read: {e:?}"))?;
    Ok(Part { content })
}
