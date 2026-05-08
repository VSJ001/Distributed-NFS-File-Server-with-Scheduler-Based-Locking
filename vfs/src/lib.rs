//! Very Simple File System (VSFS) — an on-disk file system implementation.
//!
//! Layout on disk:
//!   Block 0: Superblock (magic number + total block count)
//!   Block 1: Inode bitmap (tracks which inodes are allocated)
//!   Block 2: Data bitmap  (tracks which data blocks are allocated)
//!   Blocks 3..N: Inode table (~10% of total blocks)
//!   Blocks N+1..end: Data region (remaining blocks)
//!
//! Design is inspired by the OSTEP VSFS chapters and xv6's fs.c.
//! All persistence goes through the Disk abstraction (raw seek+read/write on a file).

pub mod bitmap;
pub mod dir;
pub mod disk;
pub mod error;
pub mod file;
pub mod inode;
pub mod superblock;

use bitmap::{Bitmap, BitmapKind};
use dir::DirEntry;
use disk::Disk;
use error::{Result, VsfsError};
use inode::{FileType, Inode};
use superblock::{BLOCK_SIZE, Superblock};

use crate::dir::lookup;

pub struct Vsfs {
    disk: Disk,
    sb: Superblock,
}

impl Vsfs {
    /// Creates a new filesystem on the given path.
    pub fn create(path: &str, total_blocks: u32) -> Result<Self> {
        let mut disk = Disk::new(path, total_blocks as u64 * BLOCK_SIZE as u64)?;
        let sb = Superblock::new(&mut disk, total_blocks)?;

        // Reserve index 0 in both bitmaps so that "0" can serve as a null/unused
        // sentinel in inode pointers and data block pointers throughout the codebase.
        let mut inode_bitmap = Bitmap::load(&mut disk, BitmapKind::Inode)?;
        inode_bitmap.alloc(&sb)?;
        inode_bitmap.write(&mut disk)?;

        let mut data_bitmap = Bitmap::load(&mut disk, BitmapKind::Data)?;
        data_bitmap.alloc(&sb)?;
        data_bitmap.write(&mut disk)?;

        // write root directory inode at inode 0 (already reserved above)
        let root = Inode::new(FileType::Directory);
        root.write(&mut disk, &sb, 0)?;

        Ok(Self { disk, sb })
    }

    /// Opens an existing filesystem from the given path.
    pub fn open(path: &str) -> Result<Self> {
        let mut disk = Disk::open(path)?;
        let sb = Superblock::load(&mut disk)?;
        Ok(Self { disk, sb })
    }

    /// Creates a new file at the given path, returns its inode number.
    pub fn create_file(&mut self, path: &str) -> Result<u32> {
        let (parent_ino, name) = self.resolve_parent(path)?;
        let mut parent = Inode::load(&mut self.disk, &self.sb, parent_ino)?;

        if lookup(&mut self.disk, &self.sb, &parent, name).is_ok() {
            return Err(VsfsError::AlreadyExists(name.to_string()));
        }

        let ino = self.alloc_inode(FileType::File)?;
        let entry = DirEntry::new(ino, name)?;
        dir::add_entry(&mut self.disk, &self.sb, &mut parent, parent_ino, entry)?;

        Ok(ino)
    }

    /// Creates a new directory at the given path.
    pub fn mkdir(&mut self, path: &str) -> Result<()> {
        let (parent_ino, name) = self.resolve_parent(path)?;
        let mut parent = Inode::load(&mut self.disk, &self.sb, parent_ino)?;

        if lookup(&mut self.disk, &self.sb, &parent, name).is_ok() {
            return Err(VsfsError::AlreadyExists(name.to_string()));
        }

        let ino = self.alloc_inode(FileType::Directory)?;
        let entry = DirEntry::new(ino, name)?;
        dir::add_entry(&mut self.disk, &self.sb, &mut parent, parent_ino, entry)?;

        Ok(())
    }

    /// Looks up a path and returns its inode number.
    /// Walks the path component by component starting from the root (inode 0).
    pub fn lookup(&mut self, path: &str) -> Result<u32> {
        let mut ino = 0; // root directory is always inode 0
        for component in path.trim_start_matches('/').split('/') {
            if component.is_empty() {
                continue;
            }
            let inode = Inode::load(&mut self.disk, &self.sb, ino)?;
            ino = dir::lookup(&mut self.disk, &self.sb, &inode, component)?;
        }
        Ok(ino)
    }

    /// Reads data from a file at the given offset.
    pub fn read(&mut self, ino: u32, offset: u64, buf: &mut [u8]) -> Result<usize> {
        let inode = Inode::load(&mut self.disk, &self.sb, ino)?;
        file::read(&mut self.disk, &self.sb, &inode, offset, buf)
    }

    /// Writes data to a file at the given offset.
    pub fn write(&mut self, ino: u32, offset: u64, buf: &[u8]) -> Result<usize> {
        let mut inode = Inode::load(&mut self.disk, &self.sb, ino)?;
        file::write(&mut self.disk, &self.sb, &mut inode, ino, offset, buf)
    }

    /// Removes a file at the given path.
    /// Frees all data blocks, frees the inode, then removes the directory entry.
    pub fn unlink(&mut self, path: &str) -> Result<()> {
        let (parent_ino, name) = self.resolve_parent(path)?;
        let ino = self.lookup(path)?;

        let inode = Inode::load(&mut self.disk, &self.sb, ino)?;
        let mut data_bitmap = Bitmap::load(&mut self.disk, BitmapKind::Data)?;
        for &block in inode.direct.iter() {
            if block != 0 {
                data_bitmap.free(&self.sb, block)?;
            }
        }
        data_bitmap.write(&mut self.disk)?;

        let mut inode_bitmap = Bitmap::load(&mut self.disk, BitmapKind::Inode)?;
        inode_bitmap.free(&self.sb, ino)?;
        inode_bitmap.write(&mut self.disk)?;

        let parent = Inode::load(&mut self.disk, &self.sb, parent_ino)?;
        dir::remove_entry(&mut self.disk, &self.sb, &parent, name)?;

        Ok(())
    }

    /// Lists all entries in a directory.
    pub fn readdir(&mut self, ino: u32) -> Result<Vec<DirEntry>> {
        let inode = Inode::load(&mut self.disk, &self.sb, ino)?;
        dir::read_entries(&mut self.disk, &self.sb, &inode)
    }

    /// Allocates a new inode of the given type, returns its inode number.
    fn alloc_inode(&mut self, file_type: FileType) -> Result<u32> {
        let mut inode_bitmap = Bitmap::load(&mut self.disk, BitmapKind::Inode)?;
        let ino = inode_bitmap.alloc(&self.sb)?;
        inode_bitmap.write(&mut self.disk)?;

        let inode = Inode::new(file_type);
        inode.write(&mut self.disk, &self.sb, ino)?;

        Ok(ino)
    }

    /// Splits a path into the parent inode number and the final component name.
    fn resolve_parent<'a>(&mut self, path: &'a str) -> Result<(u32, &'a str)> {
        let path = path.trim_start_matches('/');
        let (parent_path, name) = match path.rfind('/') {
            Some(idx) => (&path[..idx], &path[idx + 1..]),
            None => ("", path),
        };

        let parent_ino = if parent_path.is_empty() {
            0
        } else {
            self.lookup(parent_path)?
        };

        if name.is_empty() {
            return Err(VsfsError::NotFound(path.to_string()));
        }

        Ok((parent_ino, name))
    }
}
