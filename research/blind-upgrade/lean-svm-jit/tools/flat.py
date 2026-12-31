# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# flat.py WINDOW OUT : the transactions of a made window, block by block, for `oneby`
import struct,sys
from window import blocks
B=blocks(sys.argv[1])
open(sys.argv[2],'wb').write(struct.pack('<I',len(B))+b''.join(struct.pack('<QI',slot,len(t))+b''.join(struct.pack('<I',len(x))+x for x in t) for slot,t in B))
