#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# Do the tests notice a mistake? Puts one mistake at a time into a copy of the engine and runs the tests of the texts and of the activation there.
#
#     ./mistakes.sh EMPTY_FOLDER     (below the folder that has the vendored crates in its .cargo/config.toml)
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
to=$1
test ! -e "$to" || exit 1
mkdir -p "$to/replay" "$to/loader-tests"
cp -r "$here/../rattlesnake" "$to/"
cp -r "$here/../replay/src" "$to/replay/"
cp -r "$here"/{Cargo.toml,Cargo.lock,src,programs,tests} "$to/loader-tests/"
# that one compares with the engine before the change and takes minutes
rm "$to/loader-tests/tests/ways.rs"
cd "$to/loader-tests" || exit 1
F=$to/rattlesnake/patch/solana-bpf-loader-program/src/lib.rs
G=$here/../rattlesnake/patch/solana-bpf-loader-program/src/lib.rs
try() {
    cp "$G" "$F"
    python3 - "$1" "$F" <<'PY'
import sys
name,p=sys.argv[1:]
s=open(p).read()
def sub(a,b):
    global s
    assert s.count(a)==1,(name,s.count(a),a)
    s=s.replace(a,b)
if name=="none": pass
elif name=="0648-limit-4096":
    sub("if !unbound_instruction_data\n        && WRITE_INSTRUCTION_HEADER_LEN.saturating_add(bytes.len())\n            > solana_packet::PACKET_DATA_SIZE","if WRITE_INSTRUCTION_HEADER_LEN.saturating_add(bytes.len()) > if unbound_instruction_data { 4096 } else { solana_packet::PACKET_DATA_SIZE }")
elif name=="0648-limit-10240":
    sub("if !unbound_instruction_data\n        && WRITE_INSTRUCTION_HEADER_LEN.saturating_add(bytes.len())\n            > solana_packet::PACKET_DATA_SIZE","if WRITE_INSTRUCTION_HEADER_LEN.saturating_add(bytes.len()) > if unbound_instruction_data { 10240 } else { solana_packet::PACKET_DATA_SIZE }")
elif name=="0648-always-on":
    sub("if !unbound_instruction_data\n","if false && !unbound_instruction_data\n")
elif name=="0648-allocates":
    sub("    #[derive(SchemaRead)]\n    struct WriteInstruction<'a> {","    let says = instruction_data.get(8..16).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap()));\n    std::hint::black_box(Vec::<u8>::with_capacity(says.min(4 << 20) as usize));\n    #[derive(SchemaRead)]\n    struct WriteInstruction<'a> {")
elif name=="0684-minimum-without-1":
    sub("let required_lamports = 1.max(rent.minimum_balance(programdata_len));","let required_lamports = rent.minimum_balance(programdata_len);")
elif name=="0684-payer-always-there":
    sub("(top_up_lamports > 0).then_some((&payer_key, top_up_lamports))","Some((&payer_key, top_up_lamports))")
elif name=="0684-full-rent":
    sub("required_lamports.saturating_sub(programdata_lamports)","if programdata_lamports >= required_lamports { 0 } else { required_lamports }")
elif name=="0684-one-lamport-off":
    sub("required_lamports.saturating_sub(programdata_lamports)","required_lamports.saturating_sub(programdata_lamports.saturating_sub(1))")
elif name=="0684-only-if-prefunded":
    sub("                .loader_v3_allow_prefunded_programdata\n","                .loader_v3_allow_prefunded_programdata\n                && instruction_context.try_borrow_instruction_account(1)?.get_lamports() > 0\n")
elif name=="0685-behind-the-account-checks":
    sub("            if invoke_context\n                .get_feature_set()\n                .loader_v3_remove_extend_program\n            {","            if invoke_context\n                .get_feature_set()\n                .loader_v3_remove_extend_program\n                && { instruction_context.check_number_of_instruction_accounts(2)?; true }\n            {")
elif name=="0685-with-a-log":
    sub("                .loader_v3_remove_extend_program\n            {\n","                .loader_v3_remove_extend_program\n            {\n                ic_logger_msg!(invoke_context.get_log_collector(), \"ExtendProgram is gone\");\n")
elif name=="0685-other-error":
    sub("                return Err(InstructionError::InvalidInstructionData);\n            }\n\n            common_extend","                return Err(InstructionError::UnsupportedProgramId);\n            }\n\n            common_extend")
else: raise SystemExit("unknown "+name)
open(p,'w').write(s)
PY
    [ $? = 0 ] || { echo "$1: not made"; return; }
    cargo test --offline -j ${JOBS:-6} --no-fail-fast > "$to/$1.txt" 2>&1
    echo "$1: passed $(grep -a -c '^test .* ok$' $to/$1.txt), failed: $(grep -a '^test .*FAILED$' $to/$1.txt | sed 's/^test \(.*\) \.\.\. FAILED/\1/' | sort -u | tr '\n' ' ') $(grep -a -m1 '^error\[' $to/$1.txt)"
}
for m in none 0648-limit-4096 0648-limit-10240 0648-always-on 0648-allocates 0684-minimum-without-1 0684-payer-always-there 0684-full-rent \
    0684-one-lamport-off 0684-only-if-prefunded 0685-behind-the-account-checks 0685-with-a-log 0685-other-error; do
    try $m
done
