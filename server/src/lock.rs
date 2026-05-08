use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::cmp::Reverse;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

pub trait WriteScheduler: Send {
    fn enqueue(&mut self, writer: WaitingWriter);

    fn requeue(&mut self, writer: WaitingWriter, _hold_duration: Duration) {
        self.enqueue(writer);
    }

    fn next(&mut self) -> Option<WaitingWriter>;

    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct FifoScheduler {
    queue: VecDeque<WaitingWriter>,
}

impl FifoScheduler {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
        }
    }
}

impl WriteScheduler for FifoScheduler {
    fn enqueue(&mut self, writer: WaitingWriter) {
        self.queue.push_back(writer);
    }

    fn next(&mut self) -> Option<WaitingWriter> {
        self.queue.pop_front()
    }

    fn len(&self) -> usize {
        self.queue.len()
    }
}

/// Rotates lock grants across unique clients so no client gets a second turn before all others have had their first.
pub struct RoundRobinScheduler {
    rotation: VecDeque<SocketAddr>,
    queues: HashMap<SocketAddr, VecDeque<WaitingWriter>>,
}

impl RoundRobinScheduler {
    pub fn new() -> Self {
        Self {
            rotation: VecDeque::new(),
            queues: HashMap::new(),
        }
    }
}

impl WriteScheduler for RoundRobinScheduler {
    fn enqueue(&mut self, writer: WaitingWriter) {
        let client = writer.client;
        let queue = self.queues.entry(client).or_insert_with(VecDeque::new);
        if queue.is_empty() {
            self.rotation.push_back(client);
        }
        queue.push_back(writer);
    }

    fn next(&mut self) -> Option<WaitingWriter> {
        loop {
            let client = self.rotation.pop_front()?;
            if let Some(queue) = self.queues.get_mut(&client) {
                if let Some(writer) = queue.pop_front() {
                    if !queue.is_empty() {
                        self.rotation.push_back(client);
                    } else {
                        self.queues.remove(&client);
                    }
                    return Some(writer);
                }
                self.queues.remove(&client);
            }
        }
    }

    fn len(&self) -> usize {
        self.queues.values().map(|q| q.len()).sum()
    }
}

#[derive(Debug, Clone)]
struct MlfqEntry {
    writer: WaitingWriter,
    priority: usize,
    cumulative_hold: Duration,
}

pub struct MlfqScheduler {
    levels: Vec<VecDeque<MlfqEntry>>,
    time_quanta: Vec<Duration>,
    boost_interval: Option<Duration>,
    last_boost: Instant,
}

impl MlfqScheduler {
    pub fn new(time_quanta: Vec<Duration>, boost_interval: Option<Duration>) -> Self {
        let num_levels = time_quanta.len();
        Self {
            levels: vec![VecDeque::new(); num_levels],
            time_quanta,
            boost_interval,
            last_boost: Instant::now(),
        }
    }

    fn num_levels(&self) -> usize {
        self.levels.len()
    }

    fn lowest_priority(&self) -> usize {
        self.num_levels() - 1
    }

    fn boost(&mut self) {
        for level in 1..self.num_levels() {
            let entries: Vec<MlfqEntry> = self.levels[level].drain(..).collect();
            for mut entry in entries {
                entry.priority = 0;
                entry.cumulative_hold = Duration::ZERO;
                self.levels[0].push_back(entry);
            }
        }
        self.last_boost = Instant::now();
    }
}

impl WriteScheduler for MlfqScheduler {
    fn enqueue(&mut self, writer: WaitingWriter) {
        self.levels[0].push_back(MlfqEntry {
            writer,
            priority: 0,
            cumulative_hold: Duration::ZERO,
        });
    }

    fn requeue(&mut self, writer: WaitingWriter, hold_duration: Duration) {
        let cumulative = hold_duration;

        let mut priority = 0;
        for (level, quantum) in self.time_quanta.iter().enumerate() {
            if cumulative > *quantum && level < self.lowest_priority() {
                priority = level + 1;
            } else {
                break;
            }
        }

        self.levels[priority].push_back(MlfqEntry {
            writer,
            priority,
            cumulative_hold: cumulative,
        });
    }

    fn next(&mut self) -> Option<WaitingWriter> {
        if let Some(interval) = self.boost_interval
            && self.last_boost.elapsed() >= interval
        {
            self.boost();
        }

        for level in &mut self.levels {
            if let Some(entry) = level.pop_front() {
                return Some(entry.writer);
            }
        }
        None
    }

    fn len(&self) -> usize {
        self.levels.iter().map(|l| l.len()).sum()
    }
}

/// Entry in the CFS min-heap. Ordered by virtual runtime so the client
/// with the least accumulated hold time is always served next.
#[derive(Debug, Clone)]
struct CfsEntry {
    /// Nanoseconds of accumulated hold time — used as the sort key.
    vruntime_ns: u64,
    writer: WaitingWriter,
}

impl PartialEq for CfsEntry {
    fn eq(&self, other: &Self) -> bool {
        self.vruntime_ns == other.vruntime_ns
    }
}

impl Eq for CfsEntry {}

impl Ord for CfsEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        Reverse(self.vruntime_ns).cmp(&Reverse(other.vruntime_ns))
    }
}

impl PartialOrd for CfsEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Completely Fair Scheduler — tracks virtual runtime per client.
///
/// Each client accumulates virtual runtime equal to how long it actually
/// held the write lock. The next writer granted the lock is always the one
/// with the lowest vruntime, ensuring equal share over time regardless of
/// arrival order.
pub struct CfsScheduler {
    heap: BinaryHeap<CfsEntry>,
    /// Last known vruntime per client so new requests inherit their history
    /// and newcomers start at the current minimum to avoid penalising them.
    vruntimes: HashMap<SocketAddr, u64>,
}

