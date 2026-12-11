//! Wire format and TCP transport for peer messages.
//!
//! Every message is a one-byte tag plus its payload, framed by a little-endian
//! `u32` length. The codec is canonical: a decoder rejects unknown tags,
//! oversized frames, short payloads and trailing bytes.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use drypt_ledger::{Block, CodecError};
use thiserror::Error;

use crate::peer::{Action, Head, Message};

/// Largest frame either side will send or accept (4 MiB).
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

const HEAD_TAG: u8 = 0;
const GET_TAG: u8 = 2;
const BLOCK_TAG: u8 = 1;
const HEAD_PAYLOAD: usize = 8 + 32;
const ID_PAYLOAD: usize = 32;

/// Why a frame is not a valid message.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum WireError {
    #[error("empty message")]
    Empty,
    #[error("unknown message tag {0}")]
    UnknownTag(u8),
    #[error("head payload is {0} bytes, expected {HEAD_PAYLOAD}")]
    HeadLength(usize),
    #[error("block id payload is {0} bytes, expected {ID_PAYLOAD}")]
    IdLength(usize),
    #[error("block encoding: {0}")]
    Block(#[from] CodecError),
    #[error("frame of {0} bytes exceeds the {MAX_FRAME} byte limit")]
    TooLarge(usize),
}

/// Encodes a message payload (without the length prefix).
pub fn encode(message: &Message) -> Vec<u8> {
    match message {
        Message::Head(head) => {
            let mut out = Vec::with_capacity(1 + HEAD_PAYLOAD);
            out.push(HEAD_TAG);
            out.extend_from_slice(&head.height.to_le_bytes());
            out.extend_from_slice(&head.id);
            out
        }
        Message::Get(id) => {
            let mut out = Vec::with_capacity(1 + ID_PAYLOAD);
            out.push(GET_TAG);
            out.extend_from_slice(id);
            out
        }
        Message::Block(block) => {
            let encoded = block.encode();
            let mut out = Vec::with_capacity(1 + encoded.len());
            out.push(BLOCK_TAG);
            out.extend_from_slice(&encoded);
            out
        }
    }
}

/// Decodes a message payload (without the length prefix).
pub fn decode(payload: &[u8]) -> Result<Message, WireError> {
    let (tag, rest) = payload.split_first().ok_or(WireError::Empty)?;
    match *tag {
        HEAD_TAG => {
            if rest.len() != HEAD_PAYLOAD {
                return Err(WireError::HeadLength(rest.len()));
            }
            let mut height = [0u8; 8];
            height.copy_from_slice(&rest[..8]);
            let mut id = [0u8; 32];
            id.copy_from_slice(&rest[8..]);
            Ok(Message::Head(Head {
                height: u64::from_le_bytes(height),
                id,
            }))
        }
        GET_TAG => {
            if rest.len() != ID_PAYLOAD {
                return Err(WireError::IdLength(rest.len()));
            }
            let mut id = [0u8; 32];
            id.copy_from_slice(rest);
            Ok(Message::Get(id))
        }
        BLOCK_TAG => Ok(Message::Block(Block::decode(rest)?)),
        other => Err(WireError::UnknownTag(other)),
    }
}

