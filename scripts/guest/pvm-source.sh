#!/usr/bin/env bash
# The pin of the PVM kernel, for the scripts that build one of it: a PVM host's kernel and its
# guests' come from the same commit, because the branch changes between commits how the host gives
# a guest its address range.

PVM_URL=https://github.com/virt-pvm/linux
PVM_BRANCH=pvm-612
# The branch moves; its head on the day of the pin (6.12.33), fetched by itself.
PVM_COMMIT=9a5f15e83e894eeb4f8e56dbb146d325d405e754
PVM_VERSION=6.12

# fetch_pvm_source DIR: DIR is a git work tree of the pinned commit. A tree that is one already is
# left as it is, so a second build fetches nothing.
fetch_pvm_source() {
    local at=$1
    if [ "$(git -C "$at" rev-parse --verify --quiet HEAD 2> /dev/null)" = "$PVM_COMMIT" ]; then
        return
    fi
    if [ ! -d "$at/.git" ]; then
        git init --quiet "$at"
        git -C "$at" remote add origin "$PVM_URL"
    fi
    git -C "$at" fetch --quiet --depth 1 origin "$PVM_COMMIT"
    git -C "$at" -c advice.detachedHead=false checkout --quiet --detach "$PVM_COMMIT"
}
