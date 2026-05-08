//! Low-level disk I/O abstraction.
//! The disk image is a regular file on the host OS.  All reads and writes go
//! through seek+read_exact/write_all so the VFS treats it like a raw block device.

use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
};

use crate::error::Result;
use crate::superblock::BLOCK_SIZE;

/// Wraps a host file and exposes it as a byte-addressable disk.
pub struct Disk {
    pub file: File,
}

impl Disk {
    /// Creates a new disk image of the given size in bytes.
    /// Zero-fills every block so bitmap and inode regions start in a clean state.
    pub fn new(path: &str, size: u64) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;

        file.set_len(size)?;

        let mut disk = Self { file };

        let zero_block = vec![0u8; BLOCK_SIZE];
        for i in 0..(size / BLOCK_SIZE as u64) {
            disk.write(i * BLOCK_SIZE as u64, &zero_block)?;
        }

        Ok(disk)
    }

    /// Opens an existing disk image.
    pub fn open(path: &str) -> Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;

        Ok(Self { file })
    }

    /// Reads `size` bytes from the disk at the byte `offset`.
    pub fn read(&mut self, offset: u64, size: usize) -> Result<Vec<u8>> {
        let mut buf: Vec<u8> = vec![0; size];
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Writes the contents of the `buf` to the file at `offset` bytes.
    pub fn write(&mut self, offset: u64, buf: &[u8]) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(buf)?;
        Ok(())
    }
}
