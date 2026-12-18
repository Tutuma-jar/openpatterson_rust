#!/bin/bash
# Verificación completa de T9R sobre HEAD (worktree T9R): cada prueba tN con SUS vectores.
W=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/worktrees/T9R
cd $W
O=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/t9r/verif; mkdir -p $O; : > $O/estado.txt
export CARGO_TARGET_DIR='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\target_revision'
export OPENPATTERSON_DISC='C:\Proyectos\OpenPatterson\MOH\Medal of Honor (USA).cue'
V='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh'
DISC="$OPENPATTERSON_DISC"
git rev-parse --short HEAD > $O/head.txt
cargo fmt --all -- --check > $O/fmt.log 2>&1; echo "fmt $?" >> $O/estado.txt
cargo clippy --workspace --all-targets -- -D warnings > $O/clippy.log 2>&1; echo "clippy $?" >> $O/estado.txt
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings > $O/clippy_wasm.log 2>&1; echo "clippy_wasm $?" >> $O/estado.txt
cargo test --release --workspace --exclude oraculo --no-fail-fast > $O/test.log 2>&1; echo "test $?" >> $O/estado.txt
cargo test --release -p oraculo --lib --bins --test grabaciones --no-fail-fast > $O/test_oraculo.log 2>&1; echo "test_oraculo $?" >> $O/estado.txt
for t in "t1_m13 vectores_t1" "t2_m02 vectores_t2" "t3_m01 vectores_t3" "t4_m04 vectores_t4" "t5_m03 vectores_t5" "t6_m05 vectores_t6" "t6_carga vectores_t6c" "t7_m06 vectores_t7" "t8_m07 vectores_t8" "t8_m07 vectores_t8e" "t9_level2p vectores_t9" "t9_jugador vectores_t9" "t9_partida vectores_t9" "t9_recogibles vectores_t9"; do
  set -- $t
  ORACULO_VECTORES="$V\\$2" cargo test --release -p oraculo --test $1 --no-fail-fast -- --nocapture > $O/test_$1_$2.log 2>&1; echo "test_$1_$2 $?" >> $O/estado.txt
done
cargo build --release -p replay > $O/build_replay.log 2>&1
/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/target_revision/release/replay.exe todas "$DISC" grabaciones > $O/todas.log 2>&1; echo "todas $?" >> $O/estado.txt
/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/target_revision/release/replay.exe oraculo "$DISC" > $O/oraculo.log 2>&1; echo "oraculo $?" >> $O/estado.txt
git status --short > $O/status.txt
echo fin >> $O/estado.txt
