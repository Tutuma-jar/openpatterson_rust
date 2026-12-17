#!/bin/bash
# Cada commit de T9, sano por sí solo: en worktrees/T9R_c.
W=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/worktrees/T9R_c
O=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/t9r/commits; mkdir -p $O
export CARGO_TARGET_DIR='C:\Users\Pablo\Documents\Proyectos\oraculo_moh\target_revision_tmp'
export OPENPATTERSON_DISC='C:\Users\Pablo\Documents\Proyectos\Medal of Honor (USA)\Medal of Honor (USA).cue'
V='C:\Users\Pablo\Documents\Proyectos\oraculo_moh'
DISC="$OPENPATTERSON_DISC"
cd $W
for c in "$@"; do
  git checkout -f --detach $c -q
  R=$O/$c; mkdir -p $R
  cargo fmt --all -- --check > $R/fmt.log 2>&1; echo "$c fmt $?" >> $O/estado.txt
  cargo clippy --workspace --all-targets -- -D warnings > $R/clippy.log 2>&1; echo "$c clippy $?" >> $O/estado.txt
  ORACULO_VECTORES="$V\\vectores_t7" cargo test --release --workspace --no-fail-fast > $R/test.log 2>&1; echo "$c test $?" >> $O/estado.txt
  ORACULO_VECTORES="$V\\vectores_t9" cargo test --release -p oraculo --test t9_level2p --no-fail-fast > $R/test_t9.log 2>&1; echo "$c test_t9 $?" >> $O/estado.txt
  cargo build --release -p replay > $R/build.log 2>&1
  /c/Users/Pablo/Documents/Proyectos/oraculo_moh/target_revision_tmp/release/replay.exe todas "$DISC" grabaciones > $R/todas.log 2>&1; echo "$c todas $?" >> $O/estado.txt
  /c/Users/Pablo/Documents/Proyectos/oraculo_moh/target_revision_tmp/release/replay.exe oraculo "$DISC" > $R/oraculo.log 2>&1; echo "$c oraculo $?" >> $O/estado.txt
  git status --short > $R/status.txt
done
echo fin >> $O/estado.txt
