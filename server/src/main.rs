//! NFS-like file server with lease-based write locking and multi-client support.
//!
//! On startup the server opens the existing disk image (or creates a fresh one
//! if none exists), initializes a lock manager, and binds a UDP socket.  
//!
//! The event loop: expire stale leases → receive a
//! request → dispatch through the lock manager → send back the result.
//! Write requests that cannot acquire the lock are enqueued and their
//! responses are deferred until the scheduler grants them access.

use std::collections::HashMap;
use std::env;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use common::{Request, Response, recv_msg, send_msg};
use vfs::Vsfs;

use server::lock::{
    CfsScheduler, FifoScheduler, LockAcquireResult, LockManager, MlfqScheduler,
    RoundRobinScheduler, WriteRequest, WriteScheduler,
};

const DISK_IMAGE: &str = "vsfs.img";
const TOTAL_BLOCKS: u32 = 1024;
const LEASE_DURATION: Duration = Duration::from_secs(5);

/// Bundles all server state so helper functions don't need a dozen parameters.
struct Server {
    fs: Vsfs,
    lock_mgr: LockManager,
    socket: UdpSocket,
    /// Tracks which queued writers are waiting for a deferred response.
    /// Key is (ino, client_addr) so we can find them when the scheduler
    /// grants the lock.  Value is not needed — the `WaitingWriter` inside
    /// the lock manager already holds the request.  We just need to know
    /// that this client is waiting so we don't accidentally double-respond.
    pending: HashMap<(u32, SocketAddr), ()>,
}

impl Server {
    fn new(scheduler_factory: fn() -> Box<dyn WriteScheduler>) -> Self {
        let fs = if std::path::Path::new(DISK_IMAGE).exists() {
            Vsfs::open(DISK_IMAGE).expect("Failed to open disk image")
        } else {
            Vsfs::create(DISK_IMAGE, TOTAL_BLOCKS).expect("Failed to create disk image")
        };
        println!("Initialized disk image: {DISK_IMAGE}");

        let socket = UdpSocket::bind("127.0.0.1:7878").expect("Failed to bind to port 7878");
        // Non-blocking so the event loop can check lease expiry between receives.
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("Failed to set socket read timeout");
        println!("Server listening on 127.0.0.1:7878 (UDP)");

        let lock_mgr = LockManager::new(LEASE_DURATION, scheduler_factory);

        Self {
            fs,
            lock_mgr,
            socket,
            pending: HashMap::new(),
        }
    }

    fn run(&mut self) {
        loop {
            self.handle_lease_expiries();

            let (request, src): (Request, SocketAddr) = match recv_msg(&self.socket) {
                Ok(r) => r,
                Err(e) => {
                    // Timeout is expected (non-blocking), anything else is worth logging.
                    if e.kind() != std::io::ErrorKind::WouldBlock
                        && e.kind() != std::io::ErrorKind::TimedOut
                    {
                        eprintln!("Receive error: {e}");
                    }
                    continue;
                }
            };

            println!("Received from {src}: {request:?}");
            self.dispatch(request, src);
        }
    }

