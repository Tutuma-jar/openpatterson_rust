# Comprueba que cada «ruta:línea (nombre)» de equivalente_port de las filas T9 apunta a la definición de `nombre` en
# HEAD de openpatterson_rust; si no, dice dónde está.
import csv, re, os, sys
REPO = r'C:\Proyectos\OpenPatterson\openpatterson_auditoria\oraculo_moh\worktrees\T9R'
F = r'C:\Proyectos\OpenPatterson\openpatterson_auditoria\auditoria_openpatterson\revision\funciones.csv'
mal = 0
for x in csv.DictReader(open(F, encoding='utf-8')):
    if x['tanda'] != 'T9':
        continue
    for ruta, linea, nombre in re.findall(r'([\w/.-]+\.rs):(\d+) \(([\w:]+)\)', x['equivalente_port']):
        p = os.path.join(REPO, ruta)
        if not os.path.exists(p):
            print(x['funcion'], ruta, 'NO EXISTE'); mal += 1; continue
        L = open(p, encoding='utf-8').read().split('\n')
        corto = nombre.split('::')[-1]
        defn = re.compile(r'\b(fn|const|struct|enum|static|type|mod)\s+' + re.escape(corto) + r'\b')
        donde = [i + 1 for i, l in enumerate(L) if defn.search(l)]
        n = int(linea)
        if not (n <= len(L) and defn.search(L[n - 1])):
            print('%s: %s:%s (%s) -> %s' % (x['funcion'], ruta, linea, nombre, donde)); mal += 1
print('mal', mal)
