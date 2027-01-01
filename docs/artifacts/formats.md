# Portable formats

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every portable object format: disk layers (OverlayBD Native v1 with ZFile), the disk chain document and its assembly digest, filesystem profiles and root roles, memory chains and generations, the image-reads document, the publication root, the publication chunk and the sparse chunk record, integrity, chain identity, and their vectors |
| Owner area | artifacts |
| Depends on | [artifacts/README.md](README.md), [contracts/identity.md](../contracts/identity.md), [contracts/README.md](../contracts/README.md#shared-encodings) |

## Summary

| Format | Version | Identity | Vectors |
|---|---|---|---|
| Disk layer | OverlayBD Native v1 | Content name, or an assigned name for a layer of a guest's sealed delta | `vectors/artifacts/lsmt-layer.*` |
| ZFile | OverlayBD ZFile | Part of the object it encodes | `vectors/artifacts/zfile.*` |
| Disk chain document | Major 2 | SHA-256 of its canonical JSON | `vectors/artifacts/block-manifest.*` |
| Memory chain document | Major 2 | SHA-256 of its canonical JSON | `vectors/artifacts/memory-manifest.*` |
| Generation bitmap | With CRC32C | The generation's object name | `vectors/artifacts/bitmap.*` |
| Artifact manifest | 1 | SHA-256 of its canonical JSON ([artifacts/README.md](README.md#the-manifest-and-content-identity)) | `vectors/artifacts/manifest.*` |
| Image-reads document | Major 1 | SHA-256 of its canonical JSON | `vectors/artifacts/image-reads.*` |
| Publication root | 4 | SHA-256 of its stored bytes | `vectors/artifacts/root.*` |
| Sparse chunk record | 8 bytes | None | `vectors/artifacts/chunk-record.*` |

AgentRun keeps the upstream OverlayBD Native v1 and ZFile representations for disk layers so that
layers that upstream OverlayBD tools write are readable and layers AgentRun writes are readable by
them ([Interoperability](#interoperability)).

## Disk layers

A disk layer is one object: a tar archive that wraps one layer file, served under the media type
`application/vnd.oci.image.layer.v1.tar`. A tar member below 8 GiB has one ustar header; a larger one
carries a PAX `size` record, then the member header with an octal size of zero. The layer file is an
LSMT file, optionally stored as a ZFile.

### LSMT layer file

| Part | Layout |
|---|---|
| Header | A 4 KiB slot holding a 390-byte record |
| Data | The layer's own sectors |
| Index | Segment mappings of 16 bytes each, padded to 4 KiB |
| Trailer | A 4 KiB slot holding a record of the header's layout with the sealed flag |

Record (all little-endian):

| Bytes | Field | Value |
|---|---|---|
| 0..8 | `magic0` | `0x0002_0100_544d_534c` as u64 (`"LSMT\0\1\2"`) |
| 8..24 | `magic1` | `65 7e 63 d2 94 44 08 4c a2 d2 c8 ec 4f cf ae 8a` |
| 24..28 | `size` | 390 |
| 28..32 | `flags` | bit 0 header, bit 1 data file, bit 2 sealed |
| 32..40 | `index_offset` | Byte offset of the index in the layer file |
| 40..48 | `index_entries` | Number of mappings |
| 48..56 | `virtual_size` | The assembled disk's size; a multiple of 512 |
| 56..130 | UUID, parent UUID | Upstream's; written as zero, not read |
| 130..132 | reserved | 0 |
| 132, 133 | upstream flags | Each written as 1, not read |
| 134..390 | upstream fields | Written as zero, not read; the reader reads bytes 0..56 and requires the header's size to be 390 |

The header record has flags 3 (header, data file) with `index_offset` and `index_entries` zero; the trailer has flags 6 (data file, sealed) with the
index's byte offset and its mapping count, and a reader takes the index from the trailer (its extent is `index_offset` and 16 × `index_entries`).
Both records carry the virtual size. The data, the index (padded with zeros to 4 KiB) and the trailer follow the header slot in that order.

A **segment mapping** (16 bytes) says that a run of the virtual disk, in 512-byte sectors, belongs to
this layer and lives at an offset in it, or reads as zero:

| Bits | Field |
|---|---|
| low u64, bits 0..50 | `offset`: first sector of the virtual disk |
| low u64, bits 50..64 | `length`: sectors, at most 16,383 |
| high u64, bits 0..55 | `media_offset`: sector offset inside the layer file |
| high u64, bit 55 | `zeroed`: the run reads as zero |
| high u64, bits 56..64 | `tag`: zero on disk; a reader's merge sets it |

### Reading a chain

1. Fetch every declared bootstrap extent of every layer at once, except those whose bytes the chain
document carries.

2. Parse each layer's ZFile records and jump table, then its LSMT header, trailer and index.

3. Compare the document's index extent with the layer's sealed trailer; refuse a disagreement.

4. Merge the layer indexes, base first, into one ordered, non-overlapping view in memory: later
layers overwrite earlier ones, and a merged mapping's tag is the layer's position in the document.

5. Resolve each guest read from the view and fetch only the ZFile blocks that back it.

The reader never converts, repackages or repairs a layer, and never serializes the merged view. A
layer it cannot interpret is refused.

### Writing a layer

A writer writes the exact upstream layout forward into a bounded sink. A layer of a sealed delta is
read from the delta's own map: each owned data block is a mapping into the layer's data, each owned
zero a `zeroed` mapping; nothing is compared. Before anything publishes a layer, a verify step reads
it back once against its input, from the disk's start to its end: the CRC32C of each data run must be that of the bytes
given, an owned zero is checked by its mapping alone, and between them the layer must map nothing, since a block it owned
too much would hide the data of the layers beneath. Only a layer named by its content is hashed, once: its archive's header
states its size, so its name is known when it is whole. A memory generation is hashed while it is written, and its pages are
read back once, by their CRC32C too.

## ZFile

ZFile stores a byte stream as fixed-size blocks, each compressed alone, so any interval maps to one
contiguous run of encoded bytes.

| Part | Layout |
|---|---|
| Header | A 512-byte record |
| Blocks | Each block compressed alone, followed by a 4-byte CRC32C where `block_checksums` is set |
| Jump table | One u32 encoded length per block (the block and its checksum) |
| Trailer | A 512-byte record with the header's layout, the sealed flag and the final geometry |

Record (little-endian):

| Bytes | Field | Value |
|---|---|---|
| 0..8 | `magic0` | `"ZFile\0\x01\0"` as u64 |
| 8..24 | `magic1` | `74 75 6a 69 2e 79 79 66 40 41 6c 69 62 61 62 61` |
| 24..28 | `size` | 96 (the record body) |
| 28..32 | `digest` | CRC32C of the record, raw state, seed 0 |
| 32..40 | `flags` | bit 0 header, 1 data file, 2 sealed, 3 header authoritative, 4 digest computed |
| 40..48 | `index_offset` | Byte offset of the jump table |
| 48..56 | `index_entries` | Number of blocks, at most 16,777,216 |
| 56..64 | `original_size` | The decoded length |
| 64..68 | `index_crc` | CRC32C of the jump table, raw state, seed 0 |
| 68..72 | reserved | 0 |
| 72..76 | `block_size` | A power of two, at most 65,536 |
| 76 | `codec` | 1 LZ4, 2 zstd |
| 77 | `level` | The compression level, clamped to 0..255; written, never read |
| 78..84 | reserved | 0 |
| 84..88 | `dictionary_bytes` | 0 (no dictionary); the first block starts at 512 + this value |
| 88 | `block_checksums` | 1 when each block carries a CRC32C |
| 89..512 | reserved | 0 |

The header is written with flags `0x13` and `index_offset`, `index_entries`, `original_size` and `index_crc` zero; the trailer with flags `0x16` and the
final geometry. The writer never sets bit 3, so a reader takes the geometry from the sealed trailer. The record CRC (written where bit 4 is set,
checked where it is set) covers all 512 bytes with bytes 28..32 read as zero; `index_crc` covers the jump table's bytes only; a block's CRC covers its
compressed bytes only and follows them as a little-endian u32. "Raw" CRC32C starts from the seed as its internal state and omits the final complement.
A reader refuses a frame of 4 bytes or fewer, or longer than `block + block / 255 + 128 + 4`, and an `original_size` that is not
`ceil(size / block) × entries`. A layer a document describes is opened against it: its decoded length, its index's offset and entries and
its disk's size are compared before the index is read, so a layer of another object allocates nothing. Every layer of a chain
is of the chain's own disk size.

A reader takes the geometry from the header where the header says it is authoritative, and from the
sealed trailer otherwise. A block's checksum is CRC32C seeded with the salt 100,007, in upstream's raw
(uncomplemented) state. A block that fails its checksum fails the read that decoded it; the reader
fetches it again alone once, then fails the read.

| Use | Codec | Block | Checksums |
|---|---|---|---|
| Disk layer, `lz4` (default) | LZ4 | 16 KiB | Every block and record |
| Disk layer, `zstd:N` | zstd level N (1 to 22) | 16 KiB | Every block and record |
| Memory generation, `zstd:1` (default) or `zstd:N` | zstd | 64 KiB frames | Every frame and record |
| Memory generation, `lz4` | LZ4 | 64 KiB frames | Every frame and record |

A compression has one spelling (`zstd:3`, never `zstd:03` or `zstd:+3`), in a setting, an order and a key alike; another is refused.

A compressed generation's frame index object is its header, jump table and trailer back to back, exactly `1024 + 4 × frames` bytes; its reader
requires block checksums, records whose own CRC32C hold, no byte between the jump table and the trailer, the generation's codec, a block size
equal to `frame_bytes` (65,536, the only size read), a decoded size of `data pages × 4096` and an encoded size equal to the object's `size`: an
object read by ranges is hashed by nothing, so no byte of it may lack a checksum. **A compressed generation holds at most 16,777,216 frames, 1 TiB of packed pages.** The base
generation is sized by the whole guest, so the compressed memory of a guest above 1 TiB is refused at the writer's start (`publication_failed`, not
retried); a later generation is sized by its owned pages. A compressed disk layer of 16 KiB blocks holds at most 256 GiB.

Every reader reads any power-of-two block size up to 64 KiB, so a chain may mix block sizes. A writer
that hands blocks to a frame pool keeps one block in flight per pool thread and writes them in order,
so the file and its jump table are byte for byte what one thread writes.

## Chains

| Chain | Document | Identity |
|---|---|---|
| Disk chain | The disk chain document | `sha256:` of its encoding |
| Memory chain | The memory chain document | `sha256:` of its encoding |

A **remote part** is named by (memory chain identity, first generation, last generation). Documents
are frozen by validation and encoding; no path yields a digest without the validation. **A chain document's encoding is compact JSON with its keys
in the order of its table below, not sorted** (no whitespace, no map), at most 1 MiB; the identity is the SHA-256 of those bytes. A reader validates the
bytes it received and keeps them: it never re-encodes a document to check it. Unknown keys are refused (a layer's extents excepted). Inside a
document an object is named by its digest as 64 lowercase hexadecimal digits with no prefix, or by an assigned name `uuid7-<tenant>-<32 hex>`.

What a reader answers of a document it does not decode depends on the cause. Bytes that are damaged (a checksum, a length) are
`artifact_unavailable`: another copy may be whole. A version the reader does not know is `node_infeasible`: a node of a later build may read
it. A document that breaks a rule is `unsupported` and is not tried again: it is named by its bytes, so every copy breaks the same rule on every node.

### Disk chain document

| # | Key | Type | Rule |
|---|---|---|---|
| 1 | `major` | u16 | 2 |
| 2 | `minimum_reader_major` | u16 | At most 2 |
| 3 | `subject` | digest | Lineage: the image or parent checkpoint this chain derives from; no reader compares it |
| 4 | `logical_block_size` | u32 | A power of two from 512 to 65,536 |
| 5 | `virtual_size` | u64 | Above 0, a multiple of the block size |
| 6 | `filesystem` | object tagged by `kind` (first) | A profile read from the image's own superblock ([Filesystem profiles and root roles](#filesystem-profiles-and-root-roles)) |
| 7 | `root` | object tagged by `kind` | The image's role |
| 8 | `lowers` | array of layers | Base first, 1 to min(`max_layer_depth`, 128) |
| 9 | `writable_upper` | string | `sparse_bitmap_wal`: the local writer's format |
| 10 | `writable_upper_alignment` | u32 | A power of two, at least the block size |
| 11 | `max_layer_depth` | u16 | The deepest chain the producer qualified |
| 12 | `producer` | string | 1 to 256 printable ASCII bytes: the producer build |
| 13 | `bootstrap` | array, at least 1 | `{object, extent, bytes?}`: the extents a node must hold before the first guest read, each a non-empty extent inside one of the chain's own layers; `bytes` (standard base64 with padding) present on every entry or on none |
| 14 | `prefetch` | array, at most 4,096 | `{"logical": {offset, length}}`: advisory recorded first reads; the key is left out when empty |

A **layer** is, in this order: `media_type` (1 to 256 printable ASCII bytes), `digest`, `encoded_size` (u64), `payload` (`{offset, length}`, the
non-empty extent inside the tar), `layer_size` (u64, decoded, at least 8,192: its header and its trailer), `index` (`{offset, length}`), `index_entries` (u64, 1 to 67,108,864, and `index.length` = 16 × entries).
An image or a delta that maps nothing is no layer: a publication leaves out a delta the guest wrote nothing to, and a base of holes, as a disk laid out whole in its delta stands on.
A document carries inline bootstrap bytes only when every extent has them, their total is at most 256 KiB, and the root is not `overlay_lower` or
`overlay_metadata`.

| Limit | Value |
|---|---|
| Encoded size | 1 MiB |
| Layers | 128 |
| Bootstrap bytes | 256 MiB in all; 256 KiB carried inline |
| Index entries | 67,108,864 per layer |
| Prefetch ranges | 4,096 |
| A media type or producer | 256 bytes |
| An object's size, here, in a memory chain document and in a root | 4 TiB: what a reader keeps for an object grows with its size |

A document carries its bootstrap bytes for all its extents or for none. A node that holds such a
document makes no request to the origin before the first guest read. The bytes appear only in the
stored document and on the node channel; a database row, a log or an answer leaves them out.

### Assembly digest

The **assembly digest** is `sha256:` of the 22 bytes `agentrun-disk-assembly` and a NUL byte, followed by compact JSON of
`{"major", "logical_block_size", "virtual_size", "lowers"}` in that order, `lowers` being the document's whole layer objects in order. It leaves out
everything that does not decide the disk's bytes (`minimum_reader_major`, `subject`, `filesystem`, `root`, the upper's fields, `max_layer_depth`,
`producer`, `bootstrap`, `prefetch`) and is computed only when asked for. Two documents of
one assembly read as the same disk. A node adopts a flat file as the realization of a document only by
assembly.

### Filesystem profiles and root roles

| Profile | Fields |
|---|---|
| `ext4` | `block_size`, `incompat_features`, `ro_compat_features` |
| `erofs` | `block_size`, `inline_data` (bool), `incompat_features`, `extra_devices` (u16) |
| `whole_disk` | `logical_sector_bytes`, `physical_sector_bytes` (a Windows or macOS disk) |

The profile is read from the superblock at offset 1024. An EROFS image has blocks of 4,096 bytes, the page a guest maps, and no incompatible
feature but the zero padding its writers note whether they compress or not (0x1), chunked files (0x4) and a device table (0x8): one whose file data is
compressed is refused. A template's filesystems use 4,096-byte blocks; a guest may make another ext4 on its own disk, whose block size
nothing limits.

| Role | Filesystem |
|---|---|
| `disk`, `overlay_upper` | Writable ext4 |
| `overlay_lower` | EROFS, `inline_data: false`, no extra device |
| `overlay_metadata {layers}` | EROFS, `inline_data: false`, one extra device per layer |
| `whole_disk {runtime}` | `whole_disk`: a firmware-booted guest's disk, with the sectors its runtime's `boot.disk` presents |

Roots: `{"kind": "disk"}`; `{"kind": "whole_disk", "runtime"}`; `{"kind": "overlay_upper", "layers" (1 to 4, unique, base first), "metadata"?, "direct" (strictly ascending, disjoint, at most 16), "runtime"?}`; `{"kind": "overlay_lower"}`; `{"kind": "overlay_metadata", "layers" (2 to 4)}`. A
`runtime` is `{platform: {os: linux | windows | android | macos, architecture: x86_64 | aarch64}, boot}`, `boot` being `{"kind": "linux_kernel"}` or
`{"kind": "uefi", firmware: {sha256, size_bytes}, firmware_state: "volatile", disk: {logical_sector_bytes, physical_sector_bytes}, vm_shape?: {vcpus, memory_mib}}`. A `uefi`
boot's firmware is not empty, and its sectors are 512 bytes, logical and physical, or both 4,096; a macOS runtime names its `vm_shape` and no other
runtime does. The runtime of an `overlay_upper` boots a Linux kernel, since no firmware mounts an overlay.

An `overlay_upper` names 1 to 4 layers, each once, and the image of metadata exactly when it names 2 or
more; that image is none of its layers. The **image of metadata** holds the directories and inodes of the merged view and none of the
file data: each file maps its data by one chunk from the layer that holds it. Its device table entry
`i` is tagged with layer `i`'s superblock UUID and spans that layer's blocks; it is padded to whole
2 MiB units and is at most 256 MiB.

### Memory chain document

| # | Key | Type | Rule |
|---|---|---|---|
| 1 | `major` | u16 | 2 |
| 2 | `minimum_reader_major` | u16 |  |
| 3 | `subject` | string | The artifact ID of the checkpoint these objects realize |
| 4 | `geometry` | object | `{page_size (4096 only), regions: [{guest_base, len}]}`: regions page-aligned, ascending, not overlapping, 1 byte to 2 TiB in all |
| 5 | `vmm` | object | `{backend, snapshot_format, cpu_template}`, what the restore needs, each 1 to 256 printable ASCII bytes; `rounds` in all three for a handoff's round, which no guest is restored from |
| 6 | `generations` | array | Base first (the base owns every page), 1 to min(`max_generation_depth`, 64) |
| 7 | `state` | object | The VMM state object, fetched whole before a restore (at most 64 MiB); empty for a handoff's round, and for nothing else |
| 8 | `max_generation_depth` | u16 | Above 0 |
| 9 | `producer` | string | Provenance |
| 10 | `prefetch` | array | `[{first_page, pages}]`, **always written, even empty**: advisory recorded first reads inside the image, not overlapping, at most 16,384 |

An **object** is `{media_type, digest, size}`. Every key is required; unknown keys are refused.

A **generation** is, in this order, `owned` (the bitmap object), `zero` (the bitmap object), `data`, `owned_pages`, `zero_pages`; `data` is tagged by
`encoding`: `{"encoding": "empty"}`, `{"encoding": "raw", object}`, or `{"encoding": "zfile_lz4" | "zfile_zstd", object, index, frame_bytes: 65536}`:

| `data` | Stored as |
|---|---|
| `empty` | No object: every owned page reads as zero |
| `raw` | The owned non-zero pages packed in page order: at least one |
| `zfile_lz4`, `zfile_zstd` | A ZFile of 64 KiB frames of the packed pages, and a separate frame index object (header, jump table, trailer) |

Every generation owns a page: one that would own none is not written. A compressed generation's object is at least the
two records and, for each frame, one byte, its checksum and its jump table entry: `1024 + 9 × frames` bytes.

A page's offset in the data object is its rank among the generation's owned, non-zero pages. A reader
resolves a page from the newest generation that owns it.

A reader keeps a **rank index** beside each opened bitmap: a running count of set bits every 16 words, so a rank is one
lookup and at most 16 population counts, and the index is a sixteenth of the bitmap (128 KiB for a 64 GiB image). The frames it
keeps decoded for a compressed generation are evicted first in, first out. Eight are kept: two made restores about 60 ms slower
at the median at 100 restores and decoded 7-10 % more bytes (M-351).

| Limit | Value |
|---|---|
| Encoded size | 1 MiB |
| Generations | 64 |
| Guest memory | 2 TiB |
| Frames kept decoded per open compressed generation | 8 |

### Generation bitmap

```
words:  ceil(pages / 64) u64, little-endian; bit i of word w is page 64w + i
crc:    u32, little-endian: CRC32C (standard) of the words' bytes

```

A reader checks the CRC32C before it reads a bit: a bitmap has an assigned name, which nothing checks
the bytes against, and damage that kept the count of set bits would move every later page. A count
that differs from `owned_pages` or `zero_pages` refuses the generation, and so does a zero page that the generation does
not own: a page is zero because its generation says so, and one that it does not own is an earlier generation's. A frame
index of another codec than the document names for the generation's data is refused as well.

## Image-reads document

A startup checkpoint's build may record which blocks of each overlay image its recorder read first
([artifacts/remote-reads.md](remote-reads.md#the-record-of-first-reads)). It stores them as one content-named object its root
names (`image_reads`), compact JSON in this key order:

| # | Key | Type | Rule |
|---|---|---|---|
| 1 | `major` | u16 | 1; a reader refuses another before it reads the other keys |
| 2 | `images` | array, 1 to 5 | `{image, reads}`, each image once, in the order the root's role names them |

| Key | Type | Rule |
|---|---|---|
| `image` | 64 lowercase hex | The identity of the image's disk chain document: the `chain` blob of the image's manifest |
| `reads` | array, 1 to 16,384 | `{offset, length}` in bytes of the image's disk, in first-read order: each a non-empty run of whole 4 KiB blocks, none overlapping another |

An image the recorder read nothing of is left out, and a build that read nothing of any image stores no document. Every key is required and
unknown keys are refused. A reader that holds the image's chain document also refuses a run that ends past the image's virtual size or is not
whole blocks of its logical block size; it drops that image's record and keeps the others.

| Limit | Value |
|---|---|
| Encoded size | 8 MiB (any document within the other limits fits) |
| Images | 5 (four layers and an image of metadata) |
| Runs per image | 16,384 |

## Publication root

A publication in a durable origin is its objects and one **root** that names them. The root is stored
last and is the commit. It is stored as its JSON body, one newline (`0x0A`), then the bytes of the
objects that `bundle` names, in that order. The body holds no newline.

| # | Field | Meaning |
|---|---|---|
| 1 | `version` | 4; the body's first key; a reader refuses another number before it reads the other fields |
| 2 | `artifact_id` | The artifact |
| 3 | `manifest_digest` | Its manifest's content digest (64 lowercase hex) |
| 4 | `manifest` | The manifest itself ([artifacts/README.md](README.md#the-manifest-and-content-identity)) |
| 5 | `template` | The checkpoint's template reference |
| 6 | `agent_version` | The agent wire version of the checkpoint's guest, `major.minor` |
| 7 | `closure` | `{"kind": "directory", manifest, memory_image, rootfs}` (each chained file `{name, size}` or `null`) or `{"kind": "descriptor", path}` |
| 8 | `memory_chain` | `{document, objects: [{digest, size}]}`, the memory chain's document and objects, or `null` |
| 9 | `rootfs_chain` | The same for the disk chain, except the registered template's layers, or `null` |
| 10 | `rootfs_base` | `{layers, image: {digest, size}}`: how many of the disk chain's lowest layers are the ones that its template shares with other chains, and the image that they make: `digest` is their assembly digest, which names the image wherever a node holds it decoded, and `size` the disk's. A statement and no object: no origin stores the image and `copies` does not name it. `null` where the publishing node knows no such layers |
| 11 | `tools` | `{digest, size}` of the tools drive the guest booted from, or `null` |
| 12 | `toolkits` | The checkpoint's toolkit mounts, export path and exports; the key is left out when there are none |
| 13 | `image_reads` | `{digest, size}` of the build's [image-reads document](#image-reads-document); the key is left out when the build recorded none. A reader that does not know the key refuses the root |
| 14 | `bundle` | `[{digest, size}]`: the objects whose bytes follow the body, in order, copies of objects the publication also stores on their own |
| 15 | `copies` | `[{name, copy}]`, sorted by name, each name once: for every object the root references (the chain documents and objects, the tools drive, the image-reads document, the closure's files), the physical copy on the root's origin that the publication stored or reused. A reader makes an object's key `objects/<name>.<copy>` from it and never asks the store ([artifacts/publication.md](publication.md#object-keys-and-copies)). A name in a document the root references and missing here, a name twice, or a copy that is not a lowercase UUIDv7 text refuses the root |

The body is compact JSON in this key order; the stored root is the body, one newline (`0x0A`), then the bundle's bytes, and its name is the SHA-256 of
the whole stored bytes.

A root is at most 4 MiB with its bundle; the body alone, the embedded manifest included, must fit, so a publication whose body would pass 4 MiB is refused (`publication_failed`, not retryable) and its bundle is filled only with what still fits. A reader checks that the bundle's lengths add up to the bytes
after the body and that it holds only objects the root or its manifest names, each once and at the size stated there, and takes each carried object as the bytes the body names; it reads a root under its
name without hashing it. A publication fills the bundle with what a restore reads before its guest
runs, each group whole or not at all, in this order, while the root fits: the disk chain document; the
memory chain document; the manifest; the closure's other files; every bitmap and frame index of the
memory chain. It leaves out a group whose objects it does not hold all of. The image-reads document is never bundled: no restore reads
it before its guest runs.

## Publication chunk and sparse chunk record

The **publication chunk** is 16 KiB: every range cache key, coalescing limit and fetch is counted in
chunks. The sparse chunk cache stores per object a `data` file with each chunk at its offset and a
`records` file of 8 bytes per chunk:

| Bytes | Value |
|---|---|
| 0..4 | CRC32C (standard) of the chunk, little-endian |
| 4..8 | `CHNK`, or `FMTC` for a chunk whose own format checks every byte (a ZFile with block checksums) |

An all-zero record is absent: a hole needs no marker. An `FMTC` chunk carries no node checksum; its
decoder checks it.

## Integrity

| Use | CRC | Seed |
|---|---|---|
| ZFile block and frame | CRC32C, raw state | Salt 100,007 |
| ZFile record and jump table | CRC32C, raw state | 0 |
| Sparse chunk record, generation bitmap, local delta metadata, run table, dirty set | CRC32C, standard | — |

CRC32C uses the Castagnoli polynomial; an implementation folds with carry-less multiplication where
the CPU offers it. Unit vectors pin both the raw and the standard forms. `agentrun-artifact-format` has the one function of
both forms, chosen by the CPU when the program runs; the local COW engine, which both VMMs link, computes its page and
header checksums with the `crc32` instruction.

A layer or a memory object that is stored with the compression `none` has no check of its own: what a range of it brings is
trusted as its source and the connection to it are, and damage on the way reaches the guest. Both defaults compress, and so check.

## Interoperability

| Direction | Qualification |
|---|---|
| AgentRun's reader over its own writer | A conformance corpus written and read back in CI |
| Upstream OverlayBD tools over AgentRun's layers | `overlaybd-create`, `overlaybd-apply`, `overlaybd-commit` and `overlaybd-resize` operate over a layer AgentRun wrote |
| AgentRun's reader over upstream layers | Layers from upstream `overlaybd-commit` (raw, ZFile LZ4 at two block sizes, ZFile zstd) are bound and read; `e2fsck` and `debugfs` judge the disk |

The upstream differential runs as root on Linux with e2fsprogs and the pinned upstream release (OverlayBD's tools from `github.com/containerd/overlaybd`; the release is pinned with its archive's SHA-256 at M0, [decisions/open-questions.md](../decisions/open-questions.md#overlaybd-release); the source's one recorded run used a vendor build `v1.0.18-aenv.1`, covering create, apply, commit and resize over raw layers and ZFile with LZ4 at 4 and 64 KiB and with zstd), as an
unprivileged user in a chroot ([implementation/test-strategy.md](../implementation/test-strategy.md#interoperability)).
