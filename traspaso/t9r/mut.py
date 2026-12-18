# Mutaciones de T9R sobre d8fd4ee, en worktrees/T9R_mut. Una línea por mutación en mut/resumen.txt.
import os, subprocess, sys
W = r'C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\worktrees\T9R_mut'
BASE = 'd8fd4ee'
D = os.path.dirname(os.path.abspath(__file__))
V = r'C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh'
ENV = dict(os.environ,
           CARGO_TARGET_DIR=V + r'\target_revision_wt',
           ORACULO_VECTORES=V + r'\vectores_t9',
           OPENPATTERSON_DISC=r'C:\Proyectos\OpenPatterson\MOH\Medal of Honor (USA).cue')
J = 'crates/sim/src/jugador.rs'
R = 'crates/sim/src/recogible.rs'
P = 'crates/sim/src/proyectil.rs'
PA = 'crates/sim/src/partida.rs'
A = 'crates/sim/src/armas.rs'
T9 = ['cargo', 'test', '--release', '-p', 'oraculo', '--test', 't9_level2p', '--no-fail-fast']
WS = ['cargo', 'test', '--release', '--workspace', '--no-fail-fast']
M = [
 ('s01', 'A1 OnTouchHealth: tope de LEVEL (VIDA_MAX) en vez de vida_max',
  [(R, '.min(j.vida_max);', '.min(crate::armas::VIDA_MAX);')], [T9]),
 ('s02', 'A1 Player_Restart: al reaparecer el culatazo vuelve al de LEVEL',
  [(J, '        self.armas.culatazo = culatazo;\n        self.reaparecido = true;', '        let _ = culatazo;\n        self.reaparecido = true;')], [T9]),
 ('s03', 'A4 Player_Restart: al reaparecer no toma la altura del arma',
  [(J, '        self.reaparecido = true;\n', '')], [T9]),
 ('s04', 'A2 Player_Update: la altura de agachado de cada paso es la de LEVEL (80)',
  [(J, '        } else if self.agachado && !self.sobre {\n            self.altura = esc.altura_agachado;', '        } else if self.agachado && !self.sobre {\n            self.altura = ALTURA_AGACHADO;')], [T9]),
 ('s05', 'A4 Player_SelectWeapon: agachado también toma la altura del modelo',
  [(J, '            self.altura = if self.agachado {\n                esc.altura_agachado', '            self.altura = if false {\n                esc.altura_agachado')], [T9]),
 ('s06', 'A5 Player_Control: girando a falso solo en PESADA',
  [(J, '        if !matches!(m, modo::TIRO | modo::AUTOMATICA) {', '        if m == modo::PESADA {')], [T9]),
 ('s07', 'A6 Player_UpdateAim: profundidad ·20',
  [(P, '((i64::from(c) * i64::from(zoom) * 16) << 4)', '((i64::from(c) * i64::from(zoom) * 20) << 4)')], [T9]),
 ('s08', 'A6 Player_UpdateAim: cabeceo de la cámara +4',
  [(P, '-(200 * rsin(a)) / rcos(a) + 2;', '-(200 * rsin(a)) / rcos(a) + 4;')], [T9]),
 ('s09', 'A6 Player_UpdateAim: factor vertical 3/2',
  [(P, '- j.cruz[1]) * 8 / 5;', '- j.cruz[1]) * 3 / 2;')], [T9]),
 ('s10', 'A7 Player_Update: el modo con el arma nueva (después del cambio)',
  [(J, '        let modo = self.modo_con(esc, self.en_suelo && mandos.apuntar);\n        self.armas\n            .antes(&esc.armas, &mandos, self.en_suelo, &s, rand);',
        '        self.armas\n            .antes(&esc.armas, &mandos, self.en_suelo, &s, rand);\n        let modo = self.modo_con(esc, self.en_suelo && mandos.apuntar);')], [T9]),
 ('s11', 'A1 Player_Init: la salud empieza en la de LEVEL (vida_max sí 32)',
  [(J, '        self.vida = armas::VIDA_PARTIDA;', '        self.vida = armas::VIDA_MAX;')], [T9]),
 ('s12', 'Obj_ApproxDistXZ: resta min/4',
  [(PA, '.wrapping_sub(dx.min(dz) >> 1)', '.wrapping_sub(dx.min(dz) >> 2)')], [T9]),
 ('s13', 'Player_NextSlot: munición > 0',
  [(A, '.find(|&i| self.municion[i] != -1)', '.find(|&i| self.municion[i] > 0)')], [T9]),
 ('s14', 'Player_GetCtlMode: BAR apuntando a tiro a tiro',
  [(J, '(true, Some(SUBFUSIL | THOMPSON | BAR)) => modo::APUNTAR_AUTOMATICA,', '(true, Some(SUBFUSIL | THOMPSON)) => modo::APUNTAR_AUTOMATICA,\n            (true, Some(BAR)) => modo::APUNTAR_TIRO,')], [T9]),
 ('s15', 'Player_SetStanding: centro de pie −99',
  [(J, '        self.centro_limites = crate::objetos::CENTRO_DE_PIE as i16;\n        for k', '        self.centro_limites = crate::objetos::CENTRO_DE_PIE as i16 + 1;\n        for k')], [T9]),
 ('s16', 'A5 como el C: girando también en APUNTAR_TIRO/APUNTAR_AUTOMATICA (modos 0 y 1, Player_UpdateAim)',
  [(J, '        if !matches!(m, modo::TIRO | modo::AUTOMATICA) {', '        if !matches!(m, modo::TIRO | modo::AUTOMATICA | modo::APUNTAR_TIRO | modo::APUNTAR_AUTOMATICA) {')], [T9]),
]
solo = set(sys.argv[1:])
os.makedirs(os.path.join(D, 'mut'), exist_ok=True)
res = open(os.path.join(D, 'mut', 'resumen.txt'), 'a', encoding='utf-8')
for mid, desc, cambios, ordenes in M:
    if solo and mid not in solo:
        continue
    subprocess.run(['git', '-C', W, 'checkout', '-f', '--detach', BASE, '-q'], check=True)
    ok = True
    for f, a, b in cambios:
        p = os.path.join(W, f)
        s = open(p, encoding='utf-8', newline='').read()
        crlf = '\r\n' in s
        a2, b2 = (a.replace('\n', '\r\n'), b.replace('\n', '\r\n')) if crlf else (a, b)
        if s.count(a2) != 1:
            res.write(f"{mid} | NO APLICA {f} {s.count(a2)}\n"); ok = False; break
        open(p, 'w', encoding='utf-8', newline='').write(s.replace(a2, b2))
    if not ok:
        continue
    salida = []
    log = open(os.path.join(D, 'mut', mid + '.log'), 'w', encoding='utf-8')
    for o in ordenes:
        r = subprocess.run(o, cwd=W, env=ENV, capture_output=True, text=True, encoding='utf-8', errors='replace')
        log.write(' '.join(o) + '\n' + r.stdout + r.stderr + '\n')
        fallan = [l.split()[1] for l in r.stdout.splitlines() if l.startswith('test ') and l.rstrip().endswith('FAILED')]
        salida.append(f"{o[6] if len(o) > 6 else o[3]}: rc {r.returncode}, fallan {fallan}")
    res.write(f"{mid} | {desc} | {' ; '.join(salida)}\n"); res.flush()
    print(mid, salida, flush=True)
subprocess.run(['git', '-C', W, 'checkout', '-f', '--detach', BASE, '-q'], check=True)
