# Recuento propio de T9R: todos los nombres de función de los .llamadas.txt de vectores_t9 y t9 (con y sin asm_).
import glob, os, sys, collections
fs = [l.strip() for l in open('t9r/sin_ejecutar.txt', encoding='utf-8')][1:]
files = glob.glob('vectores_t9/*/*.llamadas.txt') + glob.glob('t9/**/*.llamadas.txt', recursive=True)
tot = collections.Counter()
for p in files:
    vistos = set()
    for line in open(p, encoding='utf-8'):
        for t in line.partition(': ')[2].split():
            f, _, n = t.rpartition('=')
            tot[f] += int(n)
print(len(files), 'archivos,', len(tot), 'nombres distintos')
for k in fs:
    exactos = {f: n for f, n in tot.items() if f in (k, 'asm_' + k, 'asm_' + k + '_caso')}
    parecidos = {f: n for f, n in tot.items() if k.lower() in f.lower() and f not in exactos}
    print(k, sum(exactos.values()), exactos or '', parecidos or '')
