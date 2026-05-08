//! Inode structure — metadata for files and directories.
//! Each inode is a fixed 256-byte record that stores the file type, size, and
//! 12 direct block pointers. Indirect pointers are not yet implemented, so the
//! maximum file size is 12 * 4096 = 48 KB.

use crate::{
    disk::Disk,
    error::Result,
    superblock::{INODE_SIZE, Superblock},
};

/// Number of direct block pointers per inode, limiting max file size to 48 KB.
pub const DIRECT_PTRS: usize = 12;

#[derive(Clone, Debug, Copy, PartialEq)]
pub enum FileType {
    File,
    Directory,
}

#[derive(Clone, Debug, Copy)]
pub struct Inode {
    pub file_type: u32,             // 0 = file, 1 = directory
    pub size: u32,                  // file size in byte
    pub direct: [u32; DIRECT_PTRS], // direct block pointers (0 = unused)
}

impl Inode {
    /// Creates a new empty inode of the given file type.
    pub fn new(file_type: FileType) -> Self {
        Self {
            file_type: file_type as u32,
            size: 0,
            direct: [0; DIRECT_PTRS],
        }
    }

    /// Reads an inode from the disk by inode number.
    pub fn load(disk: &mut Disk, superblock: &Superblock, inumber: u32) -> Result<Self> {
        if inumber >= superblock.total_inodes() {
            return Err(crate::error::VsfsError::OutOfBounds(inumber));
        }
        let offset = superblock.inode_offset(inumber);
        let bytes = disk.read(offset, INODE_SIZE)?;
        Self::from_bytes(&bytes)
    }

    /// Writes an inode to disk by inode number.
    pub fn write(&self, disk: &mut Disk, superblock: &Superblock, inumber: u32) -> Result<()> {
        if inumber >= superblock.total_inodes() {
            return Err(crate::error::VsfsError::OutOfBounds(inumber));
        }
        let offset = superblock.inode_offset(inumber);
        disk.write(offset, &self.to_bytes())
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut buf = vec![0u8; INODE_SIZE];
        buf[0..4].copy_from_slice(&self.file_type.to_le_bytes());
        buf[4..8].copy_from_slice(&self.size.to_le_bytes());
        for (i, &ptr) in self.direct.iter().enumerate() {
            let start = 8 + i * 4;
            buf[start..start + 4].copy_from_slice(&ptr.to_le_bytes());
        }
        buf
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < INODE_SIZE {
            return Err(crate::error::VsfsError::Corrupt);
        }
        let file_type = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let mut direct = [0u32; DIRECT_PTRS];
        for (i, slot) in direct.iter_mut().enumerate() {
            let start = 8 + i * 4;
            *slot = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
        }
        Ok(Self {
            file_type,
            size,
            direct,
        })
    }
}