/// Encodes a message with its length prefix.
pub fn frame(message: &Message) -> Result<Vec<u8>, WireError> {
    let payload = encode(message);
    if payload.len() > MAX_FRAME {
        return Err(WireError::TooLarge(payload.len()));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// A framed TCP link to one peer.
#[derive(Debug)]
pub struct Connection {
    stream: TcpStream,
}

impl Connection {
    /// Wraps an accepted or connected stream.
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nodelay(true)?;
        Ok(Self { stream })
    }

    /// Dials a peer.
    pub fn connect(addr: SocketAddr) -> io::Result<Self> {
        Self::new(TcpStream::connect(addr)?)
    }

    /// The remote address.
    pub fn addr(&self) -> io::Result<SocketAddr> {
        self.stream.peer_addr()
    }

    /// Bounds both reads and writes; `None` blocks forever.
    pub fn set_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)?;
        self.stream.set_write_timeout(timeout)
    }

    /// Sends one framed message.
    pub fn send(&mut self, message: &Message) -> io::Result<()> {
        let frame =
            frame(message).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    /// Carries out one consensus action on this link.
    ///
    /// [`Action::Drop`] writes nothing: closing the connection is the
    /// caller's decision, not the wire's.
    pub fn deliver(&mut self, action: &Action) -> io::Result<()> {
        match action {
            Action::Request { block, .. } => self.send(&Message::Get(*block)),
            Action::Announce { head, .. } => self.send(&Message::Head(*head)),
            Action::Send { block, .. } => self.send(&Message::Block(block.clone())),
            Action::Drop { .. } => Ok(()),
        }
    }

    /// Receives one framed message. `Ok(None)` is a clean end of stream.
    pub fn recv(&mut self) -> io::Result<Option<Message>> {
        let mut length = [0u8; 4];
        match self.stream.read_exact(&mut length) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error),
        }
        let length = u32::from_le_bytes(length) as usize;
        if length > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                WireError::TooLarge(length),
            ));
        }
        let mut payload = vec![0u8; length];
        self.stream.read_exact(&mut payload)?;
        decode(&payload)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_crypto::Blake3Hasher;
    use drypt_ledger::Ledger;
    use std::net::TcpListener;

    fn sample_block() -> Block {
        let ledger = Ledger::new(Blake3Hasher);
        ledger
            .draft(vec![[7u8; 32]], vec![[9u8; 32]], Vec::new())
            .expect("draft")
    }

    #[test]
    fn head_round_trips() {
        let message = Message::Head(Head {
            height: 42,
            id: [3u8; 32],
        });
        assert_eq!(decode(&encode(&message)), Ok(message));
    }

    #[test]
    fn get_round_trips() {
        let message = Message::Get([5u8; 32]);
        assert_eq!(decode(&encode(&message)), Ok(message));
    }

    #[test]
    fn block_round_trips() {
        let message = Message::Block(sample_block());
        assert_eq!(decode(&encode(&message)), Ok(message));
    }

    #[test]
    fn malformed_payloads_are_rejected() {
        assert_eq!(decode(&[]), Err(WireError::Empty));
        assert_eq!(decode(&[9]), Err(WireError::UnknownTag(9)));
        assert_eq!(decode(&[HEAD_TAG, 1, 2]), Err(WireError::HeadLength(2)));
        assert_eq!(decode(&[GET_TAG, 1, 2]), Err(WireError::IdLength(2)));
        let mut trailing = encode(&Message::Head(Head {
            height: 1,
            id: [0u8; 32],
        }));
        trailing.push(0);
        assert_eq!(decode(&trailing), Err(WireError::HeadLength(41)));
    }

    #[test]
    fn frames_prefix_the_payload_length() {
        let message = Message::Head(Head {
            height: 1,
            id: [0u8; 32],
        });
        let framed = frame(&message).expect("frame");
        let length = u32::from_le_bytes(framed[..4].try_into().unwrap()) as usize;
        assert_eq!(length, framed.len() - 4);
        assert_eq!(decode(&framed[4..]), Ok(message));
    }

    #[test]
    fn loopback_exchange_delivers_actions() {
        let block = sample_block();
        let id = block.header.id(&Blake3Hasher);
        let served = block.clone();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut connection = Connection::new(stream).expect("connection");
            connection
                .set_timeout(Some(Duration::from_secs(10)))
                .expect("timeout");
            assert_eq!(connection.recv().expect("recv"), Some(Message::Get(id)));
            connection
                .deliver(&Action::Send {
                    peer: [0u8; 32],
                    block: served,
                })
                .expect("serve the block");
        });

        let mut client = Connection::connect(addr).expect("connect");
        client
            .set_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        client
            .deliver(&Action::Request {
                peer: [0u8; 32],
                block: id,
            })
            .expect("request");
        assert_eq!(client.recv().expect("recv"), Some(Message::Block(block)));
        server.join().expect("server thread");
    }

    #[test]
    fn a_closed_peer_reads_as_end_of_stream() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            drop(stream);
        });
        let mut client = Connection::connect(addr).expect("connect");
        client
            .set_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        assert_eq!(client.recv().expect("recv"), None);
        server.join().expect("server thread");
    }
}
