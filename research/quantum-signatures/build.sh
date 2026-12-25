#!/bin/bash
# Fetches Rattle and rattle-mldsa, applies ml-dsa-44.patch, checks the proofs, and runs the test
# vectors on the program that was proved. That program is then work/mldsacli.
#
#     RATTLE_COMPILER=/path/to/rattle/rattle/build/rattle ./build.sh
#
# with a compiler that is already built: about 6 minutes with 6 jobs, 10 GB of free memory, 9 GB of
# disk.
#
#     ./build.sh
#
# builds the compiler too, because Rattle publishes no binaries. Its README gives four to six hours
# on 12 cores with 32 GiB of memory for that.
#
# Needs x86-64 Linux with AVX2, network access, git, curl, python3, gcc, and Bazelisk installed as
# `bazel`; for the compiler also rustup. JOBS (6) and MEMORY (4500, in MB) limit how much Bazel runs
# at the same time. Everything is written to work/, except what Bazel downloads (~/.cache).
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

cd work/rattle-mldsa
git reset -q --hard && git clean -q -d --force
git apply --whitespace=error-all ../../ml-dsa-44.patch
vectors=testdata/wycheproof/mldsa_44_verify_test.json
curl -fsSL -o "$vectors" https://raw.githubusercontent.com/C2SP/wycheproof/cb2308fa39a7451e03405ef4796d62dc9924d82d/testvectors_v1/mldsa_44_verify_test.json
echo "f70759c95146ff3057ae9708438f6e8d25ba822e3af11d2e87bb20d9a9c39d0e  $vectors" | sha256sum --check
cd "$here"

# Rattle's build is reproducible, so its compiler has a known hash. rattle-mldsa finds it by path.
compiler=work/rattle/rattle/build/rattle
if [ -n "${RATTLE_COMPILER:-}" ]; then
  mkdir -p "$(dirname "$compiler")"
  cp -f "$RATTLE_COMPILER" "$compiler"
elif [ ! -x "$compiler" ]; then
  (cd work/rattle/antt && rustup target add x86_64-unknown-linux-musl)
  (cd work/rattle/rattle && ./bootstrap.sh)
fi
echo "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0  $compiler" | sha256sum --check

cd work/rattle-mldsa
b() { bazel --output_base="$here/work/bazel" --host_jvm_args=-Xmx1500m "$@"; }
trap 'b shutdown' EXIT
echo "checking the proofs; Bazel's messages go to work/build.log"
start=$SECONDS
if ! b build --jobs="${JOBS:-6}" --local_resources=memory="${MEMORY:-4500}" --curses=no --color=no \
  --noshow_progress //fips204 //mldsa //cli:mldsacli > "$here/work/build.log" 2>&1; then
  grep -v '^note: ' "$here/work/build.log" | tail -n 40
  exit 1
fi
grep -E '^INFO: (Build|[0-9]+ processes)' "$here/work/build.log"
echo "the proofs check ($((SECONDS - start)) s)"

# Every axiom that a crate lists would be an option --axiom of each proving step.
b aquery --include_param_files --output=text \
  'mnemonic("Rattle(Verdict|Theorem|Contracts|Typing)", deps(//cli:mldsacli))' \
  > "$here/work/steps.txt" 2>> "$here/work/build.log"
steps=$(grep -c '^action ' "$here/work/steps.txt")
axioms=$(grep -c -- '--axiom' "$here/work/steps.txt" || true)
echo "proving steps: $steps, with an axiom: $axioms"
[ "$axioms" = 0 ]

cp -f bazel-bin/cli/mldsacli "$here/work/mldsacli"
(cd "$here" && sha256sum work/mldsacli)
python3 -I tests/vectors.py "$here/work/mldsacli"
