//! The durable block log behind a persistent node.
//!
//! One append-only file of stored blocks. Every append is flushed and synced
//! before the node reports the block as submitted, so an acknowledged block
//! survives a crash. A torn final line (a crash mid-write) is truncated away
//! when the log is opened; a malformed line anywhere else is reported as
//! corruption rather than silently skipped, because everything before the tail
//! was acknowledged and must still be there.
//!
//! A line is either `<unix_ms> <hex of the canonical block encoding>` or, for
//! logs written before arrival times were recorded, the bare hex. The time is
//! node metadata, not consensus: it is never committed by the block id and a
//! replay that ignores it produces exactly the same chain.

use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

use drypt_ledger::{Block, Node};
use thiserror::Error;

/// The block log's file name inside a node data directory.
pub const BLOCKS_FILE: &str = "blocks.log";

/// Why the block log could not be opened, replayed or appended to.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("node store {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("node store {path} is corrupt at line {line}: {reason}")]
    Corrupt {
        path: PathBuf,
        line: u64,
        reason: String,
    },
}

/// An append-only block log. Cheap to clone; every append opens the file in
/// append mode, so writes always land whole at the end.
#[derive(Clone, Debug)]
pub struct BlockLog {
    path: PathBuf,
}

impl BlockLog {
    /// Opens the log in `dir` (creating the directory and file if needed) and
    /// returns every stored block plus a handle for appending more.
    ///
    /// A torn final line is truncated back to the last complete block. Any
    /// other undecodable line is an error: it sits before acknowledged data.
    #[allow(clippy::type_complexity)]
    pub fn open(dir: &Path) -> Result<(Vec<(Block, Option<u64>)>, Self), StoreError> {
        std::fs::create_dir_all(dir).map_err(|source| StoreError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = dir.join(BLOCKS_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| StoreError::Io {
                path: path.clone(),
                source,
            })?;
        let len = file
            .metadata()
            .map_err(|source| StoreError::Io {
                path: path.clone(),
                source,
            })?
            .len();

        let mut blocks = Vec::new();
        let mut good = 0u64;
        let mut line = 0u64;
        {
            let mut reader = BufReader::new(&file);
            let mut raw = String::new();
            loop {
                raw.clear();
                let read = reader.read_line(&mut raw).map_err(|source| StoreError::Io {
                    path: path.clone(),
                    source,
                })?;
                if read == 0 {
                    break;
                }
                line += 1;
                match decode_line(&raw) {
                    Ok(stored) => {
                        blocks.push(stored);
                        good += read as u64;
                    }
                    // No newline means the write was cut short: only that tail
                    // may be dropped, and only because nothing acknowledged it.
                    Err(_) if !raw.ends_with('\n') => break,
                    Err(reason) => {
                        return Err(StoreError::Corrupt { path, line, reason });
                    }
                }
            }
        }

        if good < len {
            file.set_len(good).map_err(|source| StoreError::Io {
                path: path.clone(),
                source,
            })?;
        }
        Ok((blocks, Self { path }))
    }

    /// Appends one block durably: written, flushed and synced before it
    /// returns. On failure the file is rolled back to its previous length, so
    /// a later append can never land after a torn line.
    pub fn append(&mut self, block: &Block, observed_at: u64) -> Result<(), StoreError> {
        let mut file = OpenOptions::new()
            .append(true)
            .open(&self.path)
            .map_err(|source| StoreError::Io {
                path: self.path.clone(),
                source,
            })?;
        let start = file
            .metadata()
            .map_err(|source| StoreError::Io {
                path: self.path.clone(),
                source,
            })?
            .len();
        // One buffer holds the whole line: no intermediate hex String.
        let mut line = Vec::with_capacity(64 + block.encode().len() * 2);
        let _ = write!(line, "{observed_at} ");
        line.extend_from_slice(hex::encode(block.encode()).as_bytes());
        line.push(b'\n');
        let written = file
            .write_all(&line)
            .and_then(|()| file.flush())
            .and_then(|()| file.sync_data());
        if let Err(source) = written {
            let _ = file.set_len(start);
            return Err(StoreError::Io {
                path: self.path.clone(),
                source,
            });
        }
        Ok(())
    }

    /// Drops the last complete line, used when a block written to the log was
    /// then rejected by the chain.
    pub fn truncate_last(&mut self) -> Result<(), StoreError> {
        let io = |source| StoreError::Io {
            path: self.path.clone(),
            source,
        };
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path)
            .map_err(io)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes).map_err(io)?;
        let keep = match bytes.iter().rposition(|b| *b == b'\n') {
            Some(last) => bytes[..last].iter().rposition(|b| *b == b'\n').map_or(0, |prev| prev + 1),
            None => 0,
        };
        file.set_len(keep as u64).map_err(io)?;
        file.sync_data().map_err(io)?;
        Ok(())
    }

    /// Replaces the whole log atomically: the new content is written to a
    /// temporary file, synced, and renamed over the log, so a crash leaves
    /// either the old log or the new one, never a mix of the two.
    ///
    /// Used by a reorg, where the acknowledged tail is intentionally dropped
    /// in favour of a longer branch. Entries keep their arrival times; a
    /// legacy entry with none is written back as a bare hex line.
    pub fn rewrite(&self, entries: &[(Block, Option<u64>)]) -> Result<(), StoreError> {
        let tmp = self.path.with_extension("log.tmp");
        let write = || -> std::io::Result<()> {
            let mut file = std::fs::File::create(&tmp)?;
            for (block, observed_at) in entries {
                match observed_at {
                    Some(at) => writeln!(file, "{at} {}", hex::encode(block.encode()))?,
                    None => writeln!(file, "{}", hex::encode(block.encode()))?,
                }
            }
            file.sync_data()?;
            std::fs::rename(&tmp, &self.path)
        };
        write().map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// The log file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The finalized-head checkpoint's file name inside a node data directory.
pub const FINALIZED_FILE: &str = "finalized.log";

/// The durable finalized head: one line, `<height> <hex block id>`.
///
/// Rewritten atomically (temp file, sync, rename) whenever a certificate
/// advances finality. It is a checkpoint, not a proof: the node wrote it only
/// after verifying a certificate, and a restart trusts its own state the way
/// it trusts its block log. The node checks the head against the replayed
/// chain on open, so a stale or foreign head is corruption, not a rollback.
#[derive(Clone, Debug)]
pub struct FinalizedHead {
    path: PathBuf,
}

impl FinalizedHead {
    /// Reads the stored head in `dir`, if there is one.
    pub fn open(dir: &Path) -> Result<(Option<(Node, u64)>, Self), StoreError> {
        let path = dir.join(FINALIZED_FILE);
        let head = match std::fs::read_to_string(&path) {
            Ok(raw) => Some(decode_head(&raw, &path)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(StoreError::Io { path, source }),
        };
        Ok((head, Self { path }))
    }

    /// Makes `(block, height)` durable: the new head lands before the old one
    /// is gone, so a crash leaves one whole head, never half of one.
    pub fn store(&mut self, block: Node, height: u64) -> Result<(), StoreError> {
        let line = format!("{height} {}\n", hex::encode(block));
        let tmp = self.path.with_extension("log.tmp");
        let write = || -> std::io::Result<()> {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(line.as_bytes())?;
            file.sync_data()?;
            std::fs::rename(&tmp, &self.path)
        };
        write().map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// The checkpoint file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// One stored head: `<height> <hex block id>`, the whole file.
fn decode_head(raw: &str, path: &Path) -> Result<(Node, u64), StoreError> {
    let corrupt = |reason: String| StoreError::Corrupt {
        path: path.to_path_buf(),
        line: 1,
        reason,
    };
    let line = raw.trim_end_matches(['\r', '\n']);
    let (height, id) = line
        .split_once(' ')
        .ok_or_else(|| corrupt(String::from("expected `<height> <hex block id>`")))?;
    let height: u64 = height
        .parse()
        .map_err(|error| corrupt(format!("bad height: {error}")))?;
    let bytes = hex::decode(id).map_err(|error| corrupt(format!("not hex: {error}")))?;
    let block: Node = bytes
        .as_slice()
        .try_into()
        .map_err(|_| corrupt(String::from("a block id is 32 bytes")))?;
    Ok((block, height))
}

/// One line of the log: an optional arrival time, then hex of the canonical
/// block encoding. A bare hex line is a legacy entry and carries no time.
fn decode_line(raw: &str) -> Result<(Block, Option<u64>), String> {
    let line = raw.trim_end_matches(['\r', '\n']);
    let (observed_at, encoded) = match line.split_once(' ') {
        Some((prefix, rest)) if !prefix.is_empty() && prefix.bytes().all(|byte| byte.is_ascii_digit()) => {
            let at = prefix
                .parse::<u64>()
                .map_err(|error| format!("bad arrival time: {error}"))?;
            (Some(at), rest)
        }
        _ => (None, line),
    };
    let bytes = hex::decode(encoded).map_err(|error| format!("not hex: {error}"))?;
    let block = Block::decode(&bytes).map_err(|error| error.to_string())?;
    Ok((block, observed_at))
}
