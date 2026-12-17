#!/usr/bin/env bash
# A build step of the Python image: the image's CPython rebuilt in place with --with-pydebug and the
# headers that sqlite3, dbm.gnu, dbm.ndbm, _uuid and zoneinfo need, and the test data files (copied
# to /tmp/python-test-data by the image's layer) installed into Lib/test/data, so no site outside the
# guest decides a test.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: python-modules.sh (a build step of the Python image; no arguments)" >&2
  exit 2
}
(($# == 0)) || usage

DATA=/tmp/python-test-data
trees=(/root/cpython-*/)
((${#trees[@]} == 1)) && [[ -d ${trees[0]} ]] || {
  echo "python-modules: want exactly one /root/cpython-*/ tree, found: ${trees[*]}" >&2
  exit 1
}
cd "${trees[0]}"

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends g++ libgdbm-compat-dev libgdbm-dev libsqlite3-dev tzdata unzip \
  uuid-dev zip
rm -rf /var/lib/apt/lists/*

make distclean > /dev/null 2>&1 || true
./configure --with-pydebug
make -s -j"$(nproc)"
./python -c 'import sqlite3, dbm.gnu, dbm.ndbm, _uuid, zoneinfo; zoneinfo.ZoneInfo("America/New_York")'

files=("$DATA"/*)
[[ -e ${files[0]} ]] || { echo "python-modules: $DATA holds no test data" >&2; exit 1; }
install -m 0644 "${files[@]}" Lib/test/data/
echo "python-modules: $(./python -c 'import sys; print(sys.version.split()[0])') with its modules; ${#files[@]} test data files"
