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

use drypt_ledger::Block;
use thiserror::Error;

/// The block log's file name inside a node data directory.
pub const BLOCKS_FILE: &str = "blocks.log";

/// Why the block log could not be opened, replayed or appended to.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("block log {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("block log {path} is corrupt at line {line}: {reason}")]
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
        let line = format!("{observed_at} {}\n", hex::encode(block.encode()));
        let written = file
            .write_all(line.as_bytes())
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

    /// The log file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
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
