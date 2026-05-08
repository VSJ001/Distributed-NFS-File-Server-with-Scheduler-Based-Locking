use vfs::Vsfs;

const TOTAL_BLOCKS: u32 = 1024;

fn fresh_fs(name: &str) -> Vsfs {
    let path = format!("/tmp/test_vsfs_{}.img", name);
    Vsfs::create(&path, TOTAL_BLOCKS).expect("failed to create filesystem")
}

fn open_fs(name: &str) -> Vsfs {
    let path = format!("/tmp/test_vsfs_{}.img", name);
    Vsfs::open(&path).expect("failed to open filesystem")
}

#[test]
fn test_create_and_open() {
    fresh_fs("create_and_open");
    open_fs("create_and_open");
}

#[test]
fn test_create_file() {
    let mut fs = fresh_fs("create_file");
    let ino = fs.create_file("/hello.txt").expect("failed to create file");
    assert!(ino > 0);
}

#[test]
fn test_lookup_file() {
    let mut fs = fresh_fs("lookup_file");
    let ino = fs.create_file("/hello.txt").unwrap();
    let found = fs.lookup("/hello.txt").expect("failed to lookup file");
    assert_eq!(ino, found);
}

#[test]
fn test_write_and_read() {
    let mut fs = fresh_fs("write_and_read");
    let ino = fs.create_file("/hello.txt").unwrap();

    let data = b"hello, vsfs!";
    let written = fs.write(ino, 0, data).expect("failed to write");
    assert_eq!(written, data.len());

    let mut buf = vec![0u8; data.len()];
    let read = fs.read(ino, 0, &mut buf).expect("failed to read");
    assert_eq!(read, data.len());
    assert_eq!(&buf, data);
}

#[test]
fn test_write_and_read_with_offset() {
    let mut fs = fresh_fs("write_and_read_with_offset");
    let ino = fs.create_file("/hello.txt").unwrap();

    fs.write(ino, 0, b"hello, vsfs!").unwrap();

    let mut buf = vec![0u8; 5];
    let read = fs
        .read(ino, 7, &mut buf)
        .expect("failed to read with offset");
    assert_eq!(read, 5);
    assert_eq!(&buf, b"vsfs!");
}

#[test]
fn test_read_past_end_of_file() {
    let mut fs = fresh_fs("read_past_end");
    let ino = fs.create_file("/hello.txt").unwrap();
    fs.write(ino, 0, b"hello").unwrap();

    let mut buf = vec![0u8; 10];
    let read = fs.read(ino, 100, &mut buf).unwrap();
    assert_eq!(read, 0);
}

#[test]
fn test_write_across_blocks() {
    let mut fs = fresh_fs("write_across_blocks");
    let ino = fs.create_file("/big.txt").unwrap();

    let data = vec![0xABu8; 5000];
    let written = fs.write(ino, 0, &data).unwrap();
    assert_eq!(written, 5000);

    let mut buf = vec![0u8; 5000];
    let read = fs.read(ino, 0, &mut buf).unwrap();
    assert_eq!(read, 5000);
    assert_eq!(buf, data);
}

#[test]
fn test_overwrite_file() {
    let mut fs = fresh_fs("overwrite_file");
    let ino = fs.create_file("/hello.txt").unwrap();

    fs.write(ino, 0, b"hello, vsfs!").unwrap();
    fs.write(ino, 0, b"goodbye!    ").unwrap();

    let mut buf = vec![0u8; 12];
    fs.read(ino, 0, &mut buf).unwrap();
    assert_eq!(&buf, b"goodbye!    ");
}

#[test]
fn test_mkdir_and_lookup() {
    let mut fs = fresh_fs("mkdir_and_lookup");
    fs.mkdir("/docs").expect("failed to create directory");
    fs.lookup("/docs").expect("failed to lookup directory");
}

#[test]
fn test_create_file_in_subdirectory() {
    let mut fs = fresh_fs("create_file_in_subdir");
    fs.mkdir("/docs").unwrap();
    let ino = fs
        .create_file("/docs/readme.txt")
        .expect("failed to create file in subdir");
    let found = fs.lookup("/docs/readme.txt").unwrap();
    assert_eq!(ino, found);
}

#[test]
fn test_readdir() {
    let mut fs = fresh_fs("readdir");
    fs.create_file("/a.txt").unwrap();
    fs.create_file("/b.txt").unwrap();
    fs.create_file("/c.txt").unwrap();

    let entries = fs.readdir(0).expect("failed to readdir");
    let names: Vec<&str> = entries.iter().map(|e| e.name()).collect();
    assert!(names.contains(&"a.txt"));
    assert!(names.contains(&"b.txt"));
    assert!(names.contains(&"c.txt"));
}

#[test]
fn test_unlink_file() {
    let mut fs = fresh_fs("unlink_file");
    fs.create_file("/hello.txt").unwrap();
    fs.unlink("/hello.txt").expect("failed to unlink file");
    assert!(fs.lookup("/hello.txt").is_err());
}

#[test]
fn test_unlink_frees_inode_for_reuse() {
    let mut fs = fresh_fs("unlink_frees_inode");
    let ino1 = fs.create_file("/hello.txt").unwrap();
    fs.unlink("/hello.txt").unwrap();
    let ino2 = fs.create_file("/world.txt").unwrap();
    assert_eq!(ino1, ino2);
}

#[test]
fn test_persistence() {
    {
        let mut fs = fresh_fs("persistence");
        let ino = fs.create_file("/hello.txt").unwrap();
        fs.write(ino, 0, b"hello, vsfs!").unwrap();
    }

    let mut fs = open_fs("persistence");
    let ino = fs
        .lookup("/hello.txt")
        .expect("file not found after reopen");
    let mut buf = vec![0u8; 12];
    fs.read(ino, 0, &mut buf).unwrap();
    assert_eq!(&buf, b"hello, vsfs!");
}

#[test]
fn test_lookup_nonexistent_file() {
    let mut fs = fresh_fs("lookup_nonexistent");
    assert!(fs.lookup("/nonexistent.txt").is_err());
}

#[test]
fn test_create_file_in_nonexistent_directory() {
    let mut fs = fresh_fs("create_in_nonexistent_dir");
    assert!(fs.create_file("/nonexistent/file.txt").is_err());
}

#[test]
fn test_name_too_long() {
    let mut fs = fresh_fs("name_too_long");
    let long_name = format!("/{}", "a".repeat(100));
    assert!(fs.create_file(&long_name).is_err());
}