impl CfsScheduler {
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            vruntimes: HashMap::new(),
        }
    }

    fn min_vruntime(&self) -> u64 {
        self.vruntimes.values().copied().min().unwrap_or(0)
    }
}

impl WriteScheduler for CfsScheduler {
    fn enqueue(&mut self, writer: WaitingWriter) {
        let floor = self.min_vruntime();
        let vruntime_ns = *self.vruntimes
            .entry(writer.client)
            .or_insert(floor);

        self.heap.push(CfsEntry { vruntime_ns, writer });
    }

    fn requeue(&mut self, writer: WaitingWriter, hold_duration: Duration) {
        let entry = self.vruntimes.entry(writer.client).or_insert(0);
        *entry += hold_duration.as_nanos() as u64;
        let vruntime_ns = *entry;
        self.heap.push(CfsEntry { vruntime_ns, writer });
    }

    fn next(&mut self) -> Option<WaitingWriter> {
        self.heap.pop().map(|e| e.writer)
    }

    fn len(&self) -> usize {
        self.heap.len()
    }
}

#[derive(Debug, Clone)]
pub struct WaitingWriter {
    pub client: SocketAddr,
    pub request: WriteRequest,
}

#[derive(Debug, Clone)]
pub struct WriteRequest {
    pub ino: u32,
    pub offset: u64,
    pub data: Vec<u8>,
}

#[derive(Debug)]
struct FileLock {
    holder: SocketAddr,
    lease_expiry: Instant,
    granted_at: Instant,
}

pub struct LockManager {
    locks: HashMap<u32, FileLock>,
    wait_queues: HashMap<u32, Box<dyn WriteScheduler>>,
    file_cache: HashMap<u32, Vec<u8>>,
    hold_history: HashMap<SocketAddr, Duration>,
    lease_duration: Duration,
    scheduler_factory: fn() -> Box<dyn WriteScheduler>,
}

pub enum LockAcquireResult {
    Granted,
    Queued,
    AlreadyHeld,
}

pub struct LeaseExpiry {
    pub ino: u32,
    pub expired_holder: SocketAddr,
    pub hold_duration: Duration,
    pub next_writer: Option<WaitingWriter>,
}

impl LockManager {
    pub fn new(
        lease_duration: Duration,
        scheduler_factory: fn() -> Box<dyn WriteScheduler>,
    ) -> Self {
        Self {
            locks: HashMap::new(),
            wait_queues: HashMap::new(),
            file_cache: HashMap::new(),
            hold_history: HashMap::new(),
            lease_duration,
            scheduler_factory,
        }
    }

    pub fn acquire(
        &mut self,
        ino: u32,
        client: SocketAddr,
        request: WriteRequest,
    ) -> LockAcquireResult {
        if let Some(lock) = self.locks.get(&ino)
            && lock.lease_expiry > Instant::now()
        {
            if lock.holder == client {
                return LockAcquireResult::AlreadyHeld;
            }

            let scheduler = self
                .wait_queues
                .entry(ino)
                .or_insert_with(|| (self.scheduler_factory)());

            if let Some(&hold_duration) = self.hold_history.get(&client) {
                scheduler.requeue(WaitingWriter { client, request }, hold_duration);
            } else {
                scheduler.enqueue(WaitingWriter { client, request });
            }

            return LockAcquireResult::Queued;
        }

        let now = Instant::now();
        self.locks.insert(
            ino,
            FileLock {
                holder: client,
                lease_expiry: now + self.lease_duration,
                granted_at: now,
            },
        );
        LockAcquireResult::Granted
    }

    pub fn release(&mut self, ino: u32, client: SocketAddr) -> Option<WaitingWriter> {
        let hold_duration = if let Some(lock) = self.locks.get(&ino) {
            if lock.holder != client {
                return None;
            }
            lock.granted_at.elapsed()
        } else {
            return None;
        };

        self.hold_history.insert(client, hold_duration);
        self.locks.remove(&ino);
        self.grant_next(ino)
    }

    pub fn expire_leases(&mut self) -> Vec<LeaseExpiry> {
        let now = Instant::now();
        let expired_inos: Vec<(u32, SocketAddr, Instant)> = self
            .locks
            .iter()
            .filter(|(_, lock)| lock.lease_expiry <= now)
            .map(|(&ino, lock)| (ino, lock.holder, lock.granted_at))
            .collect();

        let mut expiries = Vec::new();
        for (ino, holder, granted_at) in expired_inos {
            self.hold_history.insert(holder, now - granted_at);
            self.locks.remove(&ino);
            let next = self.grant_next(ino);
            expiries.push(LeaseExpiry {
                ino,
                expired_holder: holder,
                hold_duration: now - granted_at,
                next_writer: next,
            });
        }
        expiries
    }

    pub fn cache_update(&mut self, ino: u32, data: Vec<u8>) {
        self.file_cache.insert(ino, data);
    }

    pub fn cache_get(&self, ino: u32) -> Option<&Vec<u8>> {
        self.file_cache.get(&ino)
    }

    pub fn is_locked(&self, ino: u32) -> bool {
        self.locks
            .get(&ino)
            .map(|l| l.lease_expiry > Instant::now())
            .unwrap_or(false)
    }

    fn grant_next(&mut self, ino: u32) -> Option<WaitingWriter> {
        let next = self.wait_queues.get_mut(&ino)?.next()?;

        let now = Instant::now();
        self.locks.insert(
            ino,
            FileLock {
                holder: next.client,
                lease_expiry: now + self.lease_duration,
                granted_at: now,
            },
        );

        if self.wait_queues.get(&ino).is_some_and(|s| s.is_empty()) {
            self.wait_queues.remove(&ino);
        }

        Some(next)
    }
}
