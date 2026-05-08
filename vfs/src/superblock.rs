//! Superblock definition and disk layout constants.
//! The superblock occupies the very first block and describes the overall
//! geometry of the filesystem (how many blocks, where inodes and data live).

use crate::disk::Disk;
use crate::error::{Result, VsfsError};

/// Magic number used to identify a valid VSFS image.
pub const MAGIC: u32 = 0x12345678;
pub const BLOCK_SIZE: usize = 4096;
pub const INODE_SIZE: usize = 256;
pub const INODES_PER_BLOCK: usize = BLOCK_SIZE / INODE_SIZE;

// Position of the various blocks on disk:
// 0: Superblock, 1: Inode bitmap, 2: data bitmap. 3..N: Inode blocks, N+1..end: data blocks
pub const INODE_BITMAP_BLOCK: u32 = 1;
pub const DATA_BITMAP_BLOCK: u32 = 2;
pub const INODE_START_BLOCK: u32 = 3;

#[derive(Debug, Clone, Copy)]
pub struct Superblock {
    pub magic: u32,
    pub total_blocks: u32,
}

impl Superblock {
    /// Creates and writes a new superblock to disk.
    pub fn new(disk: &mut Disk, total_blocks: u32) -> Result<Self> {
        let superblock = Self {
            magic: MAGIC,
            total_blocks,
        };
        superblock.write(disk)?;
        Ok(superblock)
    }

    /// Loads and validates the superblock from disk.
    pub fn load(disk: &mut Disk) -> Result<Self> {
        let bytes = disk.read(0, std::mem::size_of::<Superblock>())?;
        let superblock = Self::from_bytes(&bytes)?;

        if superblock.magic != MAGIC {
            return Err(VsfsError::Corrupt);
        }

        Ok(superblock)
    }

    /// Writes the superblock to disk.
    pub(crate) fn write(&self, disk: &mut Disk) -> Result<()> {
        disk.write(0, &self.to_bytes())
    }

    /// Returns the total number of inodes.
    pub fn total_inodes(&self) -> u32 {
        self.inode_blocks() * INODES_PER_BLOCK as u32
    }

    /// Returns the byte offset of a given inode number.
    pub fn inode_offset(&self, inumber: u32) -> u64 {
        let inode_block = INODE_START_BLOCK + (inumber / INODES_PER_BLOCK as u32);
        let inode_pos_in_block = inumber % INODES_PER_BLOCK as u32;
        (inode_block as u64 * BLOCK_SIZE as u64) + (inode_pos_in_block as u64 * INODE_SIZE as u64)
    }

    /// Returns the number of blocks reserved for data.
    /// Subtracts 3 for the superblock, inode bitmap, and data bitmap.
    pub fn data_blocks(&self) -> u32 {
        self.total_blocks - self.inode_blocks() - 3
    }

    /// Returns the number of blocks reserved for inodes (~10% of the total blocks).
    pub fn inode_blocks(&self) -> u32 {
        (self.total_blocks / 10).max(1)
    }

    /// Returns the byte offset of a given data block number.
    pub fn data_block_offset(&self, data_block_num: u32) -> u64 {
        let data_block_start = INODE_START_BLOCK as u64 + self.inode_blocks() as u64;
        (data_block_start + data_block_num as u64) * BLOCK_SIZE as u64
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut buf: Vec<u8> = vec![0; BLOCK_SIZE];
        buf[0..4].copy_from_slice(&self.magic.to_le_bytes());
        buf[4..8].copy_from_slice(&self.total_blocks.to_le_bytes());
        buf
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < std::mem::size_of::<Superblock>() {
            return Err(crate::error::VsfsError::Corrupt);
        }
        Ok(Self {
            magic: u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
            total_blocks: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        })
    }
}
