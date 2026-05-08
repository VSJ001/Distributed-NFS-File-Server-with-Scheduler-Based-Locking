/// Multi-client concurrency tests.
///
/// These tests verify that multiple threads sharing a single Vsfs instance
/// via Arc<Mutex<>> — the same pattern used by the server — do not corrupt
/// each other's data. This mirrors exactly what happens when multiple UDP
/// clients send requests to the server simultaneously.
use std::sync::{Arc, Mutex};
use std::thread;

use vfs::Vsfs;

const TOTAL_BLOCKS: u32 = 1024;

fn fresh_fs(name: &str) -> Arc<Mutex<Vsfs>> {
    let path = format!("/tmp/test_multi_client_{}.img", name);
    let fs = Vsfs::create(&path, TOTAL_BLOCKS).expect("failed to create filesystem");
    Arc::new(Mutex::new(fs))
}

/// 5 threads each create a unique file, write distinct data, read it back,
/// and assert the contents match. Verifies no cross-thread data corruption.
#[test]
fn test_concurrent_writes_do_not_corrupt() {
    let fs = fresh_fs("concurrent_writes");
    let n_threads = 5;
    let mut handles = vec![];

    for i in 0..n_threads {
        let fs = Arc::clone(&fs);
        let handle = thread::spawn(move || {
            let path = format!("/file_{}.txt", i);
            let data = format!("hello from thread {}", i);

            let ino = fs
                .lock()
                .unwrap()
                .create_file(&path)
                .expect("create failed");
            fs.lock()
                .unwrap()
                .write(ino, 0, data.as_bytes())
                .expect("write failed");

            let mut buf = vec![0u8; data.len()];
            fs.lock()
                .unwrap()
                .read(ino, 0, &mut buf)
                .expect("read failed");

            assert_eq!(
                buf,
                data.as_bytes(),
                "thread {} read back corrupted data",
                i
            );

            ino
        });
        handles.push(handle);
    }

    let inos: Vec<u32> = handles.into_iter().map(|h| h.join().unwrap()).collect();

    // Every thread should have received a distinct inode.
    // Duplicates would mean the bitmap was corrupted under concurrent access.
    let unique: std::collections::HashSet<u32> = inos.iter().copied().collect();
    assert_eq!(
        unique.len(),
        n_threads,
        "inode collision detected — bitmap corrupted under concurrency"
    );
}

/// 8 threads all write to the same file sequentially (each holding the
/// mutex in turn). Verifies the last writer's data survives intact.
#[test]
fn test_concurrent_writes_to_same_file_are_serialized() {
    let fs = fresh_fs("same_file_writes");
    let ino = fs
        .lock()
        .unwrap()
        .create_file("/shared.txt")
        .expect("create failed");
    let n_threads = 8;
    let mut handles = vec![];

    for i in 0..n_threads {
        let fs = Arc::clone(&fs);
        let handle = thread::spawn(move || {
            // Write exactly 4 bytes so we can read back a predictable slice.
            let data = format!("{:04}", i);
            fs.lock()
                .unwrap()
                .write(ino, 0, data.as_bytes())
                .expect("write failed");
        });
        handles.push(handle);
    }

    for h in handles {
        h.join().unwrap();
    }

    // Whatever the last writer was, the file should contain exactly 4 valid bytes.
    let mut buf = vec![0u8; 4];
    fs.lock()
        .unwrap()
        .read(ino, 0, &mut buf)
        .expect("read failed");
    let contents = std::str::from_utf8(&buf).expect("non-utf8 data in file");
    assert!(
        contents.parse::<u32>().is_ok(),
        "file contents '{}' are not a valid thread id — data corrupted",
        contents
    );
}

/// 10 threads all read the same file simultaneously.
/// Verifies concurrent reads return consistent data and don't interfere.
#[test]
fn test_concurrent_reads_are_consistent() {
    let fs = fresh_fs("concurrent_reads");

    let expected = b"hello concurrent readers";
    let ino = {
        let mut fs = fs.lock().unwrap();
        let ino = fs.create_file("/read_target.txt").unwrap();
        fs.write(ino, 0, expected).unwrap();
        ino
    };

    let n_threads = 10;
    let mut handles = vec![];

    for _ in 0..n_threads {
        let fs = Arc::clone(&fs);
        let handle = thread::spawn(move || {
            let mut buf = vec![0u8; expected.len()];
            fs.lock()
                .unwrap()
                .read(ino, 0, &mut buf)
                .expect("read failed");
            assert_eq!(buf, expected, "concurrent read returned wrong data");
        });
        handles.push(handle);
    }

    for h in handles {
        h.join().unwrap();
    }
}

