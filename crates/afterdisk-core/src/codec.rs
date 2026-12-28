//! Snapshot serialization.
//!
//! A tree is written column by column without running state (no delta coding),
//! so an unchanged region of the disk yields an identical run of bytes. That
//! lets zstd store a snapshot as a patch against an earlier one simply by using
//! the earlier bytes as a prefix. Every frame carries a checksum.

use crate::{Error, Result};
use afterdisk_scan::{Node, Tree, flags};
use std::io::{Read, Write};

const MAGIC: &[u8; 4] = b"ADT1";
const LEVEL: i32 = 3;

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Result<u64> {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = *self.data.get(self.pos).ok_or(Error::Corrupt("unexpected end"))?;
            self.pos += 1;
            v |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err(Error::Corrupt("oversized integer"));
            }
        }
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len());
        let end = end.ok_or(Error::Corrupt("unexpected end"))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}
fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

pub fn serialize(tree: &Tree) -> Vec<u8> {
    let n = tree.nodes.len();
    let mut out = Vec::with_capacity(tree.names.len() + n * 20);
    out.extend_from_slice(MAGIC);
    put(&mut out, n as u64);
    put(&mut out, tree.names.len() as u64);
    out.extend_from_slice(&tree.names);
    out.extend(tree.nodes.iter().map(|n| n.flags));
    for n in &tree.nodes {
        put(&mut out, n.name_len as u64);
    }
    for n in tree.nodes.iter().filter(|n| n.is_dir()) {
        put(&mut out, n.child_count as u64);
    }
    for n in tree.nodes.iter().filter(|n| !n.is_dir()) {
        put(&mut out, n.size);
    }
    for n in tree.nodes.iter().filter(|n| !n.is_dir()) {
        put(&mut out, n.alloc);
    }
    for n in &tree.nodes {
        put(&mut out, zigzag(n.mtime));
    }
    for n in &tree.nodes {
        put(&mut out, n.ino);
    }
    out
}

pub fn deserialize(data: &[u8]) -> Result<Tree> {
    let mut r = Reader { data, pos: 0 };
    if r.bytes(4)? != MAGIC {
        return Err(Error::Corrupt("unknown format"));
    }
    let n = r.varint()? as usize;
    let names_len = r.varint()? as usize;
    if n == 0 || n > data.len() || names_len > data.len() {
        return Err(Error::Corrupt("impossible size"));
    }
    let names = r.bytes(names_len)?.to_vec();
    let mut nodes: Vec<Node> =
        r.bytes(n)?.iter().map(|&flags| Node { flags, ..Default::default() }).collect();
    if !nodes[0].is_dir() {
        return Err(Error::Corrupt("root is not a directory"));
    }
    let mut at = 0u64;
    for node in &mut nodes {
        let len = r.varint()?;
        node.name_start = at as u32;
        node.name_len = u16::try_from(len).map_err(|_| Error::Corrupt("name too long"))?;
        at += len;
    }
    if at != names_len as u64 {
        return Err(Error::Corrupt("names do not add up"));
    }
    for node in nodes.iter_mut().filter(|n| n.flags & flags::DIR != 0) {
        node.child_count = r.varint()? as u32;
    }
    for node in nodes.iter_mut().filter(|n| n.flags & flags::DIR == 0) {
        node.size = r.varint()?;
    }
    for node in nodes.iter_mut().filter(|n| n.flags & flags::DIR == 0) {
        node.alloc = r.varint()?;
    }
    for node in &mut nodes {
        node.mtime = unzigzag(r.varint()?);
    }
    for node in &mut nodes {
        node.ino = r.varint()?;
    }

    // Parents are implied by the order in which directories were laid out.
    let mut next = 1usize;
    let mut stack = vec![0u32];
    while let Some(id) = stack.pop() {
        let count = nodes[id as usize].child_count as usize;
        let end = next.checked_add(count).filter(|&e| e <= n);
        let end = end.ok_or(Error::Corrupt("directory overflows"))?;
        nodes[id as usize].first_child = next as u32;
        for (i, child) in nodes[next..end].iter_mut().enumerate().rev() {
            child.parent = id;
            if child.flags & flags::DIR != 0 {
                stack.push((next + i) as u32);
            }
        }
        next = end;
    }
    if next != n {
        return Err(Error::Corrupt("orphaned entries"));
    }
    let mut tree = Tree { nodes, names };
    tree.finish();
    Ok(tree)
}

