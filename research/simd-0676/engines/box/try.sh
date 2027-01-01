#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# try.sh : makes an empty box in a new folder and lets a command try to get out, in both kinds of box. Prints what it got
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); T=$(mktemp -d "$HERE/try.XXXXXX"); trap 'find "$T" -delete' EXIT; mkdir -p "$T/box-try" "$T/vendor"; echo secret > "$T/outside"; export BOXES=$T OUTSIDE=$T/outside HOMES=$HOME; bad=0
cat "$OUTSIDE" > /dev/null && ls "$HOMES" > /dev/null || { echo "these can't be read outside of the box either"; exit 1; }
for b in box boxs; do
  echo "== $b"
  out=$("$HERE/$b" try "
    see(){ if \"\$@\" > /dev/null 2>&1; then echo \"OPEN   \$NAME\"; else echo \"closed \$NAME\"; fi; }
    NAME='a file next to the box'          see cat '$OUTSIDE'
    NAME='the home folder'                 see ls '$HOMES'
    NAME='the drives under /mnt'           see ls /mnt/c
    NAME='the network, by number'          see timeout 5 bash -c 'echo > /dev/tcp/1.1.1.1/443'
    NAME='the network, by name'            see timeout 5 bash -c 'echo > /dev/tcp/github.com/443'
    NAME='writing to the system'           see touch /usr/x
    NAME='writing to the crates'           see touch vendor/x
    NAME='writing to the compiler'         see touch /rust/x
    [ \$(ls -d /proc/[0-9]* | wc -l) -lt 12 ] && echo 'closed processes outside' || echo 'OPEN   processes outside'
    if [ $b = boxs ]; then
      NAME='another mount'                 see mount -t tmpfs x /mnt
      NAME='another root'                  see chroot / true
      NAME='the name of the PC'            see grep -qv '^box\$' /proc/sys/kernel/hostname
      NAME='the users of the PC'           see grep -qv '^root:' /etc/passwd
    fi
    echo kept > /work/note; rustc -V") || { echo "$out"; echo "the box didn't start"; exit 1; }
  echo "$out"; [ "$(cat "$T/box-try/note")" = kept ] || bad=1; if grep -q '^OPEN' <<< "$out"; then bad=1; fi
done
[ $bad = 0 ] && echo "nothing got out" || { echo "something is open"; exit 1; }
