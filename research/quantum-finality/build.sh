#!/bin/bash
# Fetches Rattle and rattle-mldsa, applies the patch of ../quantum-signatures, checks every proof in
# proof/, and runs the tests on the program that was proved. That program is then work/pqfinal.
#
#     RATTLE_COMPILER=/path/to/rattle/rattle/build/rattle ./build.sh
#
# with a compiler that is already built: about 9 minutes with 6 jobs, 11 GB of free memory, 9 GB of
# disk.
#
#     ./build.sh
#
# builds the compiler too, because Rattle publishes no binaries. Its README gives four to six hours
# on 12 cores with 32 GiB of memory for that.
#
# Needs x86-64 Linux with AVX2, network access, git, python3, gcc, and Bazelisk installed as `bazel`;
# for the compiler also rustup. JOBS (6) and MEMORY (4500, in MB) limit how much Bazel runs at the
# same time. Everything is written to work/, except what Bazel downloads (~/.cache) and its links
# proof/bazel-*. The last part, tests/mistakes.py, changes files in proof/ and puts each one back.
set -euo pipefail
[ -z "${RATTLE_COMPILER:-}" ] || RATTLE_COMPILER=$(realpath "$RATTLE_COMPILER")
cd "$(dirname "$0")"
here=$PWD

# checkout URL COMMIT FOLDER
checkout() {
  [ -d "$3/.git" ] || git init -q "$3"
  if [ "$(git -C "$3" rev-parse -q --verify HEAD)" != "$2" ]; then
    git -C "$3" fetch -q --depth 1 "$1" "$2"
    git -C "$3" checkout -q --detach "$2"
  fi
}
mkdir -p work
checkout https://github.com/anthropics/rattle 3237c1496bb7566637d2bacf51c67d8c984d4e56 work/rattle
checkout https://github.com/mikekelly/rattle-mldsa 5e0d88b5c39bbae434aeb791908c11a0920e0ad0 work/rattle-mldsa
git -C work/rattle-mldsa reset -q --hard
git -C work/rattle-mldsa clean -q -d --force
git -C work/rattle-mldsa apply --whitespace=error-all "$here/../quantum-signatures/ml-dsa-44.patch"

# Rattle's build is reproducible, so its compiler has a known hash. Bazel finds it by path.
compiler=work/rattle/rattle/build/rattle
if [ -n "${RATTLE_COMPILER:-}" ]; then
  mkdir -p "$(dirname "$compiler")"
  cp -f "$RATTLE_COMPILER" "$compiler"
elif [ ! -x "$compiler" ]; then
  (cd work/rattle/antt && rustup target add x86_64-unknown-linux-musl)
  (cd work/rattle/rattle && ./bootstrap.sh)
fi
echo "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0  $compiler" | sha256sum --check

# The six votes of the examples, made again from their seeds.
mkdir -p work/votes
python3 -I tests/make_votes.py work/rattle-mldsa work/votes work/votes
cmp work/votes/Signatures.antt proof/example/proofs/Signatures.antt
cmp work/votes/example-one.bin tests/example-one.bin
cmp work/votes/example-two.bin tests/example-two.bin
echo "the six test votes: the same as in proof/example and tests"

# Bazel with its output in work/ and the limits from above: work/bazel.sh COMMAND ...
cat > work/bazel.sh <<END
#!/bin/bash
command=\$1; shift
exec bazel --output_base="$here/work/bazel" --host_jvm_args=-Xmx1500m "\$command" --jobs="${JOBS:-6}" \\
  --local_resources=memory="${MEMORY:-4500}" --curses=no --color=no --noshow_progress "\$@"
END
chmod +x work/bazel.sh
b="$here/work/bazel.sh"
cd proof
trap 'cd "$here/proof" && bazel --output_base="$here/work/bazel" --host_jvm_args=-Xmx1500m shutdown' EXIT
targets="//rule //one_chain //client //two_runs //pair //cli:pqfinal //example"
echo "checking the proofs; Bazel's messages go to work/build.log"
start=$SECONDS
if ! "$b" build $targets > "$here/work/build.log" 2>&1; then
  grep -v '^note: ' "$here/work/build.log" | tail -n 40
  exit 1
fi
grep -E '^INFO: (Build|[0-9]+ processes)' "$here/work/build.log"
echo "the proofs check ($((SECONDS - start)) s)"

# Every axiom that a crate lists would be an option --axiom of each proving step.
"$b" aquery --include_param_files --output=text \
  "mnemonic(\"Rattle(Verdict|Theorem|Contracts|Typing)\", deps(${targets// / + }))" \
  > "$here/work/steps.txt" 2>> "$here/work/build.log"
steps=$(grep -c '^action ' "$here/work/steps.txt")
axioms=$(grep -c -- '--axiom' "$here/work/steps.txt" || true)
echo "proving steps: $steps, with an axiom: $axioms"
[ "$axioms" = 0 ]

install -m 755 bazel-bin/cli/pqfinal.verdict "$here/work/pqfinal"
install -m 755 bazel-bin/pair/pair.verdict "$here/work/pair"
cd "$here"
sha256sum work/pqfinal work/pair
work/pair
echo "pair: exit status 0"
for client in one two; do
  echo "the example's client $client:"
  work/pqfinal < "tests/example-$client.bin"
done
python3 -I tests/check.py work/pqfinal

echo "planted mistakes, one at a time"
start=$SECONDS
BAZEL="$b" python3 -I tests/mistakes.py
echo "($((SECONDS - start)) s)"
