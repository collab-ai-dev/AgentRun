# Template images

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What a template's root is and how it is made: root layouts, direct subtrees, building an overlay root from an OCI image, the image builder's recipes, an explicit base, encoding as a remote image, shared layers, and publishing a running sandbox's changes as a new layer |
| Owner area | artifacts |
| Depends on | [artifacts/formats.md](formats.md), [control-plane/templates.md](../control-plane/templates.md), [guest/boot-contract.md](../guest/boot-contract.md#boot-steps), [node/disks/roots.md](../node/disks/roots.md) |

## Root layouts

| Layout | Images | Guest view |
|---|---|---|
| Whole disk | One opaque GPT disk with its runtime and geometry | The firmware boots the guest's own system (Windows' system volume; OpenCore from a macOS disk's EFI partition); the host never mounts it |
| Overlay root | 1 to 4 read-only EROFS layers, a metadata image over 2 or more of them, and a writable ext4 disk holding `upper/`, `work/` and `direct/` | overlayfs over the mounted EROFS (the one layer, or the metadata image with each layer as one of its devices), with each direct subtree bind-mounted from the disk |

**A Linux guest starts only on an overlay root, on every backend.** A node registers as a template root only an overlay root's
writable disk or a whole disk; a layer or a metadata image alone is never a template root. A whole disk registers only with the
runtime registered for it (Windows or macOS on Cloud Hypervisor); an overlay root that is not Linux names its runtime (Android).
An overlay upper's manifest names its layers and metadata image by manifest digest; a restore attaches exactly those images, in
order.

| Direct subtree rule | Value |
|---|---|
| Count | At most 16 |
| Length | At most 128 bytes |
| Grammar | Absolute, normalized, components of `[A-Za-z0-9._-]` |
| Order | Ascending and disjoint |
| Reserved | Not at or under `/proc`, `/sys`, `/dev`, `/run`, `/tmp`, `/agentrun` |

## Builds

`agentrun-oci-template` runs offline, as root, on Linux:

1. The operator copies the image into an OCI image layout (`skopeo`, an unpacked `docker save`, `umoci`).

2. The tool resolves the image by tag or reference, and an index to one platform (the host's by default).

3. It checks every document and layer against its descriptor's digest and size.

4. It applies the layers in order, with their whiteouts, into a staging tree; the tree writer resolves every path inside the tree's
root with `openat2` and `RESOLVE_IN_ROOT`, and a `..` component, a hard link to a path the image does not hold, or a parent that is
not a directory refuses the image. It never writes over an existing output.

5. **Loopback names**: where the image's `/etc/hosts` names no `localhost` (absent, empty, or only other entries), it writes the
names a container runtime writes (`127.0.0.1 localhost`; `::1 localhost ip6-localhost ip6-loopback`; `fe00::0 ip6-localnet`;
`ff00::0 ip6-mcastprefix`; `ff02::1 ip6-allnodes`; `ff02::2 ip6-allrouters`) and `127.0.1.1 sandbox`, tab-separated, ahead of the image's
own entries (a file names `localhost` when an entry, outside a comment, has it as a name, in any case), as one more layer after the image's layers, reading the image's file inside the tree's root. An image whose file
names `localhost` keeps it. Over a base the file lands in the image's own layer. A container runtime writes this file at each
start, so a container image holds an empty one; without it a guest resolves no `localhost`. The template, not the boot, holds it,
so a boot and a restore pay nothing.

6. It builds the overlay root with the image builder and prints a JSON report: format, root, size, manifest digest, platform, layers,
entries, the image configuration, which `/etc/hosts` the template holds (`hosts`: `image` or `written`), and a suggested start
(for an operator to copy: the control plane derives no start).

| Option | Meaning |
|---|---|
| `--layout`, `--reference`, `--platform` | The OCI layout, the image in it, and the platform of a multi-platform image |
| `--size` | The writable disk's size, a whole number of 4,096-byte blocks and at least 16 MiB (the smallest ext4 the build makes, with its journal and the disk's top directories) |
| `--direct PATH[:UID:GID:MODE]` | A direct subtree |
| `--base` | An image in the layout whose layers start this image's layers ([An explicit base](#an-explicit-base)) |
| `--output` | A new directory for `lower.erofs`, `upper.ext4` and, over a base, `layer-2.erofs` and `metadata.erofs` |

An operator gives a standalone node its first template by hand: `agentrun-oci-template` over an OCI layout, `agentrun-remote-image encode-overlay` into the directory the node's configuration names as its origin, and `PUT /v1/templates/{name}` on the node's own API
naming the manifest. The node builds nothing on its own.

### What an image does at rest

Every sandbox of a template runs what its image runs, all the time. A program that wakes on a timer costs
little in one guest and a host in a thousand of them: a helper that asks for something every 100 ms can
take 10 thousandths of a CPU and more, and 1,000 idle sandboxes of its image keep 10 CPUs busy. Evidence
(sandbox-lab): 1,250 restored desktop sandboxes at rest kept 28 of 240 CPUs busy, 17.2 of the 19 thousandths that
each took by two clipboard helpers that asked the display server every 100 ms; the same helper at an interval of
1,000 ms brought a whole sandbox from 25.6 to 2.5 thousandths. The guest agent took 0.05 to 0.10 of them.

So let a service wait for an event where it can, and give a poll that has to stay an interval of a second or
more. A startup build logs what its guest used at rest ("what a startup guest still does at rest"): above
some 5 thousandths of a CPU, look in the guest for the program that wakes.

### Image builder recipes

| Image | Command | Result |
|---|---|---|
| Writable disk | `mkfs.ext4 -d <tree> -E lazy_itable_init=0,lazy_journal_init=1`, 4,096-byte blocks | One sparse image: the journal is not written; inode tables are punched by `mkfs.ext4`'s discard and marked zeroed |
| A layer | `mkfs.erofs -b 4096 -T0 --mkfs-time -U <uuid> -E noinline_data -L ar-noinline` | Padded to whole 2 MiB; file data plain and block-aligned, so a guest can map it directly |
| The metadata image | `mkfs.erofs -b 4096 --mkfs-time -T<base root time> -U <uuid> -L ar-noinline --ovlfs-strip=1 <layers>` | The merged view's metadata over the layers, its root set to the base layer's, padded to 2 MiB, checked against the layers |

The builder requires erofs-utils 1.9.4 or later. It derives each EROFS UUID from the input identity, the image's role, the format, the
direct subtrees and the producer release, so **one input builds one image byte for byte**. It reads the superblock back and states the
filesystem profile only after the superblock agrees with the recipe.

### An explicit base

With `--base`, layer 1 is the base image's tree alone and layer 2 holds what the image's own layers changed (each path the merged tree holds
differently, and a 0/0 character-device whiteout for each base path it lacks), under a metadata image over both. The tool first checks that
the image's first layers are the base's by content. An image that changes nothing of its base is the base alone. **Every image built on one
base has one layer 1, byte for byte**: one content-addressed object at the origin, in distribution and on a node, and every guest of every
image over it maps the host's one copy.

## Encoding as a remote image

`agentrun-remote-image` makes a template readable lazily:

| Command | Result |
|---|---|
| `encode-overlay --layer <erofs>... [--metadata <erofs>] --upper <ext4> --direct ... [--runtime <json>] --out <dir>` | A manifest per layer, one for the metadata image over 2 or more, and an upper manifest naming them; the upper is the template. The metadata image is checked against the layers first |
| `encode-disk --image <raw> --out <dir> --runtime <json>` | A whole-disk root of a raw GPT disk, read without mounting its filesystems |
| `encode --image <file> --out <dir>` | One layer over an all-zero base (a plain disk, for comparing readers; no node registers it as a template) |
| `import-qcow2`, `verify-qcow2` | Assemble ordered qcow2 parts into a read-only base, and check it, for a Windows or macOS image preparation |
| `inspect --manifest <file>` | What a manifest binds, without reading objects |
| `publish --dir <dir> --origin <toml>` | Upload every object under its name, manifests first-to-last bottom up, and print the registration body |
| `publish-tools` | Hash each tools image against its attestation, upload it, and print the body of a release stage |

Encoding reads only where the image holds data (`SEEK_DATA`, `SEEK_HOLE`), omits blocks that read as zero and carries every other block, under
`--object-compression` (`lz4` by default) in ZFile blocks of `--zfile-block-kib` (16 by default). It records filesystem metadata as prefetch
hints, at most 1,024 ranges and 64 MiB. The output directory is a complete-local origin.

## Shared layers

| Property | Mechanism |
|---|---|
| A base layer is one image per base and format, byte for byte | The recipes and `--base` |
| A layer's manifest has the role `overlay_lower`, a metadata image `overlay_metadata`, each named by its digest | Root roles ([artifacts/formats.md](formats.md#filesystem-profiles-and-root-roles)) |
| A node serves one read-only device per image it has not decoded, for every sandbox over it | [node/disks/roots.md](../node/disks/roots.md#served-bases) |
| A boot attaches every image as a pmem device only where the node holds each decoded; a restore keeps the transport its checkpoint recorded. A startup build whose guest maps its images directly boots them as pmem devices or fails ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)) | [node/disks/roots.md](../node/disks/roots.md#lower-images) |

## Layers from a sandbox

`POST /v1/sandboxes/{id}:template` with `memory: none` publishes a running sandbox as the next version of one of the caller's templates. The
node runs at most 2 publications at once; the guest first sweeps every free extent of its disks once while it runs. A sandbox whose root is not an
overlay root is refused before the sweep. The node:

1. 

   Decodes every image of the source version where it has not, while the guest runs and before anything is cut; a node that cannot refuses
as retryable. A sandbox that was restored over served images may run on a node that holds none of them.

2. 

   **Cuts the disk** with the guest's filesystems frozen and its vCPUs paused ([node/disks/chains.md](../node/disks/chains.md#frozen-cuts)): seals the VMM's local deltas and keeps them pinned; it makes no file of the disk's size.

3. 

   Starts `agentrund layer-encode`, which opens the image, the deltas and the version's images, gives up its privileges, and writes every changed
path, whole, as one tar stream, reading each block of the cut from the newest delta that owns it, or else the image. It reads the guest's
ext4 and the version's EROFS **in user space, with no mount**, bounded by the cut's inode count and size, and walks `upper/` as overlayfs
looks a path up: each directory of it goes with the directory of the version that it merges with, which is the one of its name in what its
parent merges with, or where its redirect says, or none where it is opaque:

| In `upper/` | In the layer |
|---|---|
| A character device 0/0 | A whiteout |
| A directory with `trusted.overlay.opaque=y` | An opaque directory |
| A file with `trusted.overlay.metacopy` | The file, whole, with its data from the version |
| A directory with `trusted.overlay.redirect` | The directory, whole and opaque, and each directory under it whole: what it merges with, and the guest's changes |
| Any other entry | The entry and its attributes, without `trusted.overlay.*` |

A file of several names in the version stays one file. Once the guest changed it, overlayfs shows the change at each of its names, by the
entry of `work/index/` that is named by the version's file, whichever name the guest wrote through and whether that name is still there. The
layer has each name that the guest still sees, those in a directory that moved among them, linked to the one copy.

4. 

   `mkfs.erofs --tar=f` builds the new layer from the stream with the producer's recipe; where the source holds 4 layers, the change folds into
the top layer, which the new layer replaces.

5. 

   Merges the layers into a new metadata image and checks it against the layers.

6. 

   Builds the writable disk from the child's second stream: the cut's `direct/` subtrees and empty `upper/` and `work/`, keeping the attributes
of the guest's `/`; the disk stays sparse.

7. 

   Uploads the layer, the metadata image and the writable disk, each before what names it. While one image is uploaded the next is encoded, and
each object leaves the node's disk once it is stored, so no more than two encoded images lie there. The writable disk is uploaded when both
others are stored. An upload that fails ends the publication: nothing is uploaded after it, and its files go.

8. 

   Holds the version as a template, its new images kept decoded as they were built, and builds its startup checkpoint as a prepare does,
with every step of one ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)): a build sandbox boots, its
application becomes ready, the version's `prime` and hook run, the guest settles, is trimmed and shed, and is captured (no freeze,
because the build sandbox ends at its checkpoint); then a first restore records what it reads.

