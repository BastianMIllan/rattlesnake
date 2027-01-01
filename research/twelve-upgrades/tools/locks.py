# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# locks.py NEW OLD... : with an engine, cargo takes the crates of that engine in place of the published ones and writes the lock file NEW again. Stops if NEW has a published crate, by name,
# version and checksum, that is in none of the lock files OLD
import re, sys
new, *old = ({(m[1], m[2], m[3]) for m in re.finditer(r'name = "(.*)"\nversion = "(.*)"\nsource = .*\nchecksum = "(.*)"', open(f).read())} for f in sys.argv[1:])
more = new - set().union(*old)
if more: sys.exit('STOP: cargo chose published crates that are in none of our lock files: %s' % sorted(x[:2] for x in more))
