#!/bin/bash
# Cada commit de T9, sano por sí solo: en worktrees/T9R_c.
W=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/worktrees/T9R_c
O=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/t9r/commits; mkdir -p $O
export CARGO_TARGET_DIR='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\target_revision_tmp'
export OPENPATTERSON_DISC='C:\Proyectos\OpenPatterson\MOH\Medal of Honor (USA).cue'
V='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh'
DISC="$OPENPATTERSON_DISC"
# El perfil de `pruebas` (sin LTO, incremental) por variables, porque los commits antiguos no lo tienen en Cargo.toml.
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_INCREMENTAL=true
cd $W
for c in "$@"; do
  git checkout -f --detach $c -q
  R=$O/$c; mkdir -p $R
  cargo fmt --all -- --check > $R/fmt.log 2>&1; echo "$c fmt $?" >> $O/estado.txt
  cargo clippy --workspace --all-targets -- -D warnings > $R/clippy.log 2>&1; echo "$c clippy $?" >> $O/estado.txt
  cargo test --release --workspace --exclude oraculo --no-fail-fast > $R/test.log 2>&1; echo "$c test $?" >> $O/estado.txt
  cargo test --release -p oraculo --lib --bins --test grabaciones --no-fail-fast > $R/test_oraculo.log 2>&1; echo "$c test_oraculo $?" >> $O/estado.txt
  ORACULO_VECTORES="$V\\vectores_t7" cargo test --release -p oraculo --test t7_m06 --no-fail-fast > $R/test_t7.log 2>&1; echo "$c test_t7 $?" >> $O/estado.txt
  ORACULO_VECTORES="$V\\vectores_t9" cargo test --release -p oraculo --test t9_level2p --no-fail-fast > $R/test_t9.log 2>&1; echo "$c test_t9 $?" >> $O/estado.txt
  cargo build --release -p replay > $R/build.log 2>&1
  /c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/target_revision_tmp/release/replay.exe todas "$DISC" grabaciones > $R/todas.log 2>&1; echo "$c todas $?" >> $O/estado.txt
  /c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/target_revision_tmp/release/replay.exe oraculo "$DISC" > $R/oraculo.log 2>&1; echo "$c oraculo $?" >> $O/estado.txt
  git status --short > $R/status.txt
done
echo fin >> $O/estado.txt
