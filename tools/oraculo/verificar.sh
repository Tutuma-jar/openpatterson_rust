#!/bin/bash
# La verificación completa de la revisión frente al nativo: fmt, clippy (también wasm32), las pruebas del espacio,
# cada prueba de tanda (`tools/oraculo/tests/tN_*.rs`) con SUS vectores, `replay todas` y `replay oraculo`.
#
# Con un solo `ORACULO_VECTORES` las pruebas de las otras tandas no encuentran sus datos y pasan sin comparar nada:
# por eso cada una corre aquí con su carpeta.
#
# Uso (desde cualquier sitio):
#   ORACULO_RAIZ=<oraculo_moh> OPENPATTERSON_DISC=<.cue> [CARGO_TARGET_DIR=…] [AUDITORIA=<revision>] \
#     tools/oraculo/verificar.sh [carpeta de registros]
#
# - `ORACULO_RAIZ`: la carpeta con `vectores_t1` … `vectores_t10`, `vectores_t6c`, `vectores_t8e`, `vectores_f11a` y
#   `f15/vectores_f15`.
# - `AUDITORIA` (opcional): la carpeta `revision` de la auditoría; con ella corre también
#   `herramientas/comprobar_funciones.py`.
# - `PERFIL` (opcional): el perfil de cargo de las pruebas y de `replay`; por defecto `pruebas` (`Cargo.toml`: release
#   sin LTO e incremental, que tras cambiar `sim` o `game` recompila en segundos y no en minutos).
#
# Deja un registro por orden en la carpeta (por defecto `verificacion/` bajo `CARGO_TARGET_DIR` o `target`) y, en
# `estado.txt`, una línea «orden código» por cada una. Sale con 0 solo si todas dan 0.
set -u
: "${ORACULO_RAIZ:?falta ORACULO_RAIZ (la carpeta oraculo_moh)}"
: "${OPENPATTERSON_DISC:?falta OPENPATTERSON_DISC (la imagen del disco)}"
R=$(cd "$(dirname "$0")/../.." && pwd)
cd "$R"
T=${CARGO_TARGET_DIR:-$R/target}
PERFIL=${PERFIL:-pruebas}
O=${1:-$T/verificacion}
mkdir -p "$O"
: > "$O/estado.txt"
mal=0
anotar() {
    echo "$1 $2" >> "$O/estado.txt"
    echo "$1 $2"
    [ "$2" = 0 ] || mal=1
}
vec() { echo "$ORACULO_RAIZ/$1"; }

echo "$(git log --oneline -1) ($(git status --short | wc -l) cambios)" > "$O/head.txt"
cargo fmt --all -- --check > "$O/fmt.log" 2>&1; anotar fmt $?
cargo clippy --workspace --all-targets -- -D warnings > "$O/clippy.log" 2>&1; anotar clippy $?
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings > "$O/clippy_wasm.log" 2>&1
anotar clippy_wasm32 $?
# El oráculo va aparte: sus pruebas de tanda corren abajo, cada una con sus vectores (con otros pasan sin comparar
# nada), y aquí solo lo que no los usa (la biblioteca, el programa y `grabaciones`).
cargo test --profile "$PERFIL" --workspace --exclude oraculo --no-fail-fast > "$O/test.log" 2>&1
anotar test_workspace $?
cargo test --profile "$PERFIL" -p oraculo --lib --bins --test grabaciones --no-fail-fast > "$O/test_oraculo.log" 2>&1
anotar test_oraculo $?
for t in "t1_m13 vectores_t1" "t2_m02 vectores_t2" "t3_m01 vectores_t3" "t4_m04 vectores_t4" \
    "t5_m03 vectores_t5" "t6_m05 vectores_t6" "t6_carga vectores_t6c" "t7_m06 vectores_t7" \
    "t8_m07 vectores_t8" "t8_m07 vectores_t8e" "t9_level2p vectores_t9" \
    "t9_jugador vectores_t9" "t9_recogibles vectores_t9" "t9_partida vectores_t9" \
    "t10_shell vectores_t10" "f11a_giro vectores_f11a" "f11b_cuerpo vectores_t9" \
    "f12_proyectiles vectores_t9" "f3_sonido vectores_t9" "f15_voces f15/vectores_f15"; do
    set -- $t
    n=${1}_${2##*/}
    if [ ! -d "$(vec "$2")" ]; then
        anotar "$n" falta
        continue
    fi
    ORACULO_VECTORES=$(vec "$2") cargo test --profile "$PERFIL" -p oraculo --test "$1" --no-fail-fast -- --nocapture \
        > "$O/$n.log" 2>&1
    anotar "$n" $?
done
cargo build --profile "$PERFIL" -p replay > "$O/build_replay.log" 2>&1; anotar build_replay $?
"$T/$PERFIL/replay" todas "$OPENPATTERSON_DISC" grabaciones > "$O/replay_todas.log" 2>&1; anotar replay_todas $?
"$T/$PERFIL/replay" oraculo "$OPENPATTERSON_DISC" > "$O/replay_oraculo.log" 2>&1; anotar replay_oraculo $?
if [ -n "${AUDITORIA:-}" ]; then
    python "$AUDITORIA/herramientas/comprobar_funciones.py" > "$O/comprobar_funciones.log" 2>&1
    grep -q "RESULTADO: OK" "$O/comprobar_funciones.log"; anotar comprobar_funciones $?
fi
git status --short > "$O/status.txt"
exit $mal
