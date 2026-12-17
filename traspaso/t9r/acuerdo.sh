#!/bin/bash
# partida_dos_jugadores de HEAD sobre cada corrida dig sin su acuerdo.txt: dónde y en qué campo diverge de verdad.
W=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/worktrees/T9R
cd $W
export CARGO_TARGET_DIR='C:\Users\Pablo\Documents\Proyectos\oraculo_moh\target_revision'
export OPENPATTERSON_DISC='C:\Users\Pablo\Documents\Proyectos\Medal of Honor (USA)\Medal of Honor (USA).cue'
O=/c/Users/Pablo/Documents/Proyectos/oraculo_moh/t9r/acuerdo
for i in 1 2 3 4 5 6; do
  ORACULO_VECTORES="C:\\Users\\Pablo\\Documents\\Proyectos\\oraculo_moh\\t9r\\acuerdo\\v$i" cargo test --release -p oraculo --test t9_level2p -- partida_dos_jugadores --nocapture > $O/v$i.log 2>&1
  echo "dig_12_$i $? $(grep -m1 'paso .* jugador' $O/v$i.log)" >> $O/resumen.txt
done
echo fin >> $O/resumen.txt
