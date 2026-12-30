"""Reads what `lake build Reader.Check` printed: every theorem of the list must be there and may use only the three usual axioms."""
import re, sys
want = ["parse_iff", "parse_total", "one_meaning", "parse_encode", "device_eq_spec", "reader_correct", "accepted_iff", "accepted_text", "dec_value", "dec_inj"]
allowed = {"propext", "Classical.choice", "Quot.sound"}
t = open(sys.argv[1]).read(); bad = 0
if re.search(r"sorry|sorryAx", t): sys.exit("a proof is missing: sorry")
flat = re.sub(r"\s+", " ", t)
for n in want:
    m = re.search(r"'Reader\.%s' (does not depend on any axioms|depends on axioms: \[([^\]]*)\])" % n, flat)
    ax = set(x.strip() for x in (m[2] or "").split(",")) - {""} if m else None
    ok = m is not None and ax <= allowed; bad += not ok
    print("  %-16s %s" % (n, "NOT FOUND" if m is None else ("ok, axioms: " + (", ".join(sorted(ax)) or "none")) if ok else "FORBIDDEN AXIOM " + str(ax)))
sys.exit(bad != 0)
