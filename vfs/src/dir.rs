//! Directory operations — lookup, create, remove, and list directory entries.
//! Each directory entry is a fixed 32-byte record (4-byte inode number + 28-byte
//! null-terminated filename). Entries are stored linearly in the directory's data
//! blocks; an inumber of 0 marks an unused/deleted slot.

use crate::disk::Disk;
use crate::error::{Result, VsfsError};
use crate::inode::Inode;
use crate::superblock::{BLOCK_SIZE, Superblock};

pub const DIR_ENTRY_SIZE: usize = 32; // 4 bytes inode + 28 bytes name
pub const NAME_SIZE: usize = 28; // max filename length (null-terminated)
pub const ENTRIES_PER_BLOCK: usize = BLOCK_SIZE / DIR_ENTRY_SIZE;

#[derive(Debug, Clone, Copy)]
pub struct DirEntry {
    pub inumber: u32,          // inumber (0 = unused slot)
    pub name: [u8; NAME_SIZE], // fixed-size null-terminated filename
}

impl DirEntry {
    /// Creates a new directory entry.
    pub fn new(inumber: u32, name: &str) -> Result<Self> {
        let bytes = name.as_bytes();
        if bytes.len() >= NAME_SIZE {
            return Err(VsfsError::NameTooLong);
        }
        let mut name_buf = [0u8; NAME_SIZE];
        name_buf[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            inumber,
            name: name_buf,
        })
    }

    /// Returns the name of this entry as a string slice.
    pub fn name(&self) -> &str {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(NAME_SIZE);
        std::str::from_utf8(&self.name[..end]).unwrap_or("")
    }

    /// Returns true if this slot is unused.
    pub fn is_empty(&self) -> bool {
        self.inumber == 0
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut buf = vec![0u8; DIR_ENTRY_SIZE];
        buf[0..4].copy_from_slice(&self.inumber.to_le_bytes());
        buf[4..DIR_ENTRY_SIZE].copy_from_slice(&self.name);
        buf
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < DIR_ENTRY_SIZE {
            return Err(VsfsError::Corrupt);
        }
        let inumber = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let mut name = [0u8; NAME_SIZE];
        name.copy_from_slice(&bytes[4..DIR_ENTRY_SIZE]);
        Ok(Self { inumber, name })
    }
}

/// Looks up a name in a directory inumber, returns the inumber if found.
pub fn lookup(disk: &mut Disk, sb: &Superblock, dir_inumberde: &Inode, name: &str) -> Result<u32> {
    for_each_entry(disk, sb, dir_inumberde, |entry| {
        if !entry.is_empty() && entry.name() == name {
            return Some(entry.inumber);
        }
        None
    })
    .ok_or_else(|| VsfsError::NotFound(name.to_string()))
}

/// Adds a new entry to a directory inode, allocating a data block if needed.
pub fn add_entry(
    disk: &mut Disk,
    sb: &Superblock,
    dir_inode: &mut Inode,
    dir_ino: u32,
    entry: DirEntry,
) -> Result<()> {
    for block_idx in 0..dir_inode.direct.len() {
        // allocate a new data block if this slot is unused
        if dir_inode.direct[block_idx] == 0 {
            let mut data_bitmap = crate::bitmap::Bitmap::load(disk, crate::BitmapKind::Data)?;
            let new_block = data_bitmap.alloc(sb)?;
            data_bitmap.write(disk)?;
            dir_inode.direct[block_idx] = new_block;
            dir_inode.write(disk, sb, dir_ino)?;
        }

        let data_block = dir_inode.direct[block_idx];
        let offset = sb.data_block_offset(data_block);
        let block_bytes = disk.read(offset, BLOCK_SIZE)?;

        for slot in 0..ENTRIES_PER_BLOCK {
            let start = slot * DIR_ENTRY_SIZE;
            let e = DirEntry::from_bytes(&block_bytes[start..start + DIR_ENTRY_SIZE])?;
            if e.is_empty() {
                let entry_offset = offset + start as u64;
                disk.write(entry_offset, &entry.to_bytes())?;
                return Ok(());
            }
        }
    }
    Err(VsfsError::NoSpace)
}

/// Removes an entry by name from a directory inumber.
pub fn remove_entry(disk: &mut Disk, sb: &Superblock, dir_inode: &Inode, name: &str) -> Result<()> {
    for block_idx in 0..dir_inode.direct.len() {
        let data_block = dir_inode.direct[block_idx];
        if data_block == 0 {
            break;
        }
        let offset = sb.data_block_offset(data_block);
        let block_bytes = disk.read(offset, BLOCK_SIZE)?;

        for slot in 0..ENTRIES_PER_BLOCK {
            let start = slot * DIR_ENTRY_SIZE;
            let e = DirEntry::from_bytes(&block_bytes[start..start + DIR_ENTRY_SIZE])?;
            if !e.is_empty() && e.name() == name {
                // overwrite with zeroed entry to mark slot as free
                let entry_offset = offset + start as u64;
                disk.write(entry_offset, &vec![0u8; DIR_ENTRY_SIZE])?;
                return Ok(());
            }
        }
    }
    Err(VsfsError::NotFound(name.to_string()))
}

/// Reads all valid entries from a directory inumber.
pub fn read_entries(disk: &mut Disk, sb: &Superblock, dir_inode: &Inode) -> Result<Vec<DirEntry>> {
    let mut entries = Vec::new();
    for_each_entry(disk, sb, dir_inode, |entry| {
        if !entry.is_empty() {
            entries.push(entry);
        }
        None::<()>
    });
    Ok(entries)
}

/// Iterates over all directory entries, calling f on each one.
/// Returns the first Some value returned by f, or None if exhausted.
fn for_each_entry<T, F>(disk: &mut Disk, sb: &Superblock, dir_inode: &Inode, mut f: F) -> Option<T>
where
    F: FnMut(DirEntry) -> Option<T>,
{
    for &data_block in dir_inode.direct.iter() {
        if data_block == 0 {
            break;
        }
        let offset = sb.data_block_offset(data_block);
        let block_bytes = match disk.read(offset, BLOCK_SIZE) {
            Ok(b) => b,
            Err(_) => break,
        };
        for slot in 0..ENTRIES_PER_BLOCK {
            let start = slot * DIR_ENTRY_SIZE;
            if let Ok(entry) = DirEntry::from_bytes(&block_bytes[start..start + DIR_ENTRY_SIZE])
                && let Some(val) = f(entry)
            {
                return Some(val);
            }
        }
    }
    None
}
