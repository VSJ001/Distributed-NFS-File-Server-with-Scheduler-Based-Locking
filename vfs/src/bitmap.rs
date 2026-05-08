//! Allocation bitmaps for inodes and data blocks.
//! Each bitmap fits in a single 4 KB block, supporting up to 32768 entries
//! (8 bits per byte * 4096 bytes). Bit index N corresponds to inode/block N.

use crate::error::Result;
use crate::{
    disk::Disk,
    error::VsfsError,
    superblock::{BLOCK_SIZE, DATA_BITMAP_BLOCK, INODE_BITMAP_BLOCK, Superblock},
};

/// Distinguishes between inode and data bitmaps so the same Bitmap struct
/// can manage both, each stored at a different block on disk.
pub enum BitmapKind {
    Inode,
    Data,
}

impl BitmapKind {
    pub fn block(&self) -> u32 {
        match self {
            BitmapKind::Inode => INODE_BITMAP_BLOCK,
            BitmapKind::Data => DATA_BITMAP_BLOCK,
        }
    }

    pub fn capacity(&self, superblock: &Superblock) -> u32 {
        match self {
            BitmapKind::Inode => superblock.total_inodes(),
            BitmapKind::Data => superblock.data_blocks(),
        }
    }
}

pub struct Bitmap {
    bits: Vec<u8>,
    bitmap_kind: BitmapKind,
}

impl Bitmap {
    /// Loads a bitmap from disk.
    pub fn load(disk: &mut Disk, bitmap_kind: BitmapKind) -> Result<Self> {
        let offset = bitmap_kind.block() as u64 * BLOCK_SIZE as u64;
        let bits = disk.read(offset, BLOCK_SIZE)?;
        Ok(Self { bits, bitmap_kind })
    }

    /// Writes the bitmap back to disk.
    pub fn write(&self, disk: &mut Disk) -> Result<()> {
        let offset = self.bitmap_kind.block() as u64 * BLOCK_SIZE as u64;
        disk.write(offset, &self.bits)
    }

    /// Allocates the first free bit and returns its index.
    pub fn alloc(&mut self, superblock: &Superblock) -> Result<u32> {
        for i in 0..self.bitmap_kind.capacity(superblock) {
            if !self.is_set(i) {
                self.set(i);
                return Ok(i);
            }
        }
        Err(VsfsError::NoSpace)
    }

    /// Frees a previously allocated bit.
    pub fn free(&mut self, superblock: &Superblock, index: u32) -> Result<()> {
        if index >= self.bitmap_kind.capacity(superblock) {
            return Err(VsfsError::OutOfBounds(index));
        }
        self.clear(index);
        Ok(())
    }

    /// Returns true if the bit at 'index' is set.
    pub fn is_set(&self, index: u32) -> bool {
        let (byte, bit) = Self::get_byte_and_bit_pos_by_index(index);
        self.bits[byte] & (1 << bit) != 0
    }

    fn set(&mut self, index: u32) {
        let (byte, bit) = Self::get_byte_and_bit_pos_by_index(index);
        self.bits[byte] |= 1 << bit;
    }

    fn clear(&mut self, index: u32) {
        let (byte, bit) = Self::get_byte_and_bit_pos_by_index(index);
        self.bits[byte] &= !(1 << bit);
    }

    fn get_byte_and_bit_pos_by_index(index: u32) -> (usize, u32) {
        ((index / 8) as usize, index % 8)
    }
}
