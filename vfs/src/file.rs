//! File read/write operations that translate byte-range requests into
//! block-level I/O through the inode's direct pointers.
//! Writes use a read-modify-write strategy for partial block updates and
//! automatically allocate new data blocks as needed.

use crate::bitmap::{Bitmap, BitmapKind};
use crate::disk::Disk;
use crate::error::{Result, VsfsError};
use crate::inode::Inode;
use crate::superblock::{BLOCK_SIZE, Superblock};

/// Reads data from a file inode at the given offset into a buffer.
pub fn read(
    disk: &mut Disk,
    sb: &Superblock,
    inode: &Inode,
    offset: u64,
    buf: &mut [u8],
) -> Result<usize> {
    if offset >= inode.size as u64 {
        return Ok(0);
    }

    let read_size = buf.len().min((inode.size as u64 - offset) as usize);
    let mut bytes_read = 0;

    while bytes_read < read_size {
        let file_offset = offset as usize + bytes_read;
        let block_idx = file_offset / BLOCK_SIZE;
        let block_off = file_offset % BLOCK_SIZE;

        let data_block = inode.direct[block_idx];
        if data_block == 0 {
            break;
        }

        let disk_offset = sb.data_block_offset(data_block);
        let block_bytes = disk.read(disk_offset, BLOCK_SIZE)?;

        let to_copy = (read_size - bytes_read).min(BLOCK_SIZE - block_off);
        buf[bytes_read..bytes_read + to_copy]
            .copy_from_slice(&block_bytes[block_off..block_off + to_copy]);

        bytes_read += to_copy;
    }

    Ok(bytes_read)
}

/// Writes data to a file inode at the given offset, allocating blocks as needed.
pub fn write(
    disk: &mut Disk,
    sb: &Superblock,
    inode: &mut Inode,
    inumber: u32,
    offset: u64,
    buf: &[u8],
) -> Result<usize> {
    let mut data_bitmap = Bitmap::load(disk, BitmapKind::Data)?;
    let mut bytes_written = 0;

    while bytes_written < buf.len() {
        let file_offset = offset as usize + bytes_written;
        let block_idx = file_offset / BLOCK_SIZE;
        let block_off = file_offset % BLOCK_SIZE;

        if block_idx >= inode.direct.len() {
            return Err(VsfsError::NoSpace);
        }

        // allocate a new data block if this slot is unused
        if inode.direct[block_idx] == 0 {
            let new_block = data_bitmap.alloc(sb)?;
            inode.direct[block_idx] = new_block;

            if let Err(e) = inode.write(disk, sb, inumber) {
                // undo the allocation before returning the error
                data_bitmap.free(sb, new_block)?;
                data_bitmap.write(disk)?;
                inode.direct[block_idx] = 0;
                return Err(e);
            }

            data_bitmap.write(disk)?;
        }

        let data_block = inode.direct[block_idx];
        let disk_offset = sb.data_block_offset(data_block);

        // read-modify-write: preserve existing block contents
        let mut block_bytes = disk.read(disk_offset, BLOCK_SIZE)?;
        let to_copy = (buf.len() - bytes_written).min(BLOCK_SIZE - block_off);
        block_bytes[block_off..block_off + to_copy]
            .copy_from_slice(&buf[bytes_written..bytes_written + to_copy]);
        disk.write(disk_offset, &block_bytes)?;

        bytes_written += to_copy;
    }

    // update file size if we wrote past the end
    let new_size = (offset as usize + bytes_written).max(inode.size as usize);
    if new_size != inode.size as usize {
        inode.size = new_size as u32;
        inode.write(disk, sb, inumber)?;
    }

    Ok(bytes_written)
}