/// Writers and readers run simultaneously against the same file.
/// After all threads finish, the file must contain valid data from one writer —
/// no torn writes or garbage bytes.
#[test]
fn test_mixed_concurrent_reads_and_writes() {
    let fs = fresh_fs("mixed_rw");

    let ino = {
        let mut fs = fs.lock().unwrap();
        let ino = fs.create_file("/rw_target.txt").unwrap();
        fs.write(ino, 0, b"init").unwrap();
        ino
    };

    let mut handles = vec![];

    // 4 writers
    for i in 0..4usize {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let data = format!("{:04}", i);
            fs.lock()
                .unwrap()
                .write(ino, 0, data.as_bytes())
                .expect("write failed");
        }));
    }

    // 4 readers running at the same time
    for _ in 0..4 {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let mut buf = vec![0u8; 4];
            fs.lock()
                .unwrap()
                .read(ino, 0, &mut buf)
                .expect("read failed");
            // Data must be valid UTF-8 — no torn writes allowed
            std::str::from_utf8(&buf).expect("torn write detected — invalid UTF-8 in file");
        }));
    }

    for h in handles {
        h.join().unwrap();
    }
}

/// 20 threads each create a unique file. Stress tests the inode bitmap
/// and directory entry allocation under high concurrency.
#[test]
fn test_high_thread_count_stress() {
    let fs = fresh_fs("stress_20");
    let n_threads = 20;
    let mut handles = vec![];

    for i in 0..n_threads {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let path = format!("/stress_{}.txt", i);
            let ino = fs
                .lock()
                .unwrap()
                .create_file(&path)
                .expect("create failed");
            fs.lock()
                .unwrap()
                .write(ino, 0, format!("stress {}", i).as_bytes())
                .expect("write failed");
            ino
        }));
    }

    let inos: Vec<u32> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let unique: std::collections::HashSet<u32> = inos.iter().copied().collect();
    assert_eq!(
        unique.len(),
        n_threads,
        "inode collision under high thread count"
    );
}

/// Threads create directories and files simultaneously.
/// Verifies directory entry allocation is safe under concurrency.
#[test]
fn test_concurrent_mkdir_and_create() {
    let fs = fresh_fs("mkdir_create");
    let mut handles = vec![];

    for i in 0..5usize {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let dir = format!("/dir_{}", i);
            fs.lock().unwrap().mkdir(&dir).expect("mkdir failed");

            let file = format!("{}/file.txt", dir);
            let ino = fs
                .lock()
                .unwrap()
                .create_file(&file)
                .expect("create failed");

            fs.lock()
                .unwrap()
                .write(ino, 0, b"data")
                .expect("write failed");

            // Verify lookup works through the directory
            let found = fs.lock().unwrap().lookup(&file).expect("lookup failed");
            assert_eq!(
                found, ino,
                "lookup returned wrong inode after concurrent mkdir"
            );
        }));
    }

    for h in handles {
        h.join().unwrap();
    }
}

/// 10 threads write files concurrently, then after ALL threads finish,
/// every file is re-read and verified. Proves data integrity is maintained
/// end-to-end, not just within each thread's own operations.
#[test]
fn test_data_integrity_after_heavy_concurrency() {
    let fs = fresh_fs("integrity_check");
    let n_threads = 10;
    let mut handles = vec![];

    for i in 0..n_threads {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let path = format!("/integrity_{}.txt", i);
            let data = format!("integrity check thread {:02}", i);
            let ino = fs
                .lock()
                .unwrap()
                .create_file(&path)
                .expect("create failed");
            fs.lock()
                .unwrap()
                .write(ino, 0, data.as_bytes())
                .expect("write failed");
            (path, data)
        }));
    }

    let files: Vec<(String, String)> = handles.into_iter().map(|h| h.join().unwrap()).collect();

    // All threads done — now verify every file independently
    for (path, expected) in &files {
        let ino = fs
            .lock()
            .unwrap()
            .lookup(path)
            .expect("file missing after concurrency");
        let mut buf = vec![0u8; expected.len()];
        fs.lock()
            .unwrap()
            .read(ino, 0, &mut buf)
            .expect("read failed");
        assert_eq!(
            &buf,
            expected.as_bytes(),
            "data corrupted in {} after concurrent writes",
            path
        );
    }
}

/// Multiple threads each create a file then unlink it concurrently.
/// Verifies the inode and data bitmaps are freed correctly under concurrency,
/// and that freed inodes become available for reuse.
#[test]
fn test_concurrent_unlink_frees_resources() {
    let fs = fresh_fs("concurrent_unlink");
    let n_threads = 5;
    let mut handles = vec![];

    for i in 0..n_threads {
        let fs = Arc::clone(&fs);
        handles.push(thread::spawn(move || {
            let path = format!("/unlink_me_{}.txt", i);
            let ino = fs
                .lock()
                .unwrap()
                .create_file(&path)
                .expect("create failed");
            fs.lock()
                .unwrap()
                .write(ino, 0, b"temporary")
                .expect("write failed");
            fs.lock().unwrap().unlink(&path).expect("unlink failed");

            // File should be gone
            assert!(
                fs.lock().unwrap().lookup(&path).is_err(),
                "file still exists after unlink in thread {}",
                i
            );
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    // After all unlinks, the filesystem should have space to create new files
    // using the same inode slots that were freed
    for i in 0..n_threads {
        let path = format!("/reuse_{}.txt", i);
        fs.lock()
            .unwrap()
            .create_file(&path)
            .expect("failed to create file after unlink — inodes not freed");
    }
}