fn window_log(len: usize) -> u32 {
    (usize::BITS - len.leading_zeros()).clamp(20, 30)
}

/// Compresses `raw`, optionally as a patch against `base`.
pub fn compress(raw: &[u8], base: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut enc = match base {
        Some(b) => zstd::stream::write::Encoder::with_ref_prefix(Vec::new(), LEVEL, b)?,
        None => zstd::stream::write::Encoder::new(Vec::new(), LEVEL)?,
    };
    enc.include_checksum(true)?;
    enc.window_log(window_log(raw.len() + base.map_or(0, <[u8]>::len)))?;
    enc.long_distance_matching(true)?;
    enc.set_pledged_src_size(Some(raw.len() as u64))?;
    enc.write_all(raw)?;
    Ok(enc.finish()?)
}

pub fn decompress(blob: &[u8], base: Option<&[u8]>, raw_len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(raw_len);
    let mut read = |mut d: zstd::stream::read::Decoder<'_, std::io::BufReader<&[u8]>>| {
        d.window_log_max(30)?;
        d.read_to_end(&mut out).map(|_| ())
    };
    match base {
        Some(b) => {
            read(zstd::stream::read::Decoder::with_ref_prefix(std::io::BufReader::new(blob), b)?)
        }
        None => read(zstd::stream::read::Decoder::with_buffer(std::io::BufReader::new(blob))?),
    }
    .map_err(|_| Error::Corrupt("checksum or stream error"))?;
    if out.len() != raw_len { Err(Error::Corrupt("wrong length")) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterdisk_scan::TreeBuilder;

    pub fn sample(extra: bool) -> Tree {
        let mut b = TreeBuilder::new();
        for i in 0..5000u64 {
            let ino = i.wrapping_mul(2654435761) % 10_000_000;
            b.file_ino(
                &format!("d{}/e{}/file{i}.dat", i % 17, i % 5),
                i * 37,
                1_700_000_000 + i as i64,
                ino,
            );
        }
        b.dir("empty", -5, 9, flags::UNREADABLE);
        if extra {
            b.file("d3/new.bin", 1 << 40, 1_800_000_000);
        }
        b.build()
    }

    #[test]
    fn round_trip() {
        let t = sample(false);
        assert_eq!(deserialize(&serialize(&t)).unwrap(), t);
    }

    #[test]
    fn patches_are_small_and_need_the_right_base() {
        let (a, b) = (serialize(&sample(false)), serialize(&sample(true)));
        let full = compress(&b, None).unwrap();
        let patch = compress(&b, Some(&a)).unwrap();
        assert!(patch.len() * 20 < full.len(), "{} vs {}", patch.len(), full.len());
        assert_eq!(decompress(&patch, Some(&a), b.len()).unwrap(), b);
        let mut wrong = a.clone();
        wrong[1000] ^= 0xff;
        wrong[40_000] ^= 0xff;
        assert!(decompress(&patch, Some(&wrong), b.len()).is_err());
    }

    #[test]
    fn damaged_data_is_an_error_not_a_panic() {
        let raw = serialize(&sample(true));
        for cut in [0, 3, 5, 100, raw.len() / 2, raw.len() - 1] {
            assert!(deserialize(&raw[..cut]).is_err());
        }
        for i in (0..raw.len()).step_by(997) {
            let mut bad = raw.clone();
            bad[i] ^= 0x55;
            let _ = deserialize(&bad);
        }
    }
}
