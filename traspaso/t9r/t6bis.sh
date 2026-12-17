#!/bin/bash
# t6_m05 con vectores_t6 en varios commits (worktree T9R_c).
W=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/worktrees/T9R_c
O=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/t9r/t6bis; mkdir -p $O
export CARGO_TARGET_DIR='C:\Users\Pablo\Documents\Proyectos\oraculo_moh\target_revision_tmp'
export OPENPATTERSON_DISC='C:\Users\Pablo\Documents\Proyectos\Medal of Honor (USA)\Medal of Honor (USA).cue'
cd $W
for c in "$@"; do
  git checkout -f --detach $c -q
  ORACULO_VECTORES='C:\Users\Pablo\Documents\Proyectos\oraculo_moh\vectores_t6' cargo test --release -p oraculo --test t6_m05 --no-fail-fast -- --nocapture > $O/$c.log 2>&1; echo "$c $?" >> $O/estado.txt
done
echo fin >> $O/estado.txt
