#!/usr/bin/env bash
# Shared by the guest image scripts (sourced, never run): digests, pinned fetches, the static
# musl compiler of an architecture and the Linux headers it builds against.

die() {
    echo "${0##*/}: $*" >&2
    exit 1
}

sha256() {
    sha256sum "$1" | cut -d' ' -f1
}

# fetch_pinned <url> <sha256> <file>: the file at the URL, refused unless it hashes to the pin. A
# file already there with the pinned digest is kept.
fetch_pinned() {
    local url=$1 want=$2 file=$3
    if [ -f "$file" ] && [ "$(sha256 "$file")" = "$want" ]; then
        return 0
    fi
    mkdir -p "$(dirname "$file")"
    curl -fsSL --retry 3 -o "$file.part" "$url" || die "cannot fetch $url"
    local have
    have=$(sha256 "$file.part")
    if [ "$have" != "$want" ]; then
        rm -f "$file.part"
        die "$url hashes to $have, not to its pin $want"
    fi
    mv -f "$file.part" "$file"
}

# The musl release a cross compiler is built from, where the machine has no musl compiler for an
# architecture.
MUSL_VERSION=1.2.5
MUSL_SHA256=a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4

# musl_cc <arch> <work dir>: prints a static musl C compiler for the architecture. This machine's
# own `musl-gcc` for its architecture; otherwise musl built once into <work dir> with the GNU
# cross compiler `<arch>-linux-gnu-gcc`.
musl_cc() {
    local arch=$1 work=$2
    if [ "$arch" = "$(uname -m)" ]; then
        command -v musl-gcc >/dev/null || die "no musl-gcc (install musl-tools)"
        command -v musl-gcc
        return 0
    fi
    local cross=$arch-linux-gnu-gcc prefix=$work/musl-$arch
    command -v "$cross" >/dev/null || die "no cross compiler $cross"
    if [ ! -x "$prefix/bin/musl-gcc" ]; then
        local src=$work/musl-$MUSL_VERSION-$arch
        fetch_pinned "https://musl.libc.org/releases/musl-$MUSL_VERSION.tar.gz" "$MUSL_SHA256" \
            "$work/musl-$MUSL_VERSION.tar.gz" >&2
        rm -rf "$src"
        mkdir -p "$src"
        tar -xzf "$work/musl-$MUSL_VERSION.tar.gz" -C "$src" --strip-components=1
        (
            cd "$src"
            CC=$cross ./configure --target="$arch-linux-gnu" --prefix="$prefix" \
                --disable-shared --enable-wrapper=gcc >&2
            make -j"${JOBS:-$(nproc)}" >&2
            make install >&2
        ) || die "cannot build musl $MUSL_VERSION for $arch"
        rm -rf "$src"
    fi
    echo "$prefix/bin/musl-gcc"
}

# linux_headers <arch> <work dir>: prints a directory holding the distribution's Linux user-space
# headers of the architecture (linux/, asm/, asm-generic/), for a musl compiler, which has none.
linux_headers() {
    local arch=$1 work=$2 dir=$work/linux-headers-$1 base asm
    if [ "$arch" = "$(uname -m)" ]; then
        base=/usr/include
        asm=/usr/include/$arch-linux-gnu/asm
    else
        base=/usr/$arch-linux-gnu/include
        asm=$base/asm
    fi
    [ -d "$base/linux" ] && [ -d "$asm" ] && [ -d "$base/asm-generic" ] \
        || die "no Linux headers for $arch (install linux-libc-dev, or its cross package)"
    rm -rf "$dir"
    mkdir -p "$dir"
    ln -s "$base/linux" "$dir/linux"
    ln -s "$asm" "$dir/asm"
    ln -s "$base/asm-generic" "$dir/asm-generic"
    [ ! -d "$base/mtd" ] || ln -s "$base/mtd" "$dir/mtd"
    echo "$dir"
}

# is_static <elf>: whether the ELF has no INTERP header (readelf reads any architecture's ELF).
is_static() {
    local headers
    headers=$(readelf -lW "$1" 2>/dev/null) || return 1
    case "$headers" in
        *INTERP*) return 1 ;;
    esac
}
