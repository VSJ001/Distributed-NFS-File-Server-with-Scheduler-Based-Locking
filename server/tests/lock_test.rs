use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use server::lock::{
    CfsScheduler, FifoScheduler, LockAcquireResult, LockManager, WaitingWriter, WriteRequest,
    WriteScheduler,
};

fn client(port: u16) -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
}

fn write_req(ino: u32) -> WriteRequest {
    WriteRequest {
        ino,
        offset: 0,
        data: vec![0xAB; 64],
    }
}

fn make_manager(lease_secs: u64) -> LockManager {
    LockManager::new(Duration::from_secs(lease_secs), || {
        Box::new(FifoScheduler::new())
    })
}

fn make_manager_ms(lease_ms: u64) -> LockManager {
    LockManager::new(Duration::from_millis(lease_ms), || {
        Box::new(FifoScheduler::new())
    })
}

#[test]
fn grant_when_free() {
    let mut mgr = make_manager(5);
    let result = mgr.acquire(1, client(1000), write_req(1));
    assert!(matches!(result, LockAcquireResult::Granted));
    assert!(mgr.is_locked(1));
}

#[test]
fn queue_when_held_by_another() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));

    let result = mgr.acquire(1, client(2000), write_req(1));
    assert!(matches!(result, LockAcquireResult::Queued));
}

#[test]
fn already_held_by_same_client() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));

    let result = mgr.acquire(1, client(1000), write_req(1));
    assert!(matches!(result, LockAcquireResult::AlreadyHeld));
}

#[test]
fn release_clears_lock() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));

    let next = mgr.release(1, client(1000));
    assert!(next.is_none());
    assert!(!mgr.is_locked(1));
}

#[test]
fn release_by_non_holder_is_noop() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));

    let next = mgr.release(1, client(9999));
    assert!(next.is_none());
    assert!(mgr.is_locked(1));
}

#[test]
fn release_nonexistent_lock_is_noop() {
    let mut mgr = make_manager(5);
    let next = mgr.release(42, client(1000));
    assert!(next.is_none());
}

#[test]
fn release_grants_next_in_fifo_order() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));
    mgr.acquire(1, client(2000), write_req(1));
    mgr.acquire(1, client(3000), write_req(1));

    let next = mgr.release(1, client(1000));
    assert!(next.is_some());
    assert_eq!(next.unwrap().client, client(2000));

    let next = mgr.release(1, client(2000));
    assert!(next.is_some());
    assert_eq!(next.unwrap().client, client(3000));

    let next = mgr.release(1, client(3000));
    assert!(next.is_none());
    assert!(!mgr.is_locked(1));
}

#[test]
fn locks_are_per_inode() {
    let mut mgr = make_manager(5);
    let r1 = mgr.acquire(1, client(1000), write_req(1));
    let r2 = mgr.acquire(2, client(2000), write_req(2));

    assert!(matches!(r1, LockAcquireResult::Granted));
    assert!(matches!(r2, LockAcquireResult::Granted));
}

#[test]
fn queues_are_per_inode() {
    let mut mgr = make_manager(5);
    mgr.acquire(1, client(1000), write_req(1));
    mgr.acquire(2, client(2000), write_req(2));

    mgr.acquire(1, client(3000), write_req(1));

    let next = mgr.release(2, client(2000));
    assert!(next.is_none());

    let next = mgr.release(1, client(1000));
    assert_eq!(next.unwrap().client, client(3000));
}

#[test]
fn unexpired_lease_not_revoked() {
    let mut mgr = make_manager(60); // long lease
    mgr.acquire(1, client(1000), write_req(1));

    let expiries = mgr.expire_leases();
    assert!(expiries.is_empty());
    assert!(mgr.is_locked(1));
}