9. 

   Reports the version and the sealed checkpoint; the control plane readies the checkpoint and records it with the version in one registration.
   The report states each image's object compression where this publication wrote its objects (the metadata image, the new layer, the writable
   disk) and none for a layer it kept, whose objects are the source's, written as their own publication asked.

With `memory: source`, none of these steps runs. The source is captured with its disk in one pause, and that capture is the version's one
startup checkpoint ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)). The guest in it has the source
version's images mounted, and no other image can take their place under its memory, so the version's root names exactly those: the source's
layers, its metadata image and its writable disk, each by the manifest and the copy the source has. The version uploads no image; what the
guest wrote is in the checkpoint, whose publication carries the disk of the same moment as the memory. Before the capture the node compares
the images its VM runs over with those the source version names, and refuses the publication where they differ: a node that starts the version
would hold other images than the checkpoint asks for. The node needs no image decoded and no image builder for it.

| Rule | Reason |
|---|---|
| An origin that does not hold the source version is refused | The version names the source's objects |
| A version is readable only by tenants that may read its source | The same |
| What a publication has done is on record in `publications/<operation>/` of the node's data directory, with its files: the cut, the streams, the copy of each object before its upload, and the images once all are stored | A control process that started again goes on behind the last whole step when the cell asks for the same operation: the guest is stopped once, and each object has one copy. A start of the host leaves nothing to go on from |
| A sandbox with a toolkit mount or an export path is refused; with `memory: source`, so is one with a scratch disk | Every reader of the version could read copies of its publisher's files, and a create would inherit mounts |

