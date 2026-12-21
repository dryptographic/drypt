//! Wire format and TCP transport for peer messages.
//!
//! Every message is a one-byte tag plus its payload, framed by a little-endian
//! `u32` length. The codec is canonical: a decoder rejects unknown tags,
//! oversized frames, short payloads and trailing bytes.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

use drypt_ledger::{Block, CodecError};
use thiserror::Error;

use crate::peer::{Action, Head, Message};

/// Largest frame either side will send or accept (4 MiB).
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

const HEAD_TAG: u8 = 0;
const GET_TAG: u8 = 2;
const BLOCK_TAG: u8 = 1;
const HELLO_TAG: u8 = 3;
const GET_BLOCKS_TAG: u8 = 4;
const BLOCKS_TAG: u8 = 5;
const PEERS_TAG: u8 = 6;
const ATTEST_TAG: u8 = 7;
const HEAD_PAYLOAD: usize = 8 + 32;
const ID_PAYLOAD: usize = 32;
const HELLO_PAYLOAD: usize = 32 + HEAD_PAYLOAD;
const FROM_PAYLOAD: usize = 8;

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
    #[error("hello payload is {0} bytes, expected {HELLO_PAYLOAD}")]
    HelloLength(usize),
    #[error("get-blocks payload is {0} bytes, expected {FROM_PAYLOAD}")]
    FromLength(usize),
    #[error("a length prefix claims more entries than the payload can hold")]
    TooManyEntries,
    #[error("address kind {0} is not 4 or 6")]
    AddressKind(u8),
    #[error("address payload is truncated")]
    AddressTruncated,
    #[error("attestation payload is not utf-8")]
    AttestationText,
    #[error("attestation length prefix claims more bytes than the payload holds")]
    AttestationLength,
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
        Message::Hello { chain_id, head } => {
            let mut out = Vec::with_capacity(1 + HELLO_PAYLOAD);
            out.push(HELLO_TAG);
            out.extend_from_slice(chain_id);
            out.extend_from_slice(&head.height.to_le_bytes());
            out.extend_from_slice(&head.id);
            out
        }
        Message::GetBlocks { from } => {
            let mut out = Vec::with_capacity(1 + FROM_PAYLOAD);
            out.push(GET_BLOCKS_TAG);
            out.extend_from_slice(&from.to_le_bytes());
            out
        }
        Message::Blocks(blocks) => {
            let mut out = Vec::new();
            out.push(BLOCKS_TAG);
            out.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
            for block in blocks {
                let encoded = block.encode();
                out.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
                out.extend_from_slice(&encoded);
            }
            out
        }
        Message::Attestation(raw) => {
            let mut out = Vec::with_capacity(5 + raw.len());
            out.push(ATTEST_TAG);
            out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            out.extend_from_slice(raw.as_bytes());
            out
        }
        Message::Peers(addresses) => {
            let mut out = Vec::new();
            out.push(PEERS_TAG);
            out.extend_from_slice(&(addresses.len() as u32).to_le_bytes());
            for address in addresses {
                out.extend_from_slice(&encode_address(address));
            }
            out
        }
    }
}

/// One address: a kind byte, the IP bytes, then the port (little endian).
fn encode_address(address: &SocketAddr) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 16 + 2);
    match address.ip() {
        IpAddr::V4(ip) => {
            out.push(4);
            out.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            out.push(6);
            out.extend_from_slice(&ip.octets());
        }
    }
    out.extend_from_slice(&address.port().to_le_bytes());
    out
}

