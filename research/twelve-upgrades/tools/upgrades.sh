# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# The ids of the twelve features, for the option --activate (one list with commas), and which of them each AI built
declare -A ID=(
  [0268]=5mT3JqdhEGvkwQWJo7ZhdDyBybq4tQ4paVuy88EQbXUG [0529]=AYZjUfsbjAnFmSAypngzFpYkHr6DbNU5WrJC6RXr6uDx
  [0565]=9zGxwrbGA4BUxBPYFiwHWqGLG1D5W48SrT9V5PRBqMtv [0582]=4nQLW3YLbGYpB4q5FHsG7q7HWin2JBJWkPcFdny8woc6
  [0596]=28mfE1G1NQXsPZCEFSUe2YdX35v3ZVSKvqZBKQfq7HFp [0648]=4HTm1B9tzg93rPyNdTBuaYXGE23zKuLQgaKKXbjYG3rf
  [0670]=GzNCNwQRTZdmHuhgfQ7PYFYX57Sd6Y2is1f5JeDDJTeZ [0683]=3CUTmmop2yyFh4EEib8VPtefzjxmaytx1ZBgG8cNHyYw
  [0684]=Dv7YVfbXb3FLm5s4nK2KgU1V39D5tCPU8QGLVfn1L599 [0685]=646WmqJeuJ8HTPyt7dZ6nVsYPGm2ZtF7gC6K9WWdFtMY
  [0688]=5wHPF2JdpG8rW9JLJmahXRDWs3sf1xu1ckotLMWnWEQ1 [0690]=D7AQ88Bo1vGMrnWubZUe66MGHPdfH6irbSSrcCDrxA8C)
ids_of(){ local n l=; case $1 in ai-0670) set -- 0670;; ai-loader) set -- 0648 0684 0685;; ai-runtime) set -- 0268 0582 0596 0683;; ai-last) set -- 0529 0565 0688 0690;;
  [0-9]*) ;; *) set -- 0268 0529 0565 0582 0596 0648 0670 0683 0684 0685 0688 0690;; esac; for n in "$@"; do l+=,${ID[$n]}; done; echo "${l#,}"; }
# all_on LOG IDS : did the program say that each of these features is active?
all_on(){ local k; for k in ${2//,/ }; do grep -a "active from the first block on" "$1" | grep -q "$k" || { echo "$1: $k was not on"; return 1; }; done; }