### The layer encoder

The ext4 reader, accepted features (`s_feature_incompat`):

- Accepts only `FILETYPE` 0x2 (required), `EXTENTS` 0x40, `64BIT` 0x80, `MMP` 0x100, `FLEX_BG` 0x200, `CSUM_SEED` 0x2000 and `LARGEDIR` 0x4000.

- Refuses any other bit: journal device, `META_BG`, `EA_INODE`, `INLINE_DATA`, encryption, case folding.

- Refuses `RECOVER` 0x4 as "journal needs recovery: not cut with its filesystem frozen". This is why template-publication cuts freeze.

The ext4 reader, structures and limits:

- Reads the superblock (magic 0xEF53, root inode 2), group descriptors, inodes, and extent trees (magic 0xF30A, depth ≤ 5) or the classic block map.

- Directory blocks: hashed-index blocks are read as empty entries.

- Symbolic links, fast and slow, at most 4,096 bytes; directories at most 256 MiB; device numbers.

- Xattrs in the inode and one external block (magic 0xEA020000). Inodes flagged `INLINE_DATA` (0x10000000) or `EA_INODE` (0x200000) are refused.

- POSIX ACLs are converted from ext4's v1 compact form to the v2 xattr form: 8-byte entries, id `u32::MAX` for unnamed entries, at most 4,096 entries.

