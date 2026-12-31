#!/bin/sh
# Stands for `qemu-img check -f qcow2 --output=json IMAGE` in tests: what it does is in the
# image's name.
case "$*" in
  "check -f qcow2 --output=json "*broken*)
    echo '{"corruptions": 3}'
    echo "3 errors were found on the image." >&2
    exit 2
    ;;
  "check -f qcow2 --output=json "*loud*) exec cat /dev/zero ;;
  "check -f qcow2 --output=json "*slow*) exec sleep 60 ;;
  "check -f qcow2 --output=json "*) echo '{"check-errors": 0}' ;;
  *) echo "unexpected: $*"; exit 64 ;;
esac