#[test]
fn expired_lease_is_revoked() {
    let mut mgr = make_manager(0);
    mgr.acquire(1, client(1000), write_req(1));

    std::thread::sleep(Duration::from_millis(5));

    let expiries = mgr.expire_leases();
    assert_eq!(expiries.len(), 1);
    assert_eq!(expiries[0].ino, 1);
    assert_eq!(expiries[0].expired_holder, client(1000));
    assert!(expiries[0].next_writer.is_none());
    assert!(!mgr.is_locked(1));
}

#[test]
fn expired_lease_grants_next_queued_writer() {
    let mut mgr = make_manager_ms(50);
    mgr.acquire(1, client(1000), write_req(1));
    mgr.acquire(1, client(2000), write_req(1));

    std::thread::sleep(Duration::from_millis(60));

    let expiries = mgr.expire_leases();
    assert_eq!(expiries.len(), 1);
    assert_eq!(expiries[0].expired_holder, client(1000));

    let next = expiries[0].next_writer.as_ref().unwrap();
    assert_eq!(next.client, client(2000));
}

#[test]
fn grant_after_lease_expires_naturally() {
    let mut mgr = make_manager(0);
    mgr.acquire(1, client(1000), write_req(1));

    std::thread::sleep(Duration::from_millis(5));

    let result = mgr.acquire(1, client(2000), write_req(1));
    assert!(matches!(result, LockAcquireResult::Granted));
}

#[test]
fn cache_empty_by_default() {
    let mgr = make_manager(5);
    assert!(mgr.cache_get(1).is_none());
}

#[test]
fn cache_update_and_retrieve() {
    let mut mgr = make_manager(5);
    let data = b"hello world".to_vec();
    mgr.cache_update(1, data.clone());

    let cached = mgr.cache_get(1).unwrap();
    assert_eq!(cached, &data);
}

#[test]
fn cache_overwrite() {
    let mut mgr = make_manager(5);
    mgr.cache_update(1, b"version 1".to_vec());
    mgr.cache_update(1, b"version 2".to_vec());

    assert_eq!(mgr.cache_get(1).unwrap(), &b"version 2".to_vec());
}

#[test]
fn cache_per_inode() {
    let mut mgr = make_manager(5);
    mgr.cache_update(1, b"file one".to_vec());
    mgr.cache_update(2, b"file two".to_vec());

    assert_eq!(mgr.cache_get(1).unwrap(), &b"file one".to_vec());
    assert_eq!(mgr.cache_get(2).unwrap(), &b"file two".to_vec());
}

#[test]
fn fifo_empty_returns_none() {
    let mut sched = FifoScheduler::new();
    assert!(sched.next().is_none());
    assert!(sched.is_empty());
}

#[test]
fn fifo_preserves_insertion_order() {
    let mut sched = FifoScheduler::new();
    for port in [1000, 2000, 3000] {
        sched.enqueue(WaitingWriter {
            client: client(port),
            request: write_req(1),
        });
    }

    assert_eq!(sched.len(), 3);
    assert_eq!(sched.next().unwrap().client, client(1000));
    assert_eq!(sched.next().unwrap().client, client(2000));
    assert_eq!(sched.next().unwrap().client, client(3000));
    assert!(sched.is_empty());
}

// ── CFS scheduler tests ─────────────────────────────────────────────────────

#[test]
fn cfs_empty_returns_none() {
    let mut sched = CfsScheduler::new();
    assert!(sched.next().is_none());
    assert!(sched.is_empty());
}

#[test]
fn cfs_single_writer_enqueue_dequeue() {
    let mut sched = CfsScheduler::new();
    sched.enqueue(WaitingWriter { client: client(1000), request: write_req(1) });
    assert_eq!(sched.len(), 1);
    assert_eq!(sched.next().unwrap().client, client(1000));
    assert!(sched.is_empty());
}