The EROFS reader:

- Magic 0xE0F5E1E2; incompat may hold only 0x1 (zero padding), 0x4 (chunked files) and 0x8 (device table).

- Layouts: flat plain (0), flat inline (2), chunk-based (4; chunk format bits 0x1f, indexes 0x20).

- Refuses compressed layouts, the long xattr-name prefix and the 48-bit layout.

The version: the image that the guest mounts under its overlay, which is the metadata image with the layers as its devices, or the only layer.
Its node numbers are the ones that the guest's kernel knows a file of the version by.

Overlay handles: an entry of `work/index/` is named by a file handle in hexadecimal digits, a 21-byte header with magic 0xfb and the file's
identifier. Supported fileid types are `INO32_GEN` 0x1 and `INO64_GEN` 0x81. An entry of another name is passed over, as is a whiteout (the
file has no name left).

The encode:

- **Limits, of the disk:** inodes met ≤ its inode count, each block mapped by one inode, each directory under one name; and for each of the
two streams, bytes of its files, holes included, ≤ its size. A disk past one of them is refused as damaged.

- **Limits, of the streams:** entries ≤ 4 Mi and data bytes ≤ 1 TiB, what the version adds included; path ≤ 4,096 bytes; name ≤ 255 bytes.

- **Sockets** are left out and counted (tar cannot state them).

- **Records** of the stream (attributes, times) go by the length each one states, never by lines: an ACL, a capability or a name may hold any
byte, a newline among them. A name that begins with `.wh.` is a file's name here: the stream states a whiteout as a device.

- **Every read** is bounds-checked against the image, in pieces of at most 1 MiB.

Child confinement, in order:

1. It opens the cut (the deltas' headers, which the host wrote, are read here), the version's images and its two output files. No byte of the
guest's or of an image is read yet.

2. Hard and soft limits: `RLIMIT_DATA` 1 GiB, `RLIMIT_NOFILE` 32, `RLIMIT_CORE` 0.

3. It enters the node's empty network namespace, then `setgroups([])`, `setresgid(g,g,g)` and `setresuid(u,u,u)`, where (u, g) is the passwd
entry of `agentrun-build`, an account of the product that owns nothing and that no other program of the host runs as.

4. `PR_SET_NO_NEW_PRIVS`, then `RLIMIT_NPROC` 0: nothing of the child outlives it.

5. Only then is a guest byte read.

A step that fails ends the child. The command line names the namespace and the account, or says `--unconfined`: a child told neither refuses to
start. Only a node of the simulated backend, which runs no guest, says `--unconfined`; any other refuses to start where the host has no
account `agentrun-build`.

The two tar streams go to the files it made; a one-line report goes to stdout and the reason for a failure to stderr. A non-zero exit fails the publication, whatever the reader made of the stream.
