#!/bin/bash
# Builds what compare.sh runs, into bin/, and writes the official test vectors to vectors.bin.
#
# Needs x86-64 Linux with AVX2, rustup, a C compiler, curl, python3 and network access, and about
# 1 GB of disk. The first run also downloads Rust 1.100.1 and the crates of Cargo.lock.
# Without AVX-512 in the processor, the paths named avx512 run the libraries' AVX2 code.
set -euo pipefail
cd "$(dirname "$0")"
target=${CARGO_TARGET_DIR:-$PWD/target}
unset CARGO_TARGET_DIR
mkdir -p bin

# runner NAME PACKAGE [OPTION..]: builds PACKAGE for the processor in $cpu as bin/NAME
runner() {
  local name=$1 package=$2
  shift 2
  echo "bin/$name"
  RUSTFLAGS="-Ctarget-cpu=$cpu" cargo build --quiet --release --locked --target-dir "$target/$cpu" -p "$package" "$@"
  cp "$target/$cpu/release/$package" "bin/$name"
}

# The target of Agave's .cargo/config.toml. Faster code is what a library chooses at run time.
cpu=x86-64-v2
runner gen gen
runner mutant mutant
runner rustcrypto r-rustcrypto
runner libcrux r-libcrux
runner awslc r-awslc
runner anza-portable r-anza --features portable

# solana-ml-dsa asks the crate cpufeatures at run time. Our copy of that crate hides the bits of
# PQL_MASK, which are bits of register EBX of CPUID leaf 7: AVX2, AVX512F, AVX512BW, AVX512VL.
export PQL_MASK
PQL_MASK=$((1 << 5 | 1 << 16 | 1 << 30 | 1 << 31)) && runner anza-none r-anza
PQL_MASK=$((1 << 16 | 1 << 30 | 1 << 31)) && runner anza-avx2 r-anza
PQL_MASK=$((1 << 31)) && runner anza-avx512novl r-anza
PQL_MASK=0 && runner anza-avx512 r-anza

# What someone gets who builds for his own processor: the compiler may use all it has.
cpu=native
runner rustcrypto-native r-rustcrypto
runner anza-native r-anza

# fetch URL SHA256 FILE
fetch() {
  curl -fsSL "$1" -o "$3"
  echo "$2  $3" | sha256sum --check --quiet
}
mkdir -p "$target/vectors"
fetch https://raw.githubusercontent.com/mikekelly/rattle-mldsa/5e0d88b5c39bbae434aeb791908c11a0920e0ad0/testdata/acvp/ML-DSA-sigVer-FIPS204-internalProjection.json \
  4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a "$target/vectors/acvp.json"
fetch https://raw.githubusercontent.com/C2SP/wycheproof/cb2308fa39a7451e03405ef4796d62dc9924d82d/testvectors_v1/mldsa_44_verify_test.json \
  f70759c95146ff3057ae9708438f6e8d25ba822e3af11d2e87bb20d9a9c39d0e "$target/vectors/wycheproof.json"
python3 -I vectors.py "$target/vectors/acvp.json" "$target/vectors/wycheproof.json" vectors.bin

if [ -x ../work/mldsacli ]; then
  cp -f ../work/mldsacli bin/proved
elif [ ! -x bin/proved ]; then
  echo "../work/mldsacli isn't there (../build.sh makes it), so compare.sh will run without the proved program."
fi
