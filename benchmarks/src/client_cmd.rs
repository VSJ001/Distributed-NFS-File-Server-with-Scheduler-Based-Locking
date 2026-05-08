use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use common::{recv_msg, send_msg, Request, Response};

use crate::config::{BenchResult, DEFAULT_SOCKET_TIMEOUT_MS, SERVER_ADDR};

#[derive(Debug)]
pub struct BenchClient {
    socket: UdpSocket,
    server_addr: SocketAddr,
}

impl BenchClient {
    pub fn connect() -> BenchResult<Self> {
        Self::connect_with_timeout(DEFAULT_SOCKET_TIMEOUT_MS)
    }

    pub fn connect_with_timeout(timeout_ms: u64) -> BenchResult<Self> {
        let socket = UdpSocket::bind("127.0.0.1:0")?;
        socket.set_read_timeout(Some(Duration::from_millis(timeout_ms)))?;
        let server_addr: SocketAddr = SERVER_ADDR.parse()?;
        Ok(Self { socket, server_addr })
    }

    pub fn send_request(&self, request: Request) -> BenchResult<Response> {
        send_msg(&self.socket, &self.server_addr, &request)?;
        let (response, _) = recv_msg::<Response>(&self.socket)?;
        Ok(response)
    }

    pub fn lookup(&self, path: &str) -> BenchResult<u32> {
        match self.send_request(Request::Lookup {
            path: path.to_string(),
        })? {
            Response::Ino(ino) => Ok(ino),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn create(&self, path: &str) -> BenchResult<u32> {
        match self.send_request(Request::Create {
            path: path.to_string(),
        })? {
            Response::Ino(ino) => Ok(ino),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn mkdir(&self, path: &str) -> BenchResult<()> {
        match self.send_request(Request::Mkdir {
            path: path.to_string(),
        })? {
            Response::Ok => Ok(()),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn read(&self, ino: u32, size: u32) -> BenchResult<Vec<u8>> {
        match self.send_request(Request::Read {
            ino,
            offset: 0,
            size,
        })? {
            Response::Data(data) => Ok(data),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn write(&self, ino: u32, data: &[u8]) -> BenchResult<usize> {
        match self.send_request(Request::Write {
            ino,
            offset: 0,
            data: data.to_vec(),
        })? {
            Response::Written(n) => Ok(n),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn ls(&self, ino: u32) -> BenchResult<Vec<(u32, String)>> {
        match self.send_request(Request::Readdir { ino })? {
            Response::DirEntries(entries) => Ok(entries),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }

    pub fn rm(&self, path: &str) -> BenchResult<()> {
        match self.send_request(Request::Unlink {
            path: path.to_string(),
        })? {
            Response::Ok => Ok(()),
            Response::Error(msg) => Err(io::Error::other(msg).into()),
            other => Err(io::Error::other(format!("unexpected response: {other:?}")).into()),
        }
    }
}
