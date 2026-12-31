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
        // One buffer holds the whole line, and the block is encoded once:
        // the hex of the canonical encoding is the only large part of it.
        let encoded = hex::encode(block.encode());
        let mut line = Vec::with_capacity(64 + encoded.len());
        let _ = write!(line, "{observed_at} ");
        line.extend_from_slice(encoded.as_bytes());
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
    ///
    /// Reads the tail backwards instead of loading the whole log, so the cost
    /// does not grow with the chain: the log holds one line per block forever.
    pub fn truncate_last(&mut self) -> Result<(), StoreError> {
        use std::io::{Read, Seek, SeekFrom};

        let io = |source| StoreError::Io {
            path: self.path.clone(),
            source,
        };
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path)
            .map_err(io)?;
        let mut end = file.metadata().map_err(io)?.len();
        let mut window = 64 * 1024u64;
        let newlines_to_pass = 2u8; // the trailing one plus the line before it
        let mut kept = 0u64;
        let mut seen = 0u8;
        loop {
            if end == 0 {
                break;
            }
            let start = end.saturating_sub(window);
            file.seek(SeekFrom::Start(start)).map_err(io)?;
            let mut chunk = vec![0u8; (end - start) as usize];
            file.read_exact(&mut chunk).map_err(io)?;
            let mut found = None;
            for (index, byte) in chunk.iter().enumerate().rev() {
                if *byte == b'\n' {
                    seen += 1;
                    if seen == newlines_to_pass {
                        found = Some(start + index as u64 + 1);
                        break;
                    }
                }
            }
            if let Some(keep) = found {
                kept = keep;
                break;
            }
            // Not enough newlines yet: keep scanning from just before this chunk.
            if start == 0 {
                break;
            }
            end = start;
            window = window.saturating_mul(2);
        }
        file.set_len(kept).map_err(io)?;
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
        let mut content = Vec::new();
        for (block, observed_at) in entries {
            if let Some(at) = observed_at {
                content.extend_from_slice(format!("{at} ").as_bytes());
            }
            content.extend_from_slice(hex::encode(block.encode()).as_bytes());
            content.push(b'\n');
        }
        write_atomic(&self.path, &content).map_err(|source| StoreError::Io {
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
        write_atomic(&self.path, line.as_bytes()).map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// The checkpoint file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Replaces `path` atomically: the new content is written to a temporary
/// file beside it, synced, then renamed over it. A crash leaves either the
/// old file or the new one, never a mix of the two.
fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("log.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(content)?;
    file.sync_data()?;
    std::fs::rename(&tmp, path)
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

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::Blake3Hasher;
    use drypt_ledger::Ledger;

    fn block(notes: usize) -> Block {
        let ledger = Ledger::new(Blake3Hasher);
        let notes = (0..notes)
            .map(|index| {
                let mut node = [0u8; 32];
                node[..8].copy_from_slice(&(index as u64).to_le_bytes());
                node
            })
            .collect();
        ledger
            .draft(notes, Vec::new(), Vec::new(), Vec::new())
            .expect("draft")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("drypt-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn truncate_last_drops_only_the_last_line() {
        let dir = scratch("truncate");
        let (blocks, mut log) = BlockLog::open(&dir).expect("open");
        assert!(blocks.is_empty());
        for (index, notes) in [1usize, 2, 3].into_iter().enumerate() {
            log.append(&block(notes), index as u64 + 1).expect("append");
        }
        log.truncate_last().expect("truncate");
        let (blocks, log) = BlockLog::open(&dir).expect("reopen");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].0.notes.len(), 1);
        assert_eq!(blocks[1].0.notes.len(), 2);
        // The log keeps working after a truncation.
        let mut log = log;
        log.append(&block(4), 9).expect("append after truncate");
        let (blocks, _) = BlockLog::open(&dir).expect("reopen");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[2].0.notes.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncate_last_handles_a_line_longer_than_one_read_window() {
        let dir = scratch("truncate-big");
        let (_, mut log) = BlockLog::open(&dir).expect("open");
        log.append(&block(1), 1).expect("append small");
        // One line far past the 64 KiB tail window.
        log.append(&block(4_000), 2).expect("append big");
        log.truncate_last().expect("truncate");
        let (blocks, _) = BlockLog::open(&dir).expect("reopen");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].0.notes.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncate_last_on_a_single_line_empties_the_log() {
        let dir = scratch("truncate-single");
        let (_, mut log) = BlockLog::open(&dir).expect("open");
        log.append(&block(1), 1).expect("append");
        log.truncate_last().expect("truncate");
        let (blocks, _) = BlockLog::open(&dir).expect("reopen");
        assert!(blocks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_replaces_a_file_whole() {
        let dir = scratch("atomic");
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("file.txt");
        write_atomic(&path, b"first").expect("write");
        assert_eq!(std::fs::read(&path).expect("read"), b"first");
        write_atomic(&path, b"second").expect("replace");
        assert_eq!(std::fs::read(&path).expect("read"), b"second");
        assert!(
            !path.with_extension("log.tmp").exists(),
            "no temp file is left"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