#[test]
fn cfs_new_client_starts_at_min_vruntime() {
    // A has 200 ms accumulated, B has 100 ms accumulated.
    // Brand-new client C should inherit the current minimum (100 ms),
    // tying with B — not jumping ahead, but also not penalised.
    // Crucially, A (200 ms) must come last.
    let mut sched = CfsScheduler::new();

    sched.requeue(
        WaitingWriter { client: client(1000), request: write_req(1) },
        Duration::from_millis(200),
    );
    sched.requeue(
        WaitingWriter { client: client(2000), request: write_req(1) },
        Duration::from_millis(100),
    );
    // C is brand new — it should get the floor (100 ms).
    sched.enqueue(WaitingWriter { client: client(3000), request: write_req(1) });

    assert_eq!(sched.len(), 3);

    // A (200 ms) must be served last regardless of B/C tie-breaking.
    let first = sched.next().unwrap().client;
    let second = sched.next().unwrap().client;
    let third = sched.next().unwrap().client;

    assert_eq!(third, client(1000), "A (highest vruntime) must come last");
    let first_two = [first, second];
    assert!(first_two.contains(&client(2000)), "B must be in first two");
    assert!(first_two.contains(&client(3000)), "C must be in first two");
}

#[test]
fn cfs_lowest_vruntime_served_first() {
    // Three clients with different accumulated hold times.
    // Enqueue them in increasing-hold order; CFS must still serve lowest first.
    let mut sched = CfsScheduler::new();

    // C: 300 ms accumulated
    sched.requeue(
        WaitingWriter { client: client(3000), request: write_req(1) },
        Duration::from_millis(300),
    );
    // A: 100 ms accumulated
    sched.requeue(
        WaitingWriter { client: client(1000), request: write_req(1) },
        Duration::from_millis(100),
    );
    // B: 200 ms accumulated
    sched.requeue(
        WaitingWriter { client: client(2000), request: write_req(1) },
        Duration::from_millis(200),
    );

    assert_eq!(sched.next().unwrap().client, client(1000)); // 100 ms
    assert_eq!(sched.next().unwrap().client, client(2000)); // 200 ms
    assert_eq!(sched.next().unwrap().client, client(3000)); // 300 ms
    assert!(sched.is_empty());
}

#[test]
fn cfs_requeue_accumulates_vruntime() {
    // After two rounds each client should have vruntime equal to its total
    // hold time and be served in fair order.
    let mut sched = CfsScheduler::new();

    // Round 1: A holds for 400 ms, B holds for 100 ms.
    sched.requeue(
        WaitingWriter { client: client(1000), request: write_req(1) },
        Duration::from_millis(400),
    );
    sched.requeue(
        WaitingWriter { client: client(2000), request: write_req(1) },
        Duration::from_millis(100),
    );

    // B (100 ms) should come first.
    assert_eq!(sched.next().unwrap().client, client(2000));
    assert_eq!(sched.next().unwrap().client, client(1000));

    // Round 2: A holds for 50 ms more (total 450 ms), B holds for 400 ms (total 500 ms).
    sched.requeue(
        WaitingWriter { client: client(1000), request: write_req(1) },
        Duration::from_millis(50),
    );
    sched.requeue(
        WaitingWriter { client: client(2000), request: write_req(1) },
        Duration::from_millis(400),
    );

    // A (450 ms) < B (500 ms) → A goes first.
    assert_eq!(sched.next().unwrap().client, client(1000));
    assert_eq!(sched.next().unwrap().client, client(2000));
}

#[test]
fn cfs_lock_manager_integration() {
    // Smoke-test: LockManager can be constructed with CfsScheduler and the
    // basic acquire / release cycle works correctly.
    let mut mgr = LockManager::new(
        Duration::from_secs(5),
        || Box::new(CfsScheduler::new()),
    );

    let c1 = client(1001);
    let c2 = client(1002);

    // c1 acquires the lock.
    assert!(matches!(mgr.acquire(1, c1, write_req(1)), LockAcquireResult::Granted));

    // c2 is queued.
    assert!(matches!(mgr.acquire(1, c2, write_req(1)), LockAcquireResult::Queued));

    // c1 releases; c2 should be granted next.
    let next = mgr.release(1, c1).expect("c2 should have been granted");
    assert_eq!(next.client, c2);
}
