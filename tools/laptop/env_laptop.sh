# Source on the laptop (Git Bash) from the repo root: points at the copied toolchain, then the common env.
# LAPTOP_ROOT: the laptop folder holding tools/rust and the repo (C:\path\to\pcsa or C:/path/to/pcsa)
: "${LAPTOP_ROOT:?set LAPTOP_ROOT}"
export RUSTUP_HOME="$LAPTOP_ROOT\tools\rust\rustup"
export CARGO_HOME="$LAPTOP_ROOT\tools\rust\cargo"
export LLVM_MINGW="$(cygpath -u "$LAPTOP_ROOT")/tools/rust/llvm-mingw"
export PATH="$(cygpath -u "$LAPTOP_ROOT")/tools/rust/cargo/bin:$PATH"
source tools/build/env.sh