    fn dispatch(&mut self, request: Request, src: SocketAddr) {
        let response = match request {
            Request::Write { ino, offset, data } => {
                return self.handle_write(ino, offset, data, src);
            }
            Request::Read { ino, offset, size } => self.handle_read(ino, offset, size),
            Request::Lookup { path } => match self.fs.lookup(&path) {
                Ok(ino) => Response::Ino(ino),
                Err(e) => Response::Error(e.to_string()),
            },
            Request::Create { path } => match self.fs.create_file(&path) {
                Ok(ino) => Response::Ino(ino),
                Err(e) => Response::Error(e.to_string()),
            },
            Request::Mkdir { path } => match self.fs.mkdir(&path) {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e.to_string()),
            },
            Request::Readdir { ino } => match self.fs.readdir(ino) {
                Ok(entries) => {
                    let list: Vec<(u32, String)> = entries
                        .iter()
                        .map(|e| (e.inumber, e.name().to_string()))
                        .collect();
                    Response::DirEntries(list)
                }
                Err(e) => Response::Error(e.to_string()),
            },
            Request::Unlink { path } => match self.fs.unlink(&path) {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e.to_string()),
            },
        };

        self.send(src, &response);
    }

    fn handle_write(&mut self, ino: u32, offset: u64, data: Vec<u8>, src: SocketAddr) {
        let write_req = WriteRequest { ino, offset, data };

        let data_clone = write_req.data.clone();
        match self.lock_mgr.acquire(ino, src, write_req) {
            LockAcquireResult::Granted | LockAcquireResult::AlreadyHeld => {
                self.execute_write_with_data(ino, offset, &data_clone, src);
            }
            LockAcquireResult::Queued => {
                // Don't respond — the client will get a response when the
                // scheduler grants them the lock.
                self.pending.insert((ino, src), ());
                println!("Write queued for ino {ino} from {src}");
            }
        }
    }

    /// Performs the actual VFS write, updates the cache, releases the lock,
    /// and chains to the next scheduled writer if one is waiting.
    fn execute_write_with_data(&mut self, ino: u32, offset: u64, data: &[u8], client: SocketAddr) {
        let response = match self.fs.write(ino, offset, data) {
            Ok(n) => {
                // Snapshot the full file into the cache.
                self.snapshot_file(ino);
                Response::Written(n)
            }
            Err(e) => Response::Error(e.to_string()),
        };

        self.send(client, &response);
        self.pending.remove(&(ino, client));

        // Release the lock and chain to the next writer.
        if let Some(next) = self.lock_mgr.release(ino, client) {
            let next_client = next.client;
            let next_offset = next.request.offset;
            let next_data = next.request.data.clone();
            let next_ino = next.request.ino;
            self.pending.remove(&(next_ino, next_client));
            self.execute_write_with_data(next_ino, next_offset, &next_data, next_client);
        }
    }

    fn handle_read(&mut self, ino: u32, offset: u64, size: u32) -> Response {
        // If a write lock is active, serve the last committed snapshot
        // so readers never see partial writes.
        if self.lock_mgr.is_locked(ino) {
            if let Some(cached) = self.lock_mgr.cache_get(ino) {
                let start = (offset as usize).min(cached.len());
                let end = (start + size as usize).min(cached.len());
                return Response::Data(cached[start..end].to_vec());
            }
            // No cache entry yet — file was never written, fall through
            // to read from VFS (which is safe since no committed data exists).
        }

        let mut buf = vec![0u8; size as usize];
        match self.fs.read(ino, offset, &mut buf) {
            Ok(n) => Response::Data(buf[..n].to_vec()),
            Err(e) => Response::Error(e.to_string()),
        }
    }

    fn handle_lease_expiries(&mut self) {
        let expiries = self.lock_mgr.expire_leases();

        for expiry in expiries {
            println!(
                "Lease expired on ino {} held by {}",
                expiry.ino, expiry.expired_holder
            );

            // Notify the expired holder that their write was aborted.
            self.send(
                expiry.expired_holder,
                &Response::Error(format!("Write lease expired on ino {}", expiry.ino)),
            );
            self.pending.remove(&(expiry.ino, expiry.expired_holder));

            // If the scheduler picked a next writer, execute their write.
            if let Some(next) = expiry.next_writer {
                let client = next.client;
                let ino = next.request.ino;
                let offset = next.request.offset;
                let data = next.request.data.clone();
                self.pending.remove(&(ino, client));
                self.execute_write_with_data(ino, offset, &data, client);
            }
        }
    }

    /// Read the full file contents from the VFS and store in the lock
    /// manager's cache.
    fn snapshot_file(&mut self, ino: u32) {
        // Read up to max file size (12 direct blocks * 4096 bytes = 48 KB).
        let mut buf = vec![0u8; 12 * 4096];
        match self.fs.read(ino, 0, &mut buf) {
            Ok(n) => {
                buf.truncate(n);
                self.lock_mgr.cache_update(ino, buf);
            }
            Err(e) => {
                eprintln!("Failed to snapshot ino {ino} for cache: {e}");
            }
        }
    }

    fn send(&self, addr: SocketAddr, response: &Response) {
        if let Err(e) = send_msg(&self.socket, &addr, response) {
            eprintln!("Send error to {addr}: {e}");
        }
    }
}

fn parse_scheduler_factory() -> fn() -> Box<dyn WriteScheduler> {
    let args: Vec<String> = env::args().collect();
    let policy = args
        .iter()
        .position(|a| a == "--scheduler")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str());

    match policy {
        Some("mlfq") => {
            println!("Scheduler: MLFQ");
            || {
                Box::new(MlfqScheduler::new(
                    vec![
                        Duration::from_millis(50),
                        Duration::from_millis(200),
                        Duration::from_millis(500),
                    ],
                    Some(Duration::from_secs(5)),
                ))
            }
        }
        Some("cfs") => {
            println!("Scheduler: CFS");
            || Box::new(CfsScheduler::new())
        }
        Some("rr") => {
            println!("Scheduler: Round Robin");
            || Box::new(RoundRobinScheduler::new())
        }
        Some("fifo") | None => {
            println!("Scheduler: FIFO");
            || Box::new(FifoScheduler::new())
        }
        Some(other) => {
            eprintln!("Unknown scheduler '{other}'. Options: fifo, mlfq, cfs, rr");
            std::process::exit(1);
        }
    }
}

fn main() {
    let scheduler_factory = parse_scheduler_factory();
    let mut server = Server::new(scheduler_factory);
    server.run();
}