/// Reads one address, advancing `rest`.
fn decode_address(rest: &mut &[u8]) -> Result<SocketAddr, WireError> {
    let (kind, tail) = rest.split_first().ok_or(WireError::AddressTruncated)?;
    let (ip, tail): (IpAddr, &[u8]) = match kind {
        4 => {
            let octets: [u8; 4] = tail
                .get(..4)
                .ok_or(WireError::AddressTruncated)?
                .try_into()
                .expect("four bytes");
            (IpAddr::V4(Ipv4Addr::from(octets)), &tail[4..])
        }
        6 => {
            let octets: [u8; 16] = tail
                .get(..16)
                .ok_or(WireError::AddressTruncated)?
                .try_into()
                .expect("sixteen bytes");
            (IpAddr::V6(Ipv6Addr::from(octets)), &tail[16..])
        }
        other => return Err(WireError::AddressKind(*other)),
    };
    let port: [u8; 2] = tail
        .get(..2)
        .ok_or(WireError::AddressTruncated)?
        .try_into()
        .expect("two bytes");
    *rest = &tail[2..];
    Ok(SocketAddr::new(ip, u16::from_le_bytes(port)))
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
        HELLO_TAG => {
            if rest.len() != HELLO_PAYLOAD {
                return Err(WireError::HelloLength(rest.len()));
            }
            let mut chain_id = [0u8; 32];
            chain_id.copy_from_slice(&rest[..32]);
            let mut height = [0u8; 8];
            height.copy_from_slice(&rest[32..40]);
            let mut id = [0u8; 32];
            id.copy_from_slice(&rest[40..]);
            Ok(Message::Hello {
                chain_id,
                head: Head {
                    height: u64::from_le_bytes(height),
                    id,
                },
            })
        }
        GET_BLOCKS_TAG => {
            if rest.len() != FROM_PAYLOAD {
                return Err(WireError::FromLength(rest.len()));
            }
            let from = u64::from_le_bytes(rest.try_into().expect("eight bytes"));
            Ok(Message::GetBlocks { from })
        }
        BLOCKS_TAG => {
            let mut rest = rest;
            let count = take_u32(&mut rest)? as usize;
            // Every block costs at least its four-byte length prefix.
            if count > rest.len() / 4 {
                return Err(WireError::TooManyEntries);
            }
            let mut blocks = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                let len = take_u32(&mut rest)? as usize;
                let raw = rest.get(..len).ok_or(WireError::TooManyEntries)?;
                rest = &rest[len..];
                blocks.push(Block::decode(raw)?);
            }
            Ok(Message::Blocks(blocks))
        }
        ATTEST_TAG => {
            let mut rest = rest;
            let len = take_u32(&mut rest)? as usize;
            let raw = rest.get(..len).ok_or(WireError::AttestationLength)?;
            if raw.len() != rest.len() {
                return Err(WireError::AttestationLength);
            }
            let text = std::str::from_utf8(raw).map_err(|_| WireError::AttestationText)?;
            Ok(Message::Attestation(text.to_owned()))
        }
        PEERS_TAG => {
            let mut rest = rest;
            let count = take_u32(&mut rest)? as usize;
            // The allocation is capped; a count that outruns the payload fails
            // on the first address it cannot read.
            let mut addresses = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                addresses.push(decode_address(&mut rest)?);
            }
            Ok(Message::Peers(addresses))
        }
        other => Err(WireError::UnknownTag(other)),
    }
}

/// Reads one little-endian `u32`, advancing `rest`.
fn take_u32(rest: &mut &[u8]) -> Result<u32, WireError> {
    let (head, tail) = rest.split_at_checked(4).ok_or(WireError::TooManyEntries)?;
    *rest = tail;
    Ok(u32::from_le_bytes(head.try_into().expect("four bytes")))
}

/// Encodes a message with its length prefix.
pub fn frame(message: &Message) -> Result<Vec<u8>, WireError> {
    // Reserve the prefix, encode straight into the same buffer, then fill the
    // prefix in: one allocation and no copy of the payload.
    let mut out = vec![0u8; 4];
    out.extend_from_slice(&encode(message));
    let len = out.len() - 4;
    if len > MAX_FRAME {
        return Err(WireError::TooLarge(len));
    }
    out[..4].copy_from_slice(&(len as u32).to_le_bytes());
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
            .draft(vec![[7u8; 32]], vec![[9u8; 32]], Vec::new(), Vec::new())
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
    fn sync_messages_round_trip() {
        let messages = [
            Message::Hello {
                chain_id: [4u8; 32],
                head: Head {
                    height: 9,
                    id: [5u8; 32],
                },
            },
            Message::GetBlocks { from: 12 },
            Message::Blocks(vec![sample_block(), sample_block()]),
            Message::Peers(vec![
                "127.0.0.1:8787".parse().expect("v4"),
                "[::1]:9000".parse().expect("v6"),
            ]),
        ];
        for message in messages {
            assert_eq!(decode(&encode(&message)), Ok(message.clone()), "{message:?}");
        }
    }

    #[test]
    fn a_batch_that_claims_more_than_it_holds_is_rejected() {
        // A count with no entries behind it must not allocate for the claim.
        let mut blocks = vec![BLOCKS_TAG];
        blocks.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&blocks), Err(WireError::TooManyEntries));

        let mut peers = vec![PEERS_TAG];
        peers.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&peers), Err(WireError::AddressTruncated));

        assert_eq!(decode(&[PEERS_TAG, 1, 0, 0, 0, 9]), Err(WireError::AddressKind(9)));
        assert_eq!(
            decode(&[PEERS_TAG, 1, 0, 0, 0, 9, 0, 0, 0]),
            Err(WireError::AddressKind(9))
        );
        assert_eq!(
            decode(&[PEERS_TAG, 1, 0, 0, 0, 4, 1, 2, 3]),
            Err(WireError::AddressTruncated)
        );
        assert_eq!(decode(&[HELLO_TAG, 1]), Err(WireError::HelloLength(1)));
        assert_eq!(decode(&[GET_BLOCKS_TAG, 1]), Err(WireError::FromLength(1)));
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
