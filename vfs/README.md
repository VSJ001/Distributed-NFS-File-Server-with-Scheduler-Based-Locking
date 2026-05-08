# vsfs

A Rust implementation of the Very Simple File System (VSFS) as described in [OSTEP](https://pages.cs.wisc.edu/~remzi/OSTEP/). Designed as a library to be used by a distributed file server.

## Features

- Create and open disk images
- Create files and directories
- Read and write file data
- Path-based lookup
- Directory listing
- File deletion with block and inode reclamation

## Adding as a Dependency

In your server's `Cargo.toml`:

```toml
[dependencies]
vsfs = { path = "../vfs" }
```

## Quick Start

```rust
use vfs::Vsfs;

// create a new filesystem (1024 blocks, ~4MB)
let mut fs = Vsfs::create("disk.img", 1024)?;

// create a file and write to it
let ino = fs.create_file("/hello.txt")?;
fs.write(ino, 0, b"hello, world!")?;

// read it back
let mut buf = vec![0u8; 13];
fs.read(ino, 0, &mut buf)?;

// reopen an existing filesystem
let mut fs = Vsfs::open("disk.img")?;
```

## API

### Creating and Opening a Filesystem

```rust
// create a new filesystem at the given path with the given number of 4096-byte blocks
let mut fs = Vsfs::create(path: &str, total_blocks: u32) -> Result<Vsfs>

// open an existing filesystem
let mut fs = Vsfs::open(path: &str) -> Result<Vsfs>
```

### Files

```rust
// create a new file, returns its inode number
let ino = fs.create_file(path: &str) -> Result<u32>

// write buf to a file at the given byte offset, returns bytes written
fs.write(ino: u32, offset: u64, buf: &[u8]) -> Result<usize>

// read from a file at the given byte offset into buf, returns bytes read
fs.read(ino: u32, offset: u64, buf: &mut [u8]) -> Result<usize>

// delete a file, freeing its inode and data blocks
fs.unlink(path: &str) -> Result<()>
```

### Directories

```rust
// create a new directory
fs.mkdir(path: &str) -> Result<()>

// list all entries in a directory by inode number
fs.readdir(ino: u32) -> Result<Vec<DirEntry>>
```

### Lookup

```rust
// resolve a path to an inode number
let ino = fs.lookup(path: &str) -> Result<u32>
```

### DirEntry

```rust
pub struct DirEntry {
    pub ino: u32,          // inode number
    pub name: [u8; 28],   // null-terminated filename
}

// get the filename as a &str
entry.name() -> &str
```

## Error Handling

All methods return `Result<T, VsfsError>`. The error variants are:

| Variant | Meaning |
|---|---|
| `VsfsError::Io` | Underlying OS I/O error |
| `VsfsError::NotFound` | Path or file does not exist |
| `VsfsError::NoSpace` | No free inodes or data blocks |
| `VsfsError::OutOfBounds` | Inode or block number out of range |
| `VsfsError::NameTooLong` | Filename exceeds 27 characters |
| `VsfsError::Corrupt` | Filesystem magic number mismatch or bad data |

## Filesystem Layout

The disk is divided into fixed regions:

```
[ superblock | inode bitmap | data bitmap | inode blocks | data blocks ]
```

- Block size is 4096 bytes
- Inode size is 256 bytes (16 inodes per block)
- ~10% of blocks are reserved for inodes, the rest for data
- Each file supports up to 12 direct block pointers (max file size ~48KB)
- Filenames are limited to 27 characters

## Limitations

- No indirect block pointers (max file size 48KB)
- No hard links
- No file permissions or timestamps
- No journaling — a crash mid-write may leave the filesystem inconsistent
- The VFS itself is not thread-safe; callers are responsible for external synchronization (the server uses `Arc<Mutex<Vsfs>>` for this)
