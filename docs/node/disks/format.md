# Local delta format

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The byte layout of a local copy-on-write delta, its ownership map, its chain index, the read-only device descriptor and device record, their bounds and validation, and worked byte examples |
| Owner area | storage |
| Depends on | [node/disks/README.md](README.md), [node/disks/operations.md](operations.md), [node/disks/chains.md](chains.md), [contracts/README.md](../../contracts/README.md#shared-encodings) |

## Scope of the format

A **local delta** is a file on one node. It is not a portable object: a publication encodes a
sealed delta into a portable layer ([artifacts/formats.md](../../artifacts/formats.md#disk-layers)).
The same format holds a disk's writes and a guest's memory layer ([node/memory/layers.md](../memory/layers.md#parts)).
Integers are little-endian. Reserved bytes are zero, and a reader refuses a file whose reserved
bytes are not.

## Constants

| Constant | Value | Meaning |
|---|---|---|
| `BLOCK` | 4096 | The copy-on-write block. The filesystem block must divide it. |
| `HEADER` | 4096 | The header size |
| `MAP_PAGE` | 4096 | One page of the ownership map: 4096 blocks, 16 MiB of payload |
| `MAX_SIZE` | 256 GiB | The largest logical size: a disk, or a memory file whose growth maximum is counted whole |
| `MAX_LAYERS` | 32 | The most layers over a base, the writer counted: a writer stands on at most 31 sealed deltas |
| `MAX_ALLOCATE_AHEAD` | 8 | The largest allocate-ahead shift: 2^8 blocks, 1 MiB |

## File layout

```
offset 0                         HEADER (4096 bytes)
offset 4096                      MAP: one ownership byte per block, ceil(size / 4096) bytes,
                                 rounded up to a multiple of 4096
offset 4096 + map_len            MAP CRCS: one CRC32C (u32) per map page, rounded up to 4096
offset payload_offset(size)      PAYLOAD: sparse, `size` bytes; block b at payload_offset + b * 4096

```

`map_len(size) = round_up(ceil(size / 4096), 4096)` and
`crc_len(size) = round_up(4 * map_len(size) / 4096, 4096)`, so
`payload_offset(size) = 4096 + map_len(size) + crc_len(size)`. The offset is a function of the
size alone: a VMM that writes a memory layer and a reader that maps it compute the same offset.

### Header

| Bytes | Field | Type | Values |
|---|---|---|---|
| 0..8 | `magic` | ASCII | `ARCOW001` |
| 8..16 | `size` | u64 | 1 to `MAX_SIZE`, a multiple of 4096 |
| 16 | `sealed` | u8 | 0 writer, 1 sealed |
| 17 | `parent_kind` | u8 | 0 a raw file, 1 a sealed delta, 2 a read-only device descriptor |
| 18..20 | `parent_name_len` | u16 | 1 to 4024 |
| 20 | `flush_policy` | u8 | 0 `order`: a flush orders requests and writes nothing; 1 `sync`: a flush also syncs the file |
| 21 | `payload_cache` | u8 | 0 direct I/O for the writer's own payload; 1 the page cache |
| 22 | `level` | u8 | 0 a writer sealed as it is; for a fold, one more than the highest level it folds |
| 23 | `part_kind` | u8 | 0 a file that holds its payload; 1 a remote part's descriptor (no payload) |
| 24 | `allocate_ahead` | u8 | 0 none; k in 1..=8: a writer allocates 2^k blocks at its first write into a chunk |
| 25 | `rebase` | u8 | 1: a writer created to rebase ([node/disks/chains.md](chains.md#rebase)) |
| 26..28 | reserved |  | zero |
| 28..32 | `header_crc` | u32 | CRC32C of bytes 0..4096 with this field read as zero |
| 32..32+n | `parent_name` | UTF-8 | One file name, no `/`, not `.` or `..`; resolves in the directory of the writer |
| 32+n..4056 | reserved |  | zero |
| 4056..4088 | `remote_digest` | 32 bytes | The part this file names: a descriptor's (`part_kind` 1) or a filled part's (`part_kind` 0, sealed, holding the part's payload); zero for every other file |
| 4088..4092 | `remote_first` | u32 | The first generation of the named part; zero when none is named |
| 4092..4096 | `remote_last` | u32 | The last generation of the named part; zero when none is named. A file that names a part must be sealed; a descriptor's length ends after its map, a filled part's after its payload |

### Ownership map

| Byte value | Name | The block reads |
|---|---|---|
| 0 | `inherit` | From the parent |
| 1 | `data` | The payload at the same logical offset; a hole there reads as zero |
| 2 | `zero` | As zero, whatever the parent holds |
| 3 to 255 | — | Refused |

A **sealed** file's map is complete: every block's byte is written or reads `inherit` from a hole, and the map CRC table
holds the CRC32C of each map page as it reads, so a map page that is a hole (never written) has the CRC32C of 4,096 zero
bytes, `0x98F94189`. A seal, a fold and a node-written delta compute the table over every map page the same way. A reader of a sealed map checks each page's CRC as it loads the page and
refuses the file on a mismatch. A reader loads a sealed map with one `SEEK_DATA` to the next map page that
holds data and one read of that page and up to 15 pages after it; a page of `inherit` bytes read from a hole
is passed over. A seek for data takes the file's inode lock, which a link of the file takes exclusively, so a
reader seeks once for each run of 16 pages, not once for each page. Evidence (sandbox-lab): historical
measurement M-286: in a traced burst of 1,000 restores of one
checkpoint, seeks of a layer's descriptor fell from 32,000 to 4,000 and the restore's memory layout p99 from
141.8 to 13.8 ms.

A **writer**'s map on disk is partial. While a writer runs, its engine writes no metadata for a
data write: the payload's allocation records it, because only the writer's own writes allocate
written payload blocks. The engine writes the map bytes of a zero's blocks before it punches them, so
the file records every owned zero. So a writer's map is its written allocation plus its recorded zeros,
whether the writer closed or died: **every recorded byte that is not `inherit` loads as `zero`, then every
written block of the payload becomes `data`**. A reopen rebuilds the map so, and so does a seal of a
writer no engine holds; both read only the parts of the map that are no hole. A writer's map CRC table is zero; only a seal writes it.

**Finding the written allocation.** The rebuild walks the payload with `SEEK_DATA` and `SEEK_HOLE`. For
a writer that allocates ahead ([operations.md](operations.md#allocate-ahead)) it then reads each data
range's extents with `FS_IOC_FIEMAP` and `FIEMAP_FLAG_SYNC` and drops the unwritten ones: `SEEK_DATA`
reports an unwritten extent as data once a read has brought its pages into the page cache, and an
allocated-ahead block that was never written would then rebuild as owned `data` that reads zeros and
hides the parent's bytes. The node's start-up probe reads an unwritten chunk into the page cache and
checks that a rebuild still finds it unowned ([roots.md](roots.md#filesystems)).
The filesystem's fragment size (`f_frsize`, not `f_bsize`) must divide 4096, so an allocation never
covers part of a block.

### Hole, unwritten extent, owned zero

These differ, and a reader must tell them apart:

| On disk | Map byte | Reads as |
|---|---|---|
| A hole in the payload | `inherit` | The parent's block |
| A hole in the payload | `data` or `zero` | Zero: a map entry that is not `inherit` and has no allocation reads as zero |
| An unwritten extent (allocated ahead, never written) | `inherit` | The parent's block: an unwritten extent owns nothing |
| Written data | `data` | The payload |
| Written data | `zero` | In a **sealed** file, zero: its map is exact, and the payload under a zero is ignored. In a **writer**, the data: a zero punches its payload, so an allocation under a recorded zero is a later write, and the rebuild takes allocation first and applies recorded zeros only to unallocated blocks |

A guest's discard is an owned zero, never a hole that falls through: a block that fell through to
the parent would bring back deleted content.

## Chain index

A chain index `<name>.index` beside the sealed delta `<name>` names the owner of each block of the
chain that `<name>` heads, so a writer attaches over `<name>` by mapping the index read-only and
shared, not by merging the map of every file of the chain. An index is written whole under another
name and renamed in place; it never changes after.

```
offset 0      INDEX HEADER (4096 bytes)
offset 4096   PAGE CRCS: one CRC32C (u32) per owner page, rounded up to 4096
offset O      OWNERS: one owner byte per block, rounded up to 4096-byte pages, sparse

```

`O = 4096 + round_up(4 * owner_pages, 4096)`, where `owner_pages = ceil(ceil(size / 4096) / 4096)`.

| Bytes | Field | Type | Values |
|---|---|---|---|
| 0..8 | `magic` | ASCII | `ARCIX001` |
| 8..16 | `size` | u64 | The chain's logical size |
| 16 | `count` | u8 | The sealed files of the chain, 1 to `MAX_LAYERS` (a full chain is 32 sealed files once its writer is sealed); each owner page holds only values up to `count`, or 255 |
| 17..20 | reserved |  | zero |
| 20..24 | `header_crc` | u32 | CRC32C of the 4096 header bytes with this field read as zero |
| 24..64 | reserved |  | zero |
| 64..64+8·32 | `inodes` | u64 × 32 | The inode of each sealed file, newest first; unused entries zero |
| 320..2368 | `page_bits` | 2048 bytes | One bit per owner page, lowest bit of the first byte first: 1 when the page holds an owner other than the base |
| 2368..4096 | reserved |  | zero |

| Owner byte | Meaning |
|---|---|
| 0 | The raw base |
| k in 1..=`count` | The k-th sealed file of the chain, newest first |
| 255 | An owned zero |
| other | Refused |

An owner page whose bit is clear is a hole, and every block of it is the base's. Its CRC entry is
zero. A reader refuses an index whose inodes do not name the files that its directory's chain walks
to by their names, in order. **An attach reads the header and the page CRC table, not the owner
pages**: the index is mapped read-only, and a reader checks an owner page's CRC the first time it
touches the page, so an attach costs no read in the disk's size. A page whose CRC does not match, or an
owner past the chain, fails only the request that reaches it, with `EIO`. An index is written with
its owner pages first and its header last, then renamed into place.

## Device descriptor

A **device descriptor** is a node-local file that binds a writer to one incarnation of a read-only
block device (a served immutable base). Every chain directory that uses the device keeps a hard link
of it. The links keep the descriptor and not the device: the serving process ends a device with its
last member, and the control process closes a run's root backing once its VMM is gone and no
publication reads the device any more. A device number is given again once its device is gone, so
every reader of a chain on a device, the VMM and an encode alike, checks the binding below on the
descriptor it reads through. A new device incarnation gets a new descriptor; a descriptor is never
rewritten.

| Bytes | Field | Type | Values |
|---|---|---|---|
| 0..8 | `magic` | ASCII | `ARCDB001` |
| 8..16 | `size` | u64 | The device's size |
| 16..24 | `device_number` | u64 | The block device's `dev_t` |
| 24..32 | `disk_sequence` | u64 | The kernel's disk sequence number (`BLKGETDISKSEQ`) |
| 32..64 | `content` | 32 bytes | The logical content identity: the assembly digest of the chain it serves |
| 64..66 | `name_len` | u16 | Length of the device alias name |
| 66..70 | `metadata_len` | u32 | 0 to 64 MiB of opaque node metadata after the header |
| 70..76 | reserved |  | zero |
| 76..80 | `header_crc` | u32 | CRC32C of the header bytes `0..80+name_len` with this field read as zero |
| 80..80+n | `name` | UTF-8 | The device alias name in the descriptor's chain directory |

A decoder refuses a descriptor whose alias name is not a plain file name or holds a NUL or is too long, whose `size` is
0, not a multiple of 4,096 or above the format's maximum, whose `disk_sequence` is 0, whose content digest is all zero, or
whose metadata length is above its bound. A VMM that opens a descriptor checks, on the device the alias names: it is a
block device, its device number equals the descriptor's, `BLKROGET` is read-only, `BLKGETSIZE64` equals `size`,
`BLKGETDISKSEQ` equals `disk_sequence`. A mismatch refuses the open.
The VMM reads only the fixed header and the name, never the metadata.

A **device record** (`ARCDR001`) has the descriptor's layout with a zero device number, sequence and
name. A hold keeps a record in place of a descriptor link: it names no device,
and a restore of the hold stands its chain on a new descriptor of the same content.

## Validation

A reader opens a delta and refuses it, with an error that names the field, when:

1. the magic is not `ARCOW001`, or the header CRC does not match;

2. `size` is 0, not a multiple of 4096, or above `MAX_SIZE`;

3. a flag byte holds a value outside its table;

4. `parent_name` is empty, holds `/`, is `.` or `..`, or does not end before byte 4056;

5. a reserved byte is not zero;

6. the file's length is not exactly `payload_offset(size) + size` (a `part_kind` 1 descriptor: exactly `payload_offset(size)`); holes are allowed, the file is sparse;

7. for a sealed file, a map page CRC does not match, or a map byte is above 2;

8. its parent's `size` differs from its own;

9. the chain is deeper than `MAX_LAYERS - 1` sealed files above the base.

A `part_kind` 1 descriptor holds a complete map and no payload. A disk engine, a fold and an unseal
refuse it; a chain walk, an index and a plan read its map as any sealed file's.

## Worked examples

Both examples use a disk of 1 MiB (256 blocks), so `map_len = 4096`, `crc_len = 4096`, and
`payload_offset = 12288`.

### A partial write over an inherited block

The guest writes 512 bytes of `0xAB` at offset 4196 (block 1, byte 100 of the block). Block 1 is
`inherit`; its parent is a raw base whose block 1 holds `0x11` in every byte.

1. The engine holds block 1 alone ([operations.md](operations.md#range-concurrency)).

2. It reads 4096 bytes of the parent at offset 4096: all `0x11`.

3. It merges: bytes 0..100 `0x11`, bytes 100..612 `0xAB`, bytes 612..4096 `0x11`.

4. It writes the 4096 merged bytes at file offset `12288 + 4096 = 16384` with direct I/O.

5. It records block 1 as `data` in its in-memory map. It writes no map byte: the allocation at
16384..20480 records the ownership.

6. A read of block 1 now returns the merged block from the payload.

7. At the seal, map byte 1 (file offset 4097) becomes `0x01`, and the CRC of map page 0 at file
offset 8192 is written.

A crash after step 4 and before the seal leaves the write recovered: a reopen finds the allocated
block with `SEEK_DATA` and rebuilds the map entry `data`. A crash before step 4 completes leaves no
allocation, and the guest was not answered, so the block still reads `inherit`.

### A zero over older data

The guest discards 8192 bytes at offset 0 (blocks 0 and 1). The writer's parent is a sealed delta
that owns blocks 0 and 1 as `data`.

1. The engine holds blocks 0 and 1 shared (whole blocks). They are not both `zero` already, so the zero runs.

2. It sets map bytes 0 and 1 to `0x02` in its live map, then writes **those two bytes only** (file offset 4096 and 4097),
never the whole map page: a zero of another queue in the same page writes its own bytes, and neither erases the other.

3. It punches nothing: neither block is `data` in the writer, and no zero of this engine failed. Had the writer owned a
block, it would punch that block's payload (`FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE`) after the map write.

4. A read of blocks 0 and 1 returns zeros: the map says `zero`, whatever the parent holds.

A crash after step 2 is safe: the payload holds no allocation there, and a reopen's rebuild applies the recorded zeros.
Where the payload did hold an allocation (a zero over the writer's own data) and the crash came between the map write and
the punch, the rebuild takes the data, which is the state before an unacknowledged zero: a zero is acknowledged only after
its punch.

## Vectors

| File | Covers |
|---|---|
| `vectors/disk/delta-header.valid.bin` | A sealed delta header over a sealed parent, with its expected decode |
| `vectors/disk/delta-header.invalid-crc.bin` | A header whose CRC does not match: refused `header_crc` |
| `vectors/disk/delta-header.invalid-name.bin` | A parent name that holds `/`: refused `parent_name` |
| `vectors/disk/partial-write.valid.json` | The 1 MiB delta of the first worked example after its seal (its written segments as hex), with the expected block reads |
| `vectors/disk/zero-over-data.valid.json` | The delta of the second worked example (its written segments as hex), with the expected block reads |
| `vectors/disk/chain-index.valid.bin` | A chain index of two sealed files |
| `vectors/disk/device-descriptor.valid.bin` | A device descriptor |
