//! Shared protocol types and UDP wire format for client-server communication.
//! Both the client and server crates depend on this crate to ensure they agree
//! on message structure. Messages are serialized with bincode and sent as
//! self-contained UDP datagrams (no length prefix needed since UDP is message-bounded).

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::net::{SocketAddr, UdpSocket};

/// Protocol requests that a client can send to the server.
/// Each variant maps to an NFS-like file operation on the VFS.
#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    Lookup {
        path: String,
    },
    Read {
        ino: u32,
        offset: u64,
        size: u32,
    },
    Write {
        ino: u32,
        offset: u64,
        data: Vec<u8>,
    },
    Create {
        path: String,
    },
    Mkdir {
        path: String,
    },
    Readdir {
        ino: u32,
    },
    Unlink {
        path: String,
    },
}

/// Server responses sent back to the client after processing a request.
/// Errors are returned as human-readable strings rather than error codes
/// to simplify the protocol for this sprint.
#[derive(Debug, Serialize, Deserialize)]
pub enum Response {
    Ok,
    Ino(u32),
    Data(Vec<u8>),
    DirEntries(Vec<(u32, String)>),
    Written(usize),
    Error(String),
}

/// Serializes a message with bincode and sends it as a single UDP datagram.
/// Bincode errors are mapped to io::Error so callers can use the ? operator uniformly.
pub fn send_msg<T: Serialize>(
    socket: &UdpSocket,
    addr: &SocketAddr,
    msg: &T,
) -> std::io::Result<()> {
    let encoded =
        bincode::serialize(msg).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    socket.send_to(&encoded, addr)?;
    Ok(())
}

/// Receives a single UDP datagram and deserializes it into the expected type.
/// Returns both the deserialized message and the sender's address so the server
/// knows where to send the response. Buffer is 65535 bytes (max UDP datagram size).
pub fn recv_msg<T: DeserializeOwned>(socket: &UdpSocket) -> std::io::Result<(T, SocketAddr)> {
    let mut buf = [0u8; 65535];
    let (size, src) = socket.recv_from(&mut buf)?;
    let msg = bincode::deserialize(&buf[..size])
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    Ok((msg, src))
}
