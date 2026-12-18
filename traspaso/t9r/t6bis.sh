#!/bin/bash
# t6_m05 con vectores_t6 en varios commits (worktree T9R_c).
W=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/worktrees/T9R_c
O=/c/Proyectos/OpenPatterson/openpatterson_auditoria/oraculo_moh/t9r/t6bis; mkdir -p $O
export CARGO_TARGET_DIR='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\target_revision_tmp'
export OPENPATTERSON_DISC='C:\Proyectos\OpenPatterson\MOH\Medal of Honor (USA).cue'
cd $W
for c in "$@"; do
  git checkout -f --detach $c -q
  ORACULO_VECTORES='C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\vectores_t6' cargo test --release -p oraculo --test t6_m05 --no-fail-fast -- --nocapture > $O/$c.log 2>&1; echo "$c $?" >> $O/estado.txt
done
echo fin >> $O/estado.txt
