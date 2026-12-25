"""Writes the official vectors for ML-DSA-44's verification as cases (common/src/case.rs).

    python3 -I vectors.py ACVP.json WYCHEPROOF.json OUT

ACVP: ML-DSA-sigVer-FIPS204's groups with the external interface and pure ML-DSA, 15 cases. The
others test the internal interface and HashML-DSA. Wycheproof: all 180 cases."""

import json
import struct
import sys


def case(family, expected, key, context, message, signature):
    fields = [bytes.fromhex(x) for x in (key, context, message, signature)]
    return struct.pack("<HBB4I", family, expected, 0, *map(len, fields)) + b"".join(fields)


acvp, wycheproof, out = sys.argv[1:]
cases = []
for group in json.load(open(acvp))["testGroups"]:
    if (group["parameterSet"], group["signatureInterface"], group["preHash"]) == ("ML-DSA-44", "external", "pure"):
        for t in group["tests"]:
            cases.append(case(1, int(t["testPassed"]), t["pk"], t["context"], t["message"], t["signature"]))
nist = len(cases)
for group in json.load(open(wycheproof))["testGroups"]:
    for t in group["tests"]:
        cases.append(case(2, int(t["result"] == "valid"), group["publicKey"], t.get("ctx", ""), t["msg"], t["sig"]))
open(out, "wb").write(b"".join(cases))
print(f"{out}: {nist} cases of ACVP, {len(cases) - nist} of Wycheproof")
