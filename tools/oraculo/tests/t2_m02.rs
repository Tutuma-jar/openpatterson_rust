//! Tanda T2 (M02): colisión con el escenario (`collide.c`, `floor.c`, `walls.c`), choques entre objetos
//! (`obj_collide.c`), marcas (`decal.c`) y proyectiles (`projectile.c`) del port frente a los vectores del
//! nativo del decomp (`tools/nativo --vectores`), una prueba por función.
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t2`, una
//! subcarpeta por nivel con los `<función>.txt`; su `LEEME.md` dice cómo se hacen). Sin la variable, o sin la
//! función en ninguna corrida, la prueba se salta con un aviso. Casi todas cargan además el nivel de cada corrida
//! del disco (`OPENPATTERSON_DISC`), para tener sus zonas: los punteros de los vectores a los triángulos, los
//! índices o las zonas se traducen a la zona del port con las direcciones que deja `Zone_Register` en la misma
//! corrida.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::escenario::{Escenario, Zona};
use sim::fijo::{Fx, Vec3Fx};

// ---------------------------------------------------------------------------------------------------------
// Vectores y nivel de cada corrida.

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`), por nombre de la carpeta (el nivel).
fn vectores(nombre: &str) -> Vec<(String, Vectores)> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        for sub in [d.join("vectores"), d.clone()] {
            if sub.join(format!("{nombre}.txt")).is_file() {
                let v = Vectores::de_carpeta(&sub, nombre).unwrap();
                out.push((d.file_name().unwrap().to_string_lossy().into_owned(), v));
                break;
            }
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

/// El disco, si está.
fn disco() -> Option<disc::Disc<std::io::BufReader<std::fs::File>>> {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    Some(d)
}

/// Una zona en la RAM del nativo (`Zone` en `g_Zones[slot]`): sus direcciones y su cabecera.
#[derive(Debug, Clone, Default)]
struct DirZona {
    zona: u32,
    nodes: u32,
    indices: u32,
    verts: u32,
    normals: u32,
    tris: u32,
    /// `x0`, `z0`, `x1`, `z1`, `numNodes`, `numIndices`, `numTris`, `numVerts` y `numNormals`.
    cabecera: BTreeMap<String, i64>,
}

/// Los campos de la cabecera de `Zone` que pone `Zone_Init`.
const CABECERA: [&str; 9] = [
    "x0",
    "z0",
    "x1",
    "z1",
    "numNodes",
    "numIndices",
    "numTris",
    "numVerts",
    "numNormals",
];

/// La cabecera de una zona del port, con los nombres de `Zone`.
fn cabecera(z: &Zona) -> BTreeMap<String, i64> {
    let v = [
        i64::from(z.x0),
        i64::from(z.z0),
        i64::from(z.x1),
        i64::from(z.z1),
        z.nodos.len() as i64,
        z.indices.len() as i64,
        z.tris.len() as i64,
        z.vertices.len() as i64,
        z.normales.len() as i64,
    ];
    CABECERA.iter().map(|c| c.to_string()).zip(v).collect()
}

/// El escenario del port de un nivel, con las zonas que tiene cargadas el nativo (en el orden de sus
/// `g_Zones`), y las direcciones de esas zonas en el nativo.
///
/// Divergencia «Se dibuja el nivel entero»: el port mira todas las zonas del nivel y el original solo las de
/// los compartimentos cargados (`Zones_Collect`). Para comparar las consultas con el mismo estado, el
/// escenario de las pruebas lleva solo las zonas que el nativo registró (`Zone_Register`), cada una buscada
/// entre las del port por su cabecera.
struct Nivel {
    esc: Escenario,
    dirs: Vec<DirZona>,
    /// La zona del port (en el escenario completo) de cada `g_Zones[slot]`.
    mapa: Vec<usize>,
    /// El escenario de la carga (paso 0): las mismas zonas, aún sin registrar (a cero). Las consultas del
    /// paso 0 (los recogibles que se posan en `Pickup_Create`) corren antes de `Zone_Register`: en las 22
    /// corridas, sus 120 `Floor_ZoneAt` dan NULL aunque el punto caiga en el rectángulo que se registra luego.
    carga: Escenario,
}

/// Las zonas que registra `Zone_Register` en la corrida: direcciones (de los `mem g.g_Zones[i].*` y
/// `g_pCollZone`) y cabecera, por `slot`.
fn dirs_zonas(corrida: &str) -> Vec<DirZona> {
    let Some((_, v)) = vectores("Zone_Register")
        .into_iter()
        .find(|(c, _)| c == corrida)
    else {
        panic!("{corrida}: faltan los vectores de Zone_Register (las direcciones de las zonas)");
    };
    let mut out: BTreeMap<usize, DirZona> = BTreeMap::new();
    for l in &v.llamadas {
        let slot = arg(l, "slot") as usize;
        let d = out.entry(slot).or_default();
        for c in CABECERA {
            d.cabecera.insert(c.to_string(), 0);
        }
        for m in &l.mem {
            if m.nombre.starts_with("g_pCollZone") {
                d.zona = m.despues.numero().unwrap_or(0) as u32;
                continue;
            }
            let Some(campo) = m
                .nombre
                .strip_prefix(&format!("g.g_Zones[{slot}]."))
                .map(|c| c.split_whitespace().next().unwrap_or(c))
            else {
                continue;
            };
            match ram(&m.despues) {
                Some(r) => match campo {
                    "nodes" => d.nodes = r,
                    "indices" => d.indices = r,
                    "verts" => d.verts = r,
                    "normals" => d.normals = r,
                    "tris" => d.tris = r,
                    _ => {}
                },
                None => {
                    if let Some(n) = m.despues.numero() {
                        d.cabecera.insert(campo.to_string(), n);
                    }
                }
            }
        }
    }
    assert!(
        out.keys().copied().eq(0..out.len()),
        "{corrida}: Zone_Register no llena g_Zones desde 0"
    );
    out.into_values().collect()
}

/// Carga el nivel de la corrida y le deja las zonas que tiene el nativo.
fn nivel(disc: &mut disc::Disc<std::io::BufReader<std::fs::File>>, corrida: &str) -> Nivel {
    let n = game::nivel::cargar(disc, corrida).expect("cargar el nivel");
    let completo = game::escenario::escenario(&n);
    let dirs = dirs_zonas(corrida);
    let mut mapa = Vec::new();
    for (slot, d) in dirs.iter().enumerate() {
        let k = (0..completo.zonas.len())
            .find(|k| !mapa.contains(k) && cabecera(&completo.zonas[*k]) == d.cabecera)
            .unwrap_or_else(|| {
                panic!(
                    "{corrida}: la zona g_Zones[{slot}] del nativo ({:?}) no está en el port",
                    d.cabecera
                )
            });
        mapa.push(k);
    }
    let mut esc = completo;
    esc.zonas = mapa.iter().map(|&k| esc.zonas[k].clone()).collect();
    let mut carga = esc.clone();
    carga.zonas = vec![Zona::default(); esc.zonas.len()];
    Nivel {
        esc,
        dirs,
        mapa,
        carga,
    }
}

impl Nivel {
    /// El escenario en el paso de la llamada (en el 0, el de la carga).
    fn esc_en(&self, l: &Llamada) -> &Escenario {
        if l.paso == 0 { &self.carga } else { &self.esc }
    }

    /// La zona cuya tabla `tabla` contiene la dirección `a` en el elemento `i` (de `tam` bytes).
    fn en_tabla(
        &self,
        a: u32,
        tabla: impl Fn(&DirZona) -> u32,
        tam: u32,
    ) -> Option<(usize, usize)> {
        self.dirs
            .iter()
            .enumerate()
            .filter(|(_, d)| tabla(d) != 0 && a >= tabla(d))
            .max_by_key(|(_, d)| tabla(d))
            .and_then(|(k, d)| {
                let off = a - tabla(d);
                (off % tam == 0).then_some((k, (off / tam) as usize))
            })
    }

    /// La zona y el triángulo de un `ZoneTri *`.
    fn tri(&self, a: u32) -> (usize, u16) {
        let (k, i) = self
            .en_tabla(a, |d| d.tris, 10)
            .unwrap_or_else(|| panic!("{a:#X} no es un triángulo de ninguna zona"));
        assert!(
            i < self.esc.zonas[k].tris.len(),
            "triángulo {i} de la zona {k}"
        );
        (k, i as u16)
    }

    /// La zona y el desplazamiento (en índices) de un puntero a `Zone.indices`.
    fn indices(&self, a: u32) -> (usize, usize) {
        self.en_tabla(a, |d| d.indices, 2)
            .unwrap_or_else(|| panic!("{a:#X} no está en los índices de ninguna zona"))
    }

    /// La zona y el número de una normal (`SVECTOR *` en `Zone.normals`).
    fn normal(&self, a: u32) -> (usize, usize) {
        self.en_tabla(a, |d| d.normals, 8)
            .unwrap_or_else(|| panic!("{a:#X} no es una normal de ninguna zona"))
    }

    /// La zona de un `Zone *` (`&g_Zones[i]`); `None` con el puntero nulo.
    fn zona(&self, a: u32) -> Option<usize> {
        if a == 0 {
            return None;
        }
        Some(
            self.dirs
                .iter()
                .position(|d| d.zona == a)
                .unwrap_or_else(|| panic!("{a:#X} no es ninguna zona")),
        )
    }
}

// ---------------------------------------------------------------------------------------------------------
// Lectura de los vectores.

/// `ram:XXXXXXXX` como dirección.
fn ram(v: &Valor) -> Option<u32> {
    match v {
        Valor::Puntero(p) => u32::from_str_radix(p.strip_prefix("ram:")?, 16).ok(),
        _ => None,
    }
}

/// Un puntero de un argumento (de la RAM o del scratchpad) como dirección, o un número.
fn dir(v: &Valor) -> u32 {
    match v {
        Valor::Numero(n) => *n as u32,
        Valor::Puntero(p) => {
            let h = p
                .strip_prefix("ram:")
                .or_else(|| p.strip_prefix("scratch:"))
                .unwrap_or_else(|| panic!("puntero {p}"));
            u32::from_str_radix(h, 16).unwrap()
        }
        Valor::Funcion(f) => panic!("función {f}"),
    }
}

/// El argumento `nombre` como entero de 32 bits.
fn arg(l: &Llamada, nombre: &str) -> i32 {
    l.arg(nombre)
        .and_then(|a| a.valor.numero())
        .unwrap_or_else(|| panic!("llamada {}: sin el argumento {nombre}", l.n)) as i32
}

/// El argumento puntero `nombre` como dirección.
fn arg_dir(l: &Llamada, nombre: &str) -> u32 {
    dir(&l
        .arg(nombre)
        .unwrap_or_else(|| panic!("llamada {}: sin el argumento {nombre}", l.n))
        .valor)
}

/// La vuelta como entero de 32 bits.
fn vuelve(l: &Llamada) -> i32 {
    l.vuelve
        .as_ref()
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("llamada {}: sin vuelta", l.n)) as i32
}

/// La vuelta como puntero (0 si es nulo).
fn vuelve_dir(l: &Llamada) -> u32 {
    dir(l
        .vuelve
        .as_ref()
        .unwrap_or_else(|| panic!("llamada {}: sin vuelta", l.n)))
}

/// Los bytes a los que apunta el argumento `a`, antes o después (si no cambiaron, los de antes).
fn bytes<'a>(l: &'a Llamada, a: &str, despues: bool) -> &'a [u8] {
    let antes = l
        .bytes
        .get(a)
        .unwrap_or_else(|| panic!("llamada {}: sin los bytes de {a}", l.n));
    if despues {
        l.bytes_despues.get(a).unwrap_or(antes)
    } else {
        antes
    }
}

fn s16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

fn s32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Un `SVECTOR` (x, y, z) desde el byte `o`.
fn sv(b: &[u8], o: usize) -> [i16; 3] {
    [s16(b, o), s16(b, o + 2), s16(b, o + 4)]
}

/// Un `VECTOR`/`Vec3` (16.16) desde el byte `o`.
fn vec3(b: &[u8], o: usize) -> Vec3Fx {
    Vec3Fx::new(Fx(s32(b, o)), Fx(s32(b, o + 4)), Fx(s32(b, o + 8)))
}

/// Un `SVECTOR` en enteros de 32 bits.
fn ancho(p: [i16; 3]) -> [i32; 3] {
    p.map(i32::from)
}

/// Un campo numérico de un argumento estructura, antes o después.
fn campo(l: &Llamada, nombre: &str, despues: bool) -> i64 {
    let c = if despues {
        l.campos_despues(nombre.split('.').next().unwrap())
    } else {
        l.campos_antes(nombre.split('.').next().unwrap())
    };
    let resto = nombre.split_once('.').map_or("", |(_, r)| r);
    c.get(resto)
        .unwrap_or_else(|e| panic!("llamada {}: {e} ({nombre})", l.n))
}

/// Recorre las llamadas de `nombre` en cada corrida con su nivel cargado; `f` compara una y devuelve si
/// cuenta como comparada.
fn con_nivel(nombre: &str, mut f: impl FnMut(&str, &Nivel, &Llamada) -> bool) -> usize {
    let todas = vectores(nombre);
    if todas.is_empty() {
        return 0;
    }
    let Some(mut d) = disco() else {
        return 0;
    };
    let mut n = 0;
    for (corrida, v) in todas {
        let niv = nivel(&mut d, &corrida);
        for l in &v.llamadas {
            if f(&corrida, &niv, l) {
                n += 1;
            }
        }
    }
    n
}

// ---------------------------------------------------------------------------------------------------------
// Zonas.

/// `Zone_Register` y `Zone_Init`: la zona de cada compartimento (rectángulo y tamaños de sus tablas, en
/// `g_Zones[slot]`) es una de las del port con la misma cabecera (la busca [`nivel`]; si no hay ninguna,
/// falla al cargar).
fn zona_de_fichero(nombre: &str) {
    let n = con_nivel(nombre, |corrida, niv, l| {
        let mut slot = None;
        let mut campos: BTreeMap<String, i64> =
            CABECERA.iter().map(|c| (c.to_string(), 0)).collect();
        for m in &l.mem {
            let Some(r) = m.nombre.strip_prefix("g.g_Zones[") else {
                continue;
            };
            let (i, c) = r.split_once("].").unwrap();
            slot = Some(i.parse::<usize>().unwrap());
            if let Some(v) = m.despues.numero() {
                campos.insert(c.to_string(), v);
            }
        }
        let slot = slot.unwrap_or_else(|| panic!("{corrida} {nombre} llamada {}: sin zona", l.n));
        campos.retain(|c, _| CABECERA.contains(&c.as_str()));
        assert_eq!(
            cabecera(&niv.esc.zonas[slot]),
            campos,
            "{corrida} {nombre} zona {slot} (la {} del port)",
            niv.mapa[slot]
        );
        assert_eq!(vuelve(l), 1);
        true
    });
    eprintln!("{nombre}: {n} zonas iguales");
}

#[test]
fn zone_register() {
    zona_de_fichero("Zone_Register");
}

#[test]
fn zone_init() {
    zona_de_fichero("Zone_Init");
}

/// `Floor_ZoneAt`, `Zone_Contains`, `Walls_ZoneAt`: la zona `i` de la lista si (x, z) cae en su rectángulo.
/// La lista son las zonas registradas en el orden de `g_Zones` (lo comprueban `Floor_ListZones`,
/// `Zones_Collect` y `Walls_ListZones`).
fn zona_en(nombre: &str) {
    let n = con_nivel(nombre, |corrida, niv, l| {
        let (x, z, i) = (arg(l, "x"), arg(l, "z"), arg(l, "i") as usize);
        let port = niv.esc_en(l).zonas[i].contiene(x, z).then_some(i);
        assert_eq!(
            port,
            niv.zona(vuelve_dir(l)),
            "{corrida} {nombre}({x}, {z}, {i}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("{nombre}: {n} llamadas iguales");
}

#[test]
fn floor_zone_at() {
    zona_en("Floor_ZoneAt");
}

#[test]
fn zone_contains() {
    zona_en("Zone_Contains");
}

#[test]
fn walls_zone_at() {
    zona_en("Walls_ZoneAt");
}

/// `Floor_ListZones`, `Zones_Collect`, `Walls_ListZones`: la lista de zonas son todas las registradas, en
/// el orden de `g_Zones` (no hay compartimento cargándose durante la partida). En el port son todas las del
/// nivel, en el orden del fichero (divergencia «Se dibuja el nivel entero»): la prueba no compara el port,
/// solo comprueba que el escenario de las demás pruebas (rehecho con las zonas del nativo) es el que mira
/// el nativo.
fn lista_de_zonas(nombre: &str, cuenta: &str, lista: &str) {
    let n = con_nivel(nombre, |corrida, niv, l| {
        let mut zonas = BTreeMap::new();
        let mut total = None;
        for m in &l.mem {
            let v = m.despues.numero().unwrap_or(0) as u32;
            if m.nombre.starts_with(cuenta) {
                total = Some(v as usize);
            } else if let Some(r) = m.nombre.strip_prefix(lista) {
                let off = r
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .strip_prefix("+0x")
                    .map_or(0, |h| usize::from_str_radix(h, 16).unwrap());
                zonas.insert(off / 4, v);
            }
        }
        let total = total.unwrap_or_else(|| panic!("{corrida} {nombre}: sin {cuenta}"));
        // Las zonas registradas, en el orden de `g_Zones` (el port las mira todas: «Se dibuja el nivel entero»).
        assert_eq!(total, niv.esc.zonas.len(), "{corrida} {nombre}: cuántas");
        for (k, a) in zonas {
            assert_eq!(niv.zona(a), Some(k), "{corrida} {nombre}: la {k}");
        }
        true
    });
    eprintln!("{nombre}: {n} listas iguales");
}

#[test]
fn floor_list_zones() {
    lista_de_zonas("Floor_ListZones", "g_NumFloorZones", "g_FloorZones");
}

#[test]
fn zones_collect() {
    lista_de_zonas("Zones_Collect", "g_NumCollZones", "g_CollZones");
}

#[test]
fn walls_list_zones() {
    lista_de_zonas("Walls_ListZones", "g_NumWallZones", "g_WallZones");
}

// ---------------------------------------------------------------------------------------------------------
// El suelo (`floor.c` y la copia de `collide.c`).

/// El triángulo de un argumento `ZoneTri *`, comprobando que sus campos en el nativo son los del port.
fn tri_de(niv: &Nivel, l: &Llamada, a: &str) -> (usize, u16) {
    let (k, i) = niv.tri(arg_dir(l, a));
    let t = niv.esc.zonas[k].tris[usize::from(i)];
    for (c, v) in [
        ("v[0]", t.v[0]),
        ("v[1]", t.v[1]),
        ("v[2]", t.v[2]),
        ("normal", t.normal),
    ] {
        assert_eq!(
            campo(l, &format!("{a}.{c}"), false),
            i64::from(v),
            "{a}.{c}"
        );
    }
    assert_eq!(campo(l, &format!("{a}.d"), false), i64::from(t.d), "{a}.d");
    (k, i)
}

/// `Floor_PointInTri` y `Coll_PointInTri`: el punto dentro del triángulo visto desde arriba.
fn punto_en_tri(nombre: &str) {
    let n = con_nivel(nombre, |corrida, niv, l| {
        let p = ancho(sv(bytes(l, "pos", false), 0));
        let (k, i) = tri_de(niv, l, "tri");
        let t = niv.esc.zonas[k].tri(i).unwrap();
        assert_eq!(
            i32::from(sim::suelo::dentro(p, &t)),
            vuelve(l),
            "{corrida} {nombre}({p:?}, zona {k} tri {i}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("{nombre}: {n} llamadas iguales");
}

#[test]
fn floor_point_in_tri() {
    punto_en_tri("Floor_PointInTri");
}

#[test]
fn coll_point_in_tri() {
    punto_en_tri("Coll_PointInTri");
}

/// `Floor_HeightAt` y `Coll_HeightAt`: la altura del plano en el punto.
fn altura_en(nombre: &str) {
    let n = con_nivel(nombre, |corrida, niv, l| {
        let p = ancho(sv(bytes(l, "pos", false), 0));
        let (k, i) = tri_de(niv, l, "tri");
        let t = niv.esc.zonas[k].tri(i).unwrap();
        assert_eq!(
            sim::suelo::altura(p, &t),
            vuelve(l),
            "{corrida} {nombre}({p:?}, zona {k} tri {i}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("{nombre}: {n} llamadas iguales");
}

#[test]
fn floor_height_at() {
    altura_en("Floor_HeightAt");
}

#[test]
fn coll_height_at() {
    altura_en("Coll_HeightAt");
}

/// La lista de triángulos de una hoja (`indices`, `count`) en la zona del port, comprobando sus primeros
/// índices con los bytes del nativo.
fn lista_de<'a>(
    niv: &'a Nivel,
    l: &Llamada,
    tris: &str,
    indices: &str,
    count: &str,
) -> (usize, &'a [u16]) {
    let (k, off) = niv.indices(arg_dir(l, indices));
    let (kt, i0) = niv.tri(arg_dir(l, tris));
    assert_eq!(
        (kt, i0),
        (k, 0),
        "la lista y los triángulos son de la misma zona"
    );
    let z = &niv.esc.zonas[k];
    let n = arg(l, count) as usize;
    let lista = &z.indices[off..off + n];
    let b = bytes(l, indices, false);
    for (j, &i) in lista.iter().take(16).enumerate() {
        assert_eq!(s16(b, 2 * j) as u16, i, "índice {j} de la lista");
    }
    (k, lista)
}

/// `Floor_FindPoly`: el suelo de una hoja.
#[test]
fn floor_find_poly() {
    let n = con_nivel("Floor_FindPoly", |corrida, niv, l| {
        let p = ancho(sv(bytes(l, "pt", false), 0));
        let (k, lista) = lista_de(niv, l, "tris", "indices", "count");
        let (h, t) = sim::suelo::en_hoja(&niv.esc.zonas[k], p, lista);
        let out = s32(bytes(l, "out", true), 0);
        assert_eq!(
            (h, t.map_or(-1, i32::from)),
            (vuelve(l), out),
            "{corrida} Floor_FindPoly({p:?}, zona {k}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Floor_FindPoly: {n} llamadas iguales");
}

/// `Coll_FindPoly`: el suelo de una hoja para el módulo de colisión (`chk` siempre 0: nadie pide
/// `flatOnly`).
#[test]
fn coll_find_poly() {
    let n = con_nivel("Coll_FindPoly", |corrida, niv, l| {
        let p = ancho(sv(bytes(l, "pos", false), 0));
        let (k, lista) = lista_de(niv, l, "tris", "list", "count");
        assert_eq!(arg(l, "chk"), 0, "chk");
        let below = arg(l, "below") != 0;
        let (h, t) = sim::suelo::en_hoja_coll(&niv.esc.zonas[k], p, lista, below);
        let out = s32(bytes(l, "out", true), 0);
        assert_eq!(
            (h, t.map_or(-1, i32::from)),
            (vuelve(l), out),
            "{corrida} Coll_FindPoly({p:?}, zona {k}, below {below}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Coll_FindPoly: {n} llamadas iguales");
}

/// Las zonas que contienen (x, z) en planta: las que la función que llama (`World_FloorAt`,
/// `Coll_WorldFloorAt`) habría puesto en la zona actual (`g_pFloorZone`, `g_pCollZone`), que el vector no
/// trae.
fn candidatas(esc: &Escenario, x: i32, z: i32) -> Vec<usize> {
    (0..esc.zonas.len())
        .filter(|&k| esc.zonas[k].contiene(x, z))
        .collect()
}

/// Compara una consulta de la zona actual con cada zona candidata: vale si alguna da lo mismo que el
/// nativo. Devuelve cuántas candidatas había.
fn alguna<T: PartialEq + std::fmt::Debug>(
    esc: &Escenario,
    x: i32,
    z: i32,
    nativo: T,
    port: impl Fn(&Zona) -> T,
    que: impl Fn() -> String,
) -> usize {
    let c = candidatas(esc, x, z);
    let res: Vec<T> = c.iter().map(|&k| port(&esc.zonas[k])).collect();
    assert!(
        res.contains(&nativo),
        "{}: nativo {nativo:?}, port en las zonas {c:?}: {res:?}",
        que()
    );
    c.len()
}

/// `Zone_FindFloor`: el suelo bajo el punto en la rejilla de la zona: altura, celda y triángulo.
#[test]
fn zone_find_floor() {
    let mut varias = 0;
    let n = con_nivel("Zone_FindFloor", |corrida, niv, l| {
        let p = ancho(sv(bytes(l, "pt", false), 0));
        let celda = s32(bytes(l, "outCell", true), 0);
        let tri = s32(bytes(l, "outTri", true), 0);
        let nativo = (vuelve(l), celda, tri);
        let c = alguna(
            &niv.esc,
            p[0],
            p[2],
            nativo,
            |z| {
                let (h, c, t) = sim::suelo::en_zona(z, p);
                (h, i32::from(c), t.map_or(-1, i32::from))
            },
            || format!("{corrida} Zone_FindFloor({p:?}) llamada {}", l.n),
        );
        if c > 1 {
            varias += 1;
        }
        true
    });
    eprintln!("Zone_FindFloor: {n} llamadas iguales ({varias} con varias zonas candidatas)");
}

/// `Coll_FindFloor` y `Coll_FindFloorCopy`: lo mismo con la regla del módulo de colisión (bit 1 de
/// `flags`: solo a su altura o debajo; el bit 0 no lo pide nadie).
fn coll_find_floor(nombre: &str, pos: &str) {
    let mut varias = 0;
    let n = con_nivel(nombre, |corrida, niv, l| {
        let p = ancho(sv(bytes(l, pos, false), 0));
        let flags = arg(l, "flags");
        assert_eq!(flags & 1, 0, "flatOnly");
        let celda = s32(bytes(l, "outCell", true), 0);
        let tri = s32(bytes(l, "outTri", true), 0);
        let nativo = (vuelve(l), celda, tri);
        let c = alguna(
            &niv.esc,
            p[0],
            p[2],
            nativo,
            |z| {
                let (h, c, t) = sim::suelo::en_rejilla(z, p, |z, p, lista| {
                    sim::suelo::en_hoja_coll(z, p, lista, flags & 2 != 0)
                });
                (h, i32::from(c), t.map_or(-1, i32::from))
            },
            || format!("{corrida} {nombre}({p:?}, {flags}) llamada {}", l.n),
        );
        if c > 1 {
            varias += 1;
        }
        true
    });
    eprintln!("{nombre}: {n} llamadas iguales ({varias} con varias zonas candidatas)");
}

#[test]
fn coll_find_floor_() {
    coll_find_floor("Coll_FindFloor", "pos");
}

#[test]
fn coll_find_floor_copy() {
    coll_find_floor("Coll_FindFloorCopy", "pt");
}

/// La normal de salida de `Zone_FloorAt` y `Coll_FloorAt` con su marca de empinado en `pad`.
fn normal_con_pad(z: &Zona, tri: Option<u16>) -> Option<[i16; 4]> {
    let t = z.tri(tri?)?;
    Some([t.n[0], t.n[1], t.n[2], i16::from(sim::suelo::empinado(t.n))])
}

/// `Zone_FloorAt`: altura, celda y normal (con `pad` a 1 si es empinado) de una zona bajo un punto en
/// 16.16.
#[test]
fn zone_floor_at() {
    let n = con_nivel("Zone_FloorAt", |corrida, niv, l| {
        let pos = vec3(bytes(l, "pos", false), 0);
        let u = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16].map(|c| i32::from(c as i16));
        let celda = s32(bytes(l, "outCell", true), 0);
        let b = bytes(l, "out", true);
        let r = vuelve(l);
        let normal = (r != -0x7FFF).then(|| [s16(b, 0), s16(b, 2), s16(b, 4), s16(b, 6)]);
        alguna(
            &niv.esc,
            u[0],
            u[2],
            (r, celda, normal),
            |z| {
                let (h, c, t) = sim::suelo::en_zona(z, u);
                let nr = if h != -0x7FFF {
                    normal_con_pad(z, t)
                } else {
                    None
                };
                (h, i32::from(c), nr)
            },
            || format!("{corrida} Zone_FloorAt({u:?}) llamada {}", l.n),
        );
        true
    });
    eprintln!("Zone_FloorAt: {n} llamadas iguales");
}

/// `Coll_FloorAt`: lo mismo con la regla del módulo de colisión.
#[test]
fn coll_floor_at() {
    let n = con_nivel("Coll_FloorAt", |corrida, niv, l| {
        let pos = vec3(bytes(l, "pos", false), 0);
        let u = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16].map(|c| i32::from(c as i16));
        assert_eq!(arg(l, "flatOnly"), 0, "flatOnly");
        let below = arg(l, "below") != 0;
        let celda = s32(bytes(l, "outCell", true), 0);
        let r = vuelve(l);
        let normal = (r != -0x7FFF && l.bytes.contains_key("out")).then(|| {
            let b = bytes(l, "out", true);
            [s16(b, 0), s16(b, 2), s16(b, 4), s16(b, 6)]
        });
        let con_normal = l.bytes.contains_key("out");
        alguna(
            &niv.esc,
            u[0],
            u[2],
            (r, celda, normal),
            |z| {
                let (h, c, t) = sim::suelo::en_rejilla(z, u, |z, p, lista| {
                    sim::suelo::en_hoja_coll(z, p, lista, below)
                });
                let nr = if h != -0x7FFF && con_normal {
                    normal_con_pad(z, t)
                } else {
                    None
                };
                (h, i32::from(c), nr)
            },
            || format!("{corrida} Coll_FloorAt({u:?}, {below}) llamada {}", l.n),
        );
        true
    });
    eprintln!("Coll_FloorAt: {n} llamadas iguales");
}

/// Cuántas zonas que contienen el punto tienen suelo en él: con más de una, `World_FloorAt` del original
/// compara la `y` en 16.16 con alturas enteras (divergencia «El suelo con varias zonas»).
fn zonas_con_suelo(esc: &Escenario, pos: Vec3Fx) -> usize {
    let u = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16].map(|c| i32::from(c as i16));
    candidatas(esc, u[0], u[2])
        .into_iter()
        .filter(|&k| sim::suelo::en_zona(&esc.zonas[k], u).0 != -0x7FFF)
        .count()
}

/// La consulta de `World_FloorAt` en el port: altura (o −0x7FFF), celda y normal con `pad`.
fn suelo_port(esc: &Escenario, pos: Vec3Fx) -> (i32, i32, Option<[i16; 4]>) {
    let (s, celda) = sim::suelo::buscar(esc, pos);
    match s {
        Some(s) => (
            s.altura,
            i32::from(celda),
            Some([s.normal[0], s.normal[1], s.normal[2], i16::from(s.empinado)]),
        ),
        None => (-0x7FFF, i32::from(celda), None),
    }
}

/// `World_FloorAt`: el suelo entre zonas. Iguales todas las llamadas con una zona con suelo; con varias,
/// la divergencia declarada «El suelo con varias zonas» (se cuentan aparte las que dan otra cosa).
#[test]
fn world_floor_at() {
    let (mut varias, mut distintas) = (0, 0);
    let n = con_nivel("World_FloorAt", |corrida, niv, l| {
        let esc = niv.esc_en(l);
        let pos = vec3(bytes(l, "pos", false), 0);
        let celda_antes = s32(bytes(l, "outCell", false), 0);
        let celda = s32(bytes(l, "outCell", true), 0);
        let r = vuelve(l);
        let b = bytes(l, "outv", true);
        let normal = (r != -0x7FFF).then(|| [s16(b, 0), s16(b, 2), s16(b, 4), s16(b, 6)]);
        let (h, c, nr) = suelo_port(esc, pos);
        // Sin ninguna zona, el original no escribe la celda; el port da 0xFFFF, lo que pone `Obj_FindFloor`.
        let c = if candidatas(esc, pos.x.0 >> 16, pos.z.0 >> 16).is_empty() {
            celda_antes
        } else {
            c
        };
        if zonas_con_suelo(esc, pos) > 1 {
            varias += 1;
            if (h, c, nr) != (r, celda, normal) {
                distintas += 1;
            }
            return false;
        }
        assert_eq!(
            (h, c, nr),
            (r, celda, normal),
            "{corrida} World_FloorAt({pos:?}) llamada {}",
            l.n
        );
        true
    });
    eprintln!(
        "World_FloorAt: {n} llamadas iguales; {varias} con varias zonas con suelo, {distintas} distintas \
         (divergencia «El suelo con varias zonas»)"
    );
}

/// `Obj_FindFloor` y `Obj_FloorHeight`: el suelo bajo `obj->pos` y la celda en `obj->cell`.
fn suelo_de_objeto(nombre: &str) {
    let (mut varias, mut distintas) = (0, 0);
    let n = con_nivel(nombre, |corrida, niv, l| {
        let esc = niv.esc_en(l);
        let pos = Vec3Fx::new(
            Fx(campo(l, "obj.pos.x", false) as i32),
            Fx(campo(l, "obj.pos.y", false) as i32),
            Fx(campo(l, "obj.pos.z", false) as i32),
        );
        let r = i32::from(vuelve(l) as i16);
        let celda = campo(l, "obj.cell", true) as i32;
        let (h, c, _) = suelo_port(esc, pos);
        if zonas_con_suelo(esc, pos) > 1 {
            varias += 1;
            if (h, c) != (r, celda) {
                distintas += 1;
            }
            return false;
        }
        assert_eq!(
            (h, c),
            (r, celda),
            "{corrida} {nombre}({pos:?}) llamada {}",
            l.n
        );
        true
    });
    eprintln!(
        "{nombre}: {n} llamadas iguales; {varias} con varias zonas con suelo, {distintas} distintas"
    );
}

#[test]
fn obj_find_floor() {
    suelo_de_objeto("Obj_FindFloor");
}

#[test]
fn obj_floor_height() {
    suelo_de_objeto("Obj_FloorHeight");
}

/// `Coll_WorldFloorAt`: el suelo del módulo de colisión entre zonas (el más bajo).
#[test]
fn coll_world_floor_at() {
    let n = con_nivel("Coll_WorldFloorAt", |corrida, niv, l| {
        let pos = vec3(bytes(l, "pos", false), 0);
        assert_eq!(arg(l, "flatOnly"), 0, "flatOnly");
        let below = arg(l, "below") != 0;
        assert_eq!(
            sim::suelo::suelo_coll(&niv.esc, pos, below),
            i32::from(vuelve(l) as i16),
            "{corrida} Coll_WorldFloorAt({pos:?}, {below}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Coll_WorldFloorAt: {n} llamadas iguales");
}

// ---------------------------------------------------------------------------------------------------------
// Segmentos contra el escenario (`collide.c`: `World_TraceLine` y lo que llama).

/// Recorre las llamadas de `nombre` en cada corrida, sin nivel (las funciones aritméticas). Abre el
/// disco solo por la tabla de `ratan2` de libgte (sin ella, la arcotangente de las pruebas puede
/// diferir en una unidad).
fn sin_nivel(nombre: &str, mut f: impl FnMut(&str, &Llamada)) -> usize {
    if disco().is_none() {
        return 0;
    }
    let mut n = 0;
    for (corrida, v) in vectores(nombre) {
        for l in &v.llamadas {
            f(&corrida, l);
            n += 1;
        }
    }
    n
}

/// `inl_SubSV`: `o = a − b` en 16 bits ([`sim::rayo::resta`]).
#[test]
fn inl_sub_sv() {
    let n = sin_nivel("inl_SubSV", |corrida, l| {
        let (a, b) = (sv(bytes(l, "a", false), 0), sv(bytes(l, "b", false), 0));
        let o = sv(bytes(l, "o", true), 0);
        assert_eq!(
            sim::rayo::resta(a, b),
            o,
            "{corrida} inl_SubSV({a:?}, {b:?}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_SubSV: {n} llamadas iguales");
}

/// `inl_MinMaxY`: la Y mínima y máxima de los tres vértices, como la cuenta en línea de
/// [`sim::rayo::en_hoja`] (el mínimo y el máximo de `t.v[k][1]`).
#[test]
fn inl_min_max_y() {
    let n = sin_nivel("inl_MinMaxY", |corrida, l| {
        let v = ["a", "b", "c"].map(|a| sv(bytes(l, a, false), 0));
        let lo = v.iter().map(|p| p[1]).min().unwrap();
        let hi = v.iter().map(|p| p[1]).max().unwrap();
        assert_eq!(
            (i32::from(lo), i32::from(hi)),
            (s32(bytes(l, "lo", true), 0), s32(bytes(l, "hi", true), 0)),
            "{corrida} inl_MinMaxY({v:?}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_MinMaxY: {n} llamadas iguales");
}

/// `inl_RayDots`: el producto escalar de cada extremo por la normal ([`sim::gte::punto`], el de
/// [`sim::rayo::en_hoja`]), sin desplazar.
#[test]
fn inl_ray_dots() {
    let n = sin_nivel("inl_RayDots", |corrida, l| {
        let (a, b) = (sv(bytes(l, "a", false), 0), sv(bytes(l, "b", false), 0));
        let nr = ancho(sv(bytes(l, "n", false), 0));
        assert_eq!(
            (sim::gte::punto(nr, a), sim::gte::punto(nr, b)),
            (s32(bytes(l, "da", true), 0), s32(bytes(l, "db", true), 0)),
            "{corrida} inl_RayDots({a:?}, {b:?}, {nr:?}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_RayDots: {n} llamadas iguales");
}

/// `inl_Lerp`: `a + (b − a)·k >> 16` ([`sim::rayo::lerp`]).
#[test]
fn inl_lerp() {
    let n = sin_nivel("inl_Lerp", |corrida, l| {
        let (a, b, k) = (arg(l, "a"), arg(l, "b"), arg(l, "k"));
        assert_eq!(
            sim::rayo::lerp(a, b, k),
            vuelve(l),
            "{corrida} inl_Lerp({a}, {b}, {k}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_Lerp: {n} llamadas iguales");
}

/// Un `SVECTOR` de un campo estructura (`ray.p0`…).
fn campo_sv(l: &Llamada, nombre: &str, despues: bool) -> [i16; 3] {
    ["vx", "vy", "vz"].map(|c| campo(l, &format!("{nombre}.{c}"), despues) as i16)
}

/// `Coll_RayTris`: el segmento contra la lista de triángulos de una hoja ([`sim::rayo::en_hoja`]): el
/// triángulo que corta más cerca que `limit` (o −1) y el `limit` que queda. La zona es la de `ray.tris`, y
/// la lista, la de `ray.list` en sus índices.
#[test]
fn coll_ray_tris() {
    let mut choques = 0;
    let n = con_nivel("Coll_RayTris", |corrida, niv, l| {
        let tris = ram(&l.antes["ray.tris"]).unwrap();
        let k = niv
            .dirs
            .iter()
            .position(|d| d.tris == tris)
            .unwrap_or_else(|| panic!("{tris:#X}"));
        let lista = ram(&l.antes["ray.list"]).unwrap();
        let (k2, off) = niv.indices(lista);
        assert_eq!(k, k2, "{corrida} llamada {}: la lista es de otra zona", l.n);
        let cuenta = campo(l, "ray.count", false) as usize;
        let z = &niv.esc.zonas[k];
        let (p0, p1) = (campo_sv(l, "ray.p0", false), campo_sv(l, "ray.p1", false));
        let mut limite = campo(l, "ray.limit", false) as i32;
        let c = sim::rayo::en_hoja(z, p0, p1, &z.indices[off..off + cuenta], &mut limite);
        choques += usize::from(c.is_some());
        assert_eq!(
            (c.map_or(-1, |c| i32::from(c.tri)), limite),
            (vuelve(l), campo(l, "ray.limit", true) as i32),
            "{corrida} Coll_RayTris({p0:?}, {p1:?}) zona {k} llamada {}",
            l.n
        );
        true
    });
    eprintln!("Coll_RayTris: {n} llamadas iguales ({choques} con choque)");
}

/// Las zonas que `World_TraceLine` mira con el segmento de `inicio` a `fin` (en unidades, x y z): las que
/// contienen el final o el principio, o las que cruza.
fn zonas_traza(esc: &Escenario, inicio: [i32; 2], fin: [i32; 2]) -> Vec<usize> {
    (0..esc.zonas.len())
        .filter(|&k| {
            let z = &esc.zonas[k];
            z.contiene(fin[0], fin[1])
                || z.contiene(inicio[0], inicio[1])
                || sim::rayo::cruza(z, fin, inicio)
        })
        .collect()
}

/// El resultado de una traza contra una zona: triángulo (o −1), fracción hasta el choque (`0x7FFF` sin
/// choque) y, con choque, el punto y la normal con su `d` en `pad`.
type Traza = (i32, i32, Option<([i16; 3], [i16; 4])>);

/// La traza del port contra una zona ([`sim::rayo::en_zona`]).
fn traza_port(z: &Zona, p0: [i16; 3], p1: [i16; 3]) -> Traza {
    match sim::rayo::en_zona(z, p0, p1) {
        Some(c) => (
            i32::from(c.tri),
            c.dist,
            Some((c.punto, [c.normal[0], c.normal[1], c.normal[2], c.d])),
        ),
        None => (-1, sim::rayo::SIN_CHOQUE, None),
    }
}

/// La traza del nativo: la vuelta, `*dist` y, con choque, `*outHit` y `*outNrm`.
fn traza_nativo(l: &Llamada, dist: &str) -> Traza {
    let r = vuelve(l);
    let d = s32(bytes(l, dist, true), 0);
    let choque = (r >= 0).then(|| {
        let n = bytes(l, "outNrm", true);
        (
            sv(bytes(l, "outHit", true), 0),
            [s16(n, 0), s16(n, 2), s16(n, 4), s16(n, 6)],
        )
    });
    (r, d, choque)
}

/// Compara una traza de la zona actual (`g_pCollZone`, que no va en los argumentos) con la de cada zona
/// que miraría `World_TraceLine`: vale si alguna da lo mismo. Devuelve cuántas candidatas había.
fn traza_en_alguna(
    esc: &Escenario,
    p0: [i16; 3],
    p1: [i16; 3],
    nativo: Traza,
    que: impl Fn() -> String,
) -> usize {
    let c = zonas_traza(
        esc,
        [i32::from(p0[0]), i32::from(p0[2])],
        [i32::from(p1[0]), i32::from(p1[2])],
    );
    let res: Vec<Traza> = c
        .iter()
        .map(|&k| traza_port(&esc.zonas[k], p0, p1))
        .collect();
    assert!(
        res.contains(&nativo),
        "{}: nativo {nativo:?}, port en las zonas {c:?}: {res:?}",
        que()
    );
    c.len()
}

/// `Coll_TraceTree`: el segmento de `p0` a `p1` por la rejilla de la zona actual.
#[test]
fn coll_trace_tree() {
    let (mut varias, mut choques) = (0, 0);
    let n = con_nivel("Coll_TraceTree", |corrida, niv, l| {
        let (p0, p1) = (sv(bytes(l, "p0", false), 0), sv(bytes(l, "p1", false), 0));
        let nativo = traza_nativo(l, "dist");
        choques += usize::from(nativo.0 >= 0);
        let c = traza_en_alguna(niv.esc_en(l), p0, p1, nativo, || {
            format!("{corrida} Coll_TraceTree({p0:?}, {p1:?}) llamada {}", l.n)
        });
        varias += usize::from(c > 1);
        true
    });
    eprintln!(
        "Coll_TraceTree: {n} llamadas iguales ({choques} con choque; {varias} con varias zonas candidatas)"
    );
}

/// Un `VECTOR` 16.16 en unidades de 16 bits (`>> 16`, como `Coll_TraceZone`).
fn en_unidades(p: Vec3Fx) -> [i16; 3] {
    [p.x, p.y, p.z].map(|c| (c.0 >> 16) as i16)
}

/// `Coll_TraceZone`: lo mismo desde dos `VECTOR` (de `start` a `end`).
#[test]
fn coll_trace_zone() {
    let (mut varias, mut choques) = (0, 0);
    let n = con_nivel("Coll_TraceZone", |corrida, niv, l| {
        let p0 = en_unidades(vec3(bytes(l, "start", false), 0));
        let p1 = en_unidades(vec3(bytes(l, "end", false), 0));
        let nativo = traza_nativo(l, "dist");
        choques += usize::from(nativo.0 >= 0);
        let c = traza_en_alguna(niv.esc_en(l), p0, p1, nativo, || {
            format!("{corrida} Coll_TraceZone({p0:?}, {p1:?}) llamada {}", l.n)
        });
        varias += usize::from(c > 1);
        true
    });
    eprintln!(
        "Coll_TraceZone: {n} llamadas iguales ({choques} con choque; {varias} con varias zonas candidatas)"
    );
}

/// `Zone_TouchesSegment`: si el segmento de `a` a `b` cruza los bordes de la zona `i` de la lista
/// ([`sim::rayo::cruza`]).
#[test]
fn zone_touches_segment() {
    let mut si = 0;
    let n = con_nivel("Zone_TouchesSegment", |corrida, niv, l| {
        let (a, b) = (vec3(bytes(l, "a", false), 0), vec3(bytes(l, "b", false), 0));
        let i = arg(l, "i") as usize;
        let xz = |p: Vec3Fx| [p.x.0 >> 16, p.z.0 >> 16];
        let port = sim::rayo::cruza(&niv.esc_en(l).zonas[i], xz(a), xz(b)).then_some(i);
        si += usize::from(port.is_some());
        assert_eq!(
            port,
            niv.zona(vuelve_dir(l)),
            "{corrida} Zone_TouchesSegment({:?}, {:?}, {i}) llamada {}",
            xz(a),
            xz(b),
            l.n
        );
        true
    });
    eprintln!("Zone_TouchesSegment: {n} llamadas iguales ({si} la cruzan)");
}

/// `World_TraceLine`: el segmento de `start` a `end` contra las zonas ([`sim::rayo::mundo`]): triángulo,
/// fracción, punto y normal del choque más cercano; sin choque, no escribe nada.
#[test]
fn world_trace_line() {
    let mut choques = 0;
    let n = con_nivel("World_TraceLine", |corrida, niv, l| {
        let start = vec3(bytes(l, "start", false), 0);
        let end = vec3(bytes(l, "end", false), 0);
        let r = vuelve(l);
        let nativo = (r >= 0).then(|| traza_nativo(l, "outDist"));
        let port = sim::rayo::mundo(niv.esc_en(l), start, end).map(|c| {
            (
                i32::from(c.tri),
                c.dist,
                Some((c.punto, [c.normal[0], c.normal[1], c.normal[2], c.d])),
            )
        });
        choques += usize::from(r >= 0);
        assert_eq!(
            port, nativo,
            "{corrida} World_TraceLine({start:?}, {end:?}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("World_TraceLine: {n} llamadas iguales ({choques} con choque)");
}

// ---------------------------------------------------------------------------------------------------------
// Paredes (`walls.c`).

use sim::escenario::TriZona;
use sim::paredes::Plano;

/// El triángulo de los argumentos `v0`, `v1`, `v2` y la normal `normal` (con su `d` en `pad`).
fn tri_pared(l: &Llamada, normal: &str) -> TriZona {
    let n = bytes(l, normal, false);
    TriZona {
        v: ["v0", "v1", "v2"].map(|a| sv(bytes(l, a, false), 0)),
        n: sv(n, 0),
        d: s16(n, 6),
    }
}

/// Un plano (`SVECTOR` con la distancia en `pad`) desde el byte `o`.
fn plano(b: &[u8], o: usize) -> Plano {
    Plano {
        n: sv(b, o),
        d: s16(b, o + 6),
    }
}

/// Un `Vec3` de campos (`pos.x`…) en 16.16.
fn campo_vec3(l: &Llamada, nombre: &str, despues: bool) -> Vec3Fx {
    let c = |k: &str| Fx(campo(l, &format!("{nombre}.{k}"), despues) as i32);
    Vec3Fx::new(c("x"), c("y"), c("z"))
}

/// `Wall_TriNear`: el triángulo de pared contra el rectángulo del objeto en el plano vertical que más se
/// ve de frente ([`sim::paredes::tri_cerca`]).
#[test]
fn wall_tri_near() {
    let n = sin_nivel("Wall_TriNear", |corrida, l| {
        let pos = ancho(sv(bytes(l, "pos", false), 0));
        let (r, h) = (arg(l, "radius"), arg(l, "height"));
        let t = tri_pared(l, "normal");
        assert_eq!(
            sim::paredes::tri_cerca(pos, r, h, &t),
            vuelve(l) != 0,
            "{corrida} Wall_TriNear({pos:?}, {r}, {h}, {t:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Wall_TriNear: {n} llamadas iguales");
}

/// `Wall_TestTri`: el triángulo contra el cilindro ([`sim::paredes::toca_tri`]). Las que llegan a la
/// prueba de suelo o techo con NCLIP son las que leen `inl_Mac0`.
#[test]
fn wall_test_tri() {
    let mut nclip = 0;
    let n = sin_nivel("Wall_TestTri", |corrida, l| {
        let p = ancho(sv(bytes(l, "p", false), 0));
        let (r, h) = (arg(l, "r"), arg(l, "h"));
        let saltar = arg(l, "skipFloors") != 0;
        let t = tri_pared(l, "n");
        let port = sim::paredes::toca_tri(p, r, h, saltar, &t);
        // Sin vértice dentro del radio, ni pared, ni suelo saltado: la planta con NCLIP (`inl_Mac0`).
        let v = t.v.map(ancho);
        let ys = v.map(|w| w[1]);
        let n3 = ancho(t.n);
        let alcanza = !sim::paredes::fuera_xz(p[0], p[2], r, &v)
            && ys.iter().max().unwrap() >= &p[1]
            && p[1] + h >= *ys.iter().min().unwrap();
        let pared = n3[1].abs() < n3[0].abs().max(n3[2].abs());
        if alcanza && !pared && !(saltar && n3[1] < 0) {
            nclip += 1;
        }
        assert_eq!(
            port,
            vuelve(l) != 0,
            "{corrida} Wall_TestTri({p:?}, {r}, {h}, {saltar}, {t:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Wall_TestTri: {n} llamadas iguales ({nclip} pueden llegar a NCLIP en planta)");
}

/// `inl_OutsideXZ`: el cuadrado fuera de la caja X-Z del triángulo ([`sim::paredes::fuera_xz`]).
#[test]
fn inl_outside_xz() {
    let n = sin_nivel("inl_OutsideXZ", |corrida, l| {
        let (px, pz, r) = (arg(l, "px"), arg(l, "pz"), arg(l, "r"));
        let v = ["v0", "v1", "v2"].map(|a| ancho(sv(bytes(l, a, false), 0)));
        assert_eq!(
            sim::paredes::fuera_xz(px, pz, r, &v),
            vuelve(l) != 0,
            "{corrida} inl_OutsideXZ({px}, {pz}, {r}, {v:?}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_OutsideXZ: {n} llamadas iguales");
}

/// `inl_DotRow0`: el producto escalar de la fila 0 (`m`) por `v` ([`sim::gte::punto`], el de
/// [`sim::paredes::caja_toca`]).
#[test]
fn inl_dot_row0() {
    let n = sin_nivel("inl_DotRow0", |corrida, l| {
        let m = ancho(sv(bytes(l, "m", false), 0));
        let v = sv(bytes(l, "v", false), 0);
        assert_eq!(
            sim::gte::punto(m, v),
            vuelve(l),
            "{corrida} inl_DotRow0({m:?}, {v:?}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_DotRow0: {n} llamadas iguales");
}

/// `Wall_BoxTouchesPlane`: la columna del objeto contra el plano ([`sim::paredes::caja_toca`]).
#[test]
fn wall_box_touches_plane() {
    let n = sin_nivel("Wall_BoxTouchesPlane", |corrida, l| {
        let pos = ancho(sv(bytes(l, "pos", false), 0));
        let (r, h) = (arg(l, "radius"), arg(l, "height"));
        let pl = plano(bytes(l, "plane", false), 0);
        assert_eq!(
            sim::paredes::caja_toca(pos, r, h, pl),
            vuelve(l) != 0,
            "{corrida} Wall_BoxTouchesPlane({pos:?}, {r}, {h}, {pl:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Wall_BoxTouchesPlane: {n} llamadas iguales");
}

/// Los primeros `n` (hasta 16, lo que cabe en los 32 bytes del vector) `s16` de `outTris` después.
fn tris_de(l: &Llamada, desde: usize, n: usize) -> Vec<u16> {
    let b = bytes(l, "outTris", true);
    (desde..(desde + n).min(16))
        .map(|j| s16(b, 2 * j) as u16)
        .collect()
}

/// `dir` si `mode` lo pide (modo 0, la sonda de la IA: sin dirección).
fn dir_de(l: &Llamada) -> Option<[i32; 3]> {
    (arg(l, "mode") != 0).then(|| ancho(sv(bytes(l, "dir", false), 0)))
}

/// `Walls_CollectTris`: los triángulos de la lista de una hoja que toca la columna, añadidos desde
/// `count` sin repetir ([`sim::paredes::en_hoja`]). La zona es la de `tris`, y la lista, la de `indices`.
#[test]
fn walls_collect_tris() {
    let (mut añaden, mut saltadas) = (0, 0);
    let n = con_nivel("Walls_CollectTris", |corrida, niv, l| {
        let tris = arg_dir(l, "tris");
        let k = niv
            .dirs
            .iter()
            .position(|d| d.tris == tris)
            .unwrap_or_else(|| panic!("{tris:#X}"));
        let (k2, off) = niv.indices(arg_dir(l, "indices"));
        assert_eq!(k, k2, "{corrida} llamada {}: la lista es de otra zona", l.n);
        let (count, max) = (arg(l, "count") as usize, arg(l, "max") as usize);
        if count > 16 {
            saltadas += 1;
            return false;
        }
        let z = &niv.esc.zonas[k];
        let lista = &z.indices[off..off + arg(l, "numTris") as usize];
        let pos = ancho(sv(bytes(l, "pos", false), 0));
        let (r, h) = (arg(l, "radius"), arg(l, "height"));
        let antes = bytes(l, "outTris", false);
        let mut out: Vec<(u16, Plano, TriZona)> = (0..count)
            .map(|j| {
                let i = s16(antes, 2 * j) as u16;
                (
                    i,
                    Plano { n: [0; 3], d: 0 },
                    z.tri(i).unwrap_or(TriZona {
                        v: [[0; 3]; 3],
                        n: [0; 3],
                        d: 0,
                    }),
                )
            })
            .collect();
        sim::paredes::en_hoja(
            z,
            lista,
            pos,
            r,
            h,
            dir_de(l),
            arg(l, "skipFloors") != 0,
            &mut out,
            max,
        );
        let nuevos: Vec<u16> = out[count..].iter().map(|o| o.0).collect();
        let r_n = vuelve(l) as usize;
        añaden += usize::from(r_n > 0);
        assert_eq!(
            (
                nuevos.len(),
                nuevos.into_iter().take(16 - count).collect::<Vec<_>>()
            ),
            (r_n, tris_de(l, count, r_n)),
            "{corrida} Walls_CollectTris({pos:?}, {r}, {h}) zona {k} llamada {}",
            l.n
        );
        true
    });
    eprintln!(
        "Walls_CollectTris: {n} llamadas iguales ({añaden} añaden; {saltadas} con count > 16 sin comparar)"
    );
}

/// `Walls_CollectInZone`: los triángulos de pared de la zona actual (`g_pWallZone`, que no va en los
/// argumentos: vale si alguna de las zonas cercanas da lo mismo) ([`sim::paredes::en_zona`]).
#[test]
fn walls_collect_in_zone() {
    let (mut varias, mut con) = (0, 0);
    let n = con_nivel("Walls_CollectInZone", |corrida, niv, l| {
        let esc = niv.esc_en(l);
        let pos = ancho(sv(bytes(l, "pos", false), 0));
        let (r, h) = (arg(l, "radius"), arg(l, "height"));
        assert_eq!(arg(l, "max"), 0x20);
        let saltar = arg(l, "skipFloors") != 0;
        let dir = dir_de(l);
        let r_n = vuelve(l) as usize;
        let nativo = (r_n, tris_de(l, 0, r_n));
        con += usize::from(r_n > 0);
        let c: Vec<usize> = (0..esc.zonas.len())
            .filter(|&k| sim::paredes::zona_cerca(&esc.zonas[k], pos[0], pos[2], r))
            .collect();
        let res: Vec<(usize, Vec<u16>)> = c
            .iter()
            .map(|&k| {
                let o = sim::paredes::en_zona(&esc.zonas[k], pos, r, h, dir, saltar);
                (o.len(), o.iter().take(16).map(|x| x.0).collect())
            })
            .collect();
        assert!(
            res.contains(&nativo),
            "{corrida} Walls_CollectInZone({pos:?}, {r}, {h}) llamada {}: nativo {nativo:?}, port en {c:?}: {res:?}",
            l.n
        );
        varias += usize::from(c.len() > 1);
        true
    });
    eprintln!(
        "Walls_CollectInZone: {n} llamadas iguales ({con} con planos; {varias} con varias zonas cercanas)"
    );
}

/// `Walls_ZoneNear`: la zona `i` si (x, z) está dentro o a menos de `r` de su esquina más cercana
/// ([`sim::paredes::zona_cerca`]).
#[test]
fn walls_zone_near() {
    let n = con_nivel("Walls_ZoneNear", |corrida, niv, l| {
        let (x, z, r, i) = (arg(l, "x"), arg(l, "z"), arg(l, "r"), arg(l, "i") as usize);
        let port = sim::paredes::zona_cerca(&niv.esc_en(l).zonas[i], x, z, r).then_some(i);
        assert_eq!(
            port,
            niv.zona(vuelve_dir(l)),
            "{corrida} Walls_ZoneNear({x}, {z}, {r}, {i}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Walls_ZoneNear: {n} llamadas iguales");
}

/// `Wall_PlaneDist`: distancia con signo al plano, en 16.16 ([`sim::paredes::distancia`]).
#[test]
fn wall_plane_dist() {
    let n = sin_nivel("Wall_PlaneDist", |corrida, l| {
        let pl = plano(bytes(l, "plane", false), 0);
        let pos = campo_vec3(l, "pos", false);
        let (h, off) = (arg(l, "height"), arg(l, "off"));
        assert_eq!(
            sim::paredes::distancia(pl, pos, h, off),
            vuelve(l),
            "{corrida} Wall_PlaneDist({pl:?}, {pos:?}, {h}, {off}) llamada {}",
            l.n
        );
    });
    eprintln!("Wall_PlaneDist: {n} llamadas iguales");
}

/// `Wall_PushOut`: saca la posición del plano en X y Z ([`sim::paredes::empujar`]; `from` se suma y se
/// resta, y no cambia nada con la aritmética de 32 bits).
#[test]
fn wall_push_out() {
    let n = sin_nivel("Wall_PushOut", |corrida, l| {
        let pl = plano(bytes(l, "plane", false), 0);
        let mut pos = campo_vec3(l, "pos", false);
        let (h, off) = (arg(l, "height"), arg(l, "off"));
        sim::paredes::empujar(pl, &mut pos, h, off);
        assert_eq!(
            pos,
            campo_vec3(l, "pos", true),
            "{corrida} Wall_PushOut({pl:?}, {h}, {off}) llamada {}",
            l.n
        );
    });
    eprintln!("Wall_PushOut: {n} llamadas iguales");
}

/// `Wall_PickPlane`: de los planos `from..to` (punteros a normales de las zonas, con la distancia en
/// `dist`), el atravesado más cercano a `prev` ([`sim::paredes::elegir`]).
#[test]
fn wall_pick_plane() {
    let mut saltadas = 0;
    let n = con_nivel("Wall_PickPlane", |corrida, niv, l| {
        let (desde, hasta) = (arg(l, "from") as usize, arg(l, "to") as usize);
        if hasta > 8 {
            saltadas += 1;
            return false;
        }
        let pp = bytes(l, "planes", false);
        let dd = bytes(l, "dist", false);
        let mut planos = Vec::new();
        let mut cual = Vec::new();
        for i in desde..hasta {
            let a = s32(pp, 4 * i) as u32;
            if a == 0 {
                continue;
            }
            let (k, j) = niv.normal(a);
            planos.push(Plano {
                n: niv.esc.zonas[k].normales[j],
                d: s16(dd, 2 * i),
            });
            cual.push(i as i32);
        }
        let prev = campo_vec3(l, "prev", false);
        let pos = campo_vec3(l, "pos", false);
        let (off, h) = (arg(l, "off"), arg(l, "height"));
        let port = sim::paredes::elegir(&planos, prev, pos, off, h).map_or(-1, |k| cual[k]);
        assert_eq!(
            port,
            vuelve(l),
            "{corrida} Wall_PickPlane({planos:?}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Wall_PickPlane: {n} llamadas iguales ({saltadas} con más de 8 planos sin comparar)");
}

/// `Walls_Collect`: los planos de todas las zonas cercanas ([`sim::paredes::recoger`]): cuántos y los
/// triángulos.
#[test]
fn walls_collect() {
    let mut con = 0;
    let n = con_nivel("Walls_Collect", |corrida, niv, l| {
        let pos = ancho(sv(bytes(l, "pos", false), 0));
        let (r, h) = (arg(l, "radius"), arg(l, "height"));
        assert_eq!((arg(l, "max"), arg(l, "skipFloors")), (0x20, 1));
        let o = sim::paredes::recoger(niv.esc_en(l), pos, r, h, dir_de(l));
        let r_n = vuelve(l) as usize;
        con += usize::from(r_n > 0);
        assert_eq!(
            (o.len(), o.iter().take(16).map(|x| x.0).collect::<Vec<_>>()),
            (r_n, tris_de(l, 0, r_n)),
            "{corrida} Walls_Collect({pos:?}, {r}, {h}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("Walls_Collect: {n} llamadas iguales ({con} con planos)");
}

/// `Obj_SlideOnWalls` sin IA (`obj->ai` nulo): cuántos planos quedan, `*outHit` y la posición que deja
/// ([`sim::paredes::deslizar`]). Con IA, el vector no trae el `AiBlock` (`modes`, `wallProbe`…): esas
/// llamadas se cuentan aparte.
#[test]
fn obj_slide_on_walls() {
    let (mut con_ia, mut chocan) = (0, 0);
    let n = con_nivel("Obj_SlideOnWalls", |corrida, niv, l| {
        if l.antes["obj.ai"].numero() != Some(0) {
            con_ia += 1;
            return false;
        }
        let mut pos = campo_vec3(l, "obj.pos", false);
        let desde = campo_vec3(l, "from", false);
        let dir = ancho(sv(bytes(l, "dir", false), 0));
        let radio = campo(l, "obj.radius", false) as i32;
        let altura = (campo(l, "obj.height", false) as i32) >> 16;
        let d = sim::paredes::deslizar(niv.esc_en(l), &mut pos, desde, dir, radio, altura);
        let choque = match d.choque {
            sim::paredes::Choque::Ninguno => 0,
            sim::paredes::Choque::Dentro => 1,
            sim::paredes::Choque::Fuera => 2,
        };
        chocan += usize::from(choque != 0);
        assert_eq!(
            (d.planos as i32, choque, pos),
            (
                vuelve(l),
                s32(bytes(l, "outHit", true), 0),
                campo_vec3(l, "obj.pos", true)
            ),
            "{corrida} Obj_SlideOnWalls(dir {dir:?}, radio {radio}, altura {altura}) llamada {}",
            l.n
        );
        true
    });
    eprintln!(
        "Obj_SlideOnWalls: {n} llamadas sin IA iguales ({chocan} con paredes cerca); {con_ia} con IA sin comparar"
    );
}

// ---------------------------------------------------------------------------------------------------------
// Marcas de impacto (`decal.c`).

/// La semilla del `rand` de la libc antes y después de la llamada (la palabra `ram:800CA2A4`, que el
/// nativo nombra por el símbolo de antes, `g_CrtSavedRa+0x4`), si cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    l.mem
        .iter()
        .find(|m| m.nombre.contains("800CA2A4"))
        .map(|m| {
            (
                m.antes.numero().unwrap_or(0) as u32,
                m.despues.numero().unwrap_or(0) as u32,
            )
        })
}

/// Un `TraceHit` (punto, normal y vértices) en los 32 bytes del vector: le falta `v2`, que se busca en
/// las zonas: el triángulo con esos `v0`, `v1` y normal.
fn impacto(niv: &Nivel, b: &[u8]) -> ([i16; 3], [i16; 3], [[i16; 3]; 3]) {
    let (p, n, v0, v1) = (sv(b, 0), sv(b, 8), sv(b, 16), sv(b, 24));
    let mut v2 = None;
    'zonas: for z in &niv.esc.zonas {
        for i in 0..z.tris.len() {
            if let Some(t) = z.tri(i as u16)
                && t.v[0] == v0
                && t.v[1] == v1
                && t.n == n
            {
                v2 = Some(t.v[2]);
                break 'zonas;
            }
        }
    }
    let v2 = v2.unwrap_or_else(|| panic!("no hay triángulo con {v0:?}, {v1:?} y normal {n:?}"));
    (p, n, [v0, v1, v2])
}

/// `Decal_FitOnY`, `Decal_FitOnX`, `Decal_FitOnZ`: el centro corrido para que la marca quepa en la caja
/// del triángulo ([`sim::proyectil::encajar`] en el plano de los ejes `a`, `b`).
fn encaje(nombre: &str, a: usize, b: usize) {
    let mut movidas = 0;
    let n = con_nivel(nombre, |corrida, niv, l| {
        let (hx, hy) = (arg(l, "halfX"), arg(l, "halfY"));
        assert_eq!(
            hx, hy,
            "{corrida} {nombre}: el original siempre lo llama con un cuadrado"
        );
        let (p, _, v) = impacto(niv, bytes(l, "pt", false));
        let mut q = p.map(i32::from);
        sim::proyectil::encajar(hx, &mut q, &v, a, b);
        let despues = sv(bytes(l, "pt", true), 0);
        movidas += usize::from(despues != p);
        assert_eq!(
            q.map(|c| c as i16),
            despues,
            "{corrida} {nombre}({hx}, {p:?}, {v:?}) llamada {}",
            l.n
        );
        true
    });
    eprintln!("{nombre}: {n} llamadas iguales ({movidas} mueven el centro)");
}

#[test]
fn decal_fit_on_y() {
    encaje("Decal_FitOnY", 0, 2);
}

#[test]
fn decal_fit_on_x() {
    encaje("Decal_FitOnX", 2, 1);
}

#[test]
fn decal_fit_on_z() {
    encaje("Decal_FitOnZ", 0, 1);
}

/// Las cuatro esquinas de la marca `n` de `g_Decals` (0x80 bytes cada una, las esquinas desde +4) que
/// escribió la llamada, de las líneas `mem g.g_Decals+0x…`; `None` si falta alguna palabra.
fn esquinas_de(l: &Llamada, n: usize) -> Option<[[i16; 3]; 4]> {
    let mut w = BTreeMap::new();
    for m in &l.mem {
        let Some(o) = m.nombre.strip_prefix("g.g_Decals+0x") else {
            continue;
        };
        let o = usize::from_str_radix(o.split_whitespace().next().unwrap_or(o), 16).ok()?;
        w.insert(o, m.despues.numero()? as u32);
    }
    let base = n * 0x80 + 4;
    let mut out = [[0i16; 3]; 4];
    for (k, e) in out.iter_mut().enumerate() {
        let a = *w.get(&(base + 8 * k))?;
        let b = *w.get(&(base + 8 * k + 4))?;
        *e = [a as i16, (a >> 16) as i16, b as i16];
    }
    Some(out)
}

/// `Decal_SetQuad`: el punto encajado y las cuatro esquinas ([`sim::proyectil::esquinas_marca`]), con
/// el medio lado que da el `rand` de la libc desde la semilla del vector (`inl_Rand(4) + 5`, con
/// [`sim::rand::Rand`]).
#[test]
fn decal_set_quad() {
    let mut sin_esquinas = 0;
    let n = con_nivel("Decal_SetQuad", |corrida, niv, l| {
        let (p, nr, v) = impacto(niv, bytes(l, "hit", false));
        let (antes, despues) = semilla(l).expect("Decal_SetQuad gasta un número");
        let mut r = sim::rand::Rand::new(antes);
        let h = r.hasta(4) + 5;
        assert_eq!(
            r.estado(),
            despues,
            "{corrida} llamada {}: un solo número",
            l.n
        );
        let (esq, q) = sim::proyectil::esquinas_marca(p, nr, &v, h);
        assert_eq!(
            q,
            sv(bytes(l, "hit", true), 0),
            "{corrida} Decal_SetQuad({p:?}) llamada {}: punto",
            l.n
        );
        // La marca escrita: la de `decal` en `g_Decals` (sus esquinas son las únicas palabras de las
        // marcas que cambian).
        let n = l.mem.iter().find_map(|m| {
            let o = m.nombre.strip_prefix("g.g_Decals+0x")?;
            Some(usize::from_str_radix(o.split_whitespace().next()?, 16).ok()? / 0x80)
        });
        match n.and_then(|n| esquinas_de(l, n)) {
            Some(e) => assert_eq!(
                esq, e,
                "{corrida} Decal_SetQuad({p:?}, h {h}) llamada {}: esquinas",
                l.n
            ),
            None => sin_esquinas += 1,
        }
        true
    });
    eprintln!(
        "Decal_SetQuad: {n} llamadas iguales ({sin_esquinas} sin todas las esquinas en el vector)"
    );
}

/// `Decal_Add`, en orden en cada corrida con el anillo del port ([`sim::proyectil::Marcas::poner`]): si
/// la pone, la marca (punto encajado y esquinas) y la última; si no (cerca de la anterior o sin
/// normal), nada. La última de antes se toma de `g_LastDecalPos` cuando la llamada la cambia, y la
/// semilla, de la del vector.
#[test]
fn decal_add() {
    let (mut puestas, mut no) = (0, 0);
    let mut corrida_actual = String::new();
    let mut marcas = sim::proyectil::Marcas::default();
    let n = con_nivel("Decal_Add", |corrida, niv, l| {
        if corrida != corrida_actual {
            corrida_actual = corrida.to_string();
            marcas = sim::proyectil::Marcas::default();
        }
        let r = vuelve(l);
        // Las palabras de `g_LastDecalPos` que cambiaron: (x | y << 16) y (z | pad << 16).
        let palabras = |despues: bool| -> [Option<u32>; 2] {
            let mut w = [None, None];
            for m in &l.mem {
                let v = if despues { &m.despues } else { &m.antes };
                if m.nombre.starts_with("g_LastDecalPos+0x4") {
                    w[1] = v.numero().map(|x| x as u32);
                } else if m.nombre.starts_with("g_LastDecalPos") {
                    w[0] = v.numero().map(|x| x as u32);
                }
            }
            w
        };
        if r != 0 {
            // La de antes: las palabras que cambian, de la línea `mem`; las que no, las de la última del
            // port.
            let w = palabras(false);
            let u = marcas.ultima.unwrap_or([0; 3]);
            let xy = w[0].unwrap_or(u32::from(u[0] as u16) | (u32::from(u[1] as u16) << 16));
            let z = w[1].map_or(u[2], |b| b as i16);
            let antes = [xy as i16, (xy >> 16) as i16, z];
            marcas.ultima = (antes != [0; 3]).then_some(antes);
        }
        let (p, nr, v) = impacto(niv, bytes(l, "pos", false));
        let mut rand = sim::rand::Rand::new(semilla(l).map_or(0, |s| s.0));
        let puesta = marcas.poner(p, nr, &v, &mut rand);
        assert_eq!(
            puesta.is_some(),
            r != 0,
            "{corrida} Decal_Add({p:?}, {nr:?}) llamada {}",
            l.n
        );
        if let Some(q) = puesta {
            puestas += 1;
            let idx = l
                .mem
                .iter()
                .find(|m| m.nombre.starts_with("g.g_DecalIdx"))
                .and_then(|m| m.despues.numero())
                .expect("g_DecalIdx") as usize;
            let m = marcas.lista.last().unwrap();
            let w = palabras(true);
            if let Some(xy) = w[0] {
                assert_eq!(
                    [q[0], q[1]],
                    [xy as i16, (xy >> 16) as i16],
                    "{corrida} llamada {}: la última",
                    l.n
                );
            }
            if let Some(z) = w[1] {
                assert_eq!(q[2], z as i16, "{corrida} llamada {}: la última", l.n);
            }
            if let Some(e) = esquinas_de(l, idx) {
                assert_eq!(
                    m.esquinas, e,
                    "{corrida} Decal_Add({p:?}) llamada {}: esquinas",
                    l.n
                );
            }
        } else {
            no += 1;
        }
        true
    });
    eprintln!("Decal_Add: {n} llamadas iguales ({puestas} la ponen, {no} no)");
}

// ---------------------------------------------------------------------------------------------------------
// Ángulos y cifras de `projectile.c`.

/// `Vec_DirToAngles`: el rumbo (16.16) de una dirección ([`sim::proyectil::rumbo_de`]). El cabeceo que
/// también escribe es siempre 0: el único que la llama (`Projectile_OnCollide`) le pasa una dirección en
/// planta (`vy` 0), y se comprueba.
#[test]
fn vec_dir_to_angles() {
    let n = sin_nivel("Vec_DirToAngles", |corrida, l| {
        let d = sv(bytes(l, "dir", false), 0);
        let yaw = s32(bytes(l, "yaw", true), 0);
        let pitch = s32(bytes(l, "pitch", true), 0);
        let port = sim::proyectil::rumbo_de(Vec3Fx::new(
            Fx(i32::from(d[0])),
            Fx(i32::from(d[1])),
            Fx(i32::from(d[2])),
        ));
        assert_eq!(
            (d[1], pitch),
            (0, 0),
            "{corrida} Vec_DirToAngles({d:?}) llamada {}: en planta",
            l.n
        );
        assert_eq!(
            port, yaw,
            "{corrida} Vec_DirToAngles({d:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Vec_DirToAngles: {n} llamadas iguales");
}

/// `Vec_AnglesTo`: cabeceo y rumbo (16.16) de `from` a `to` ([`sim::proyectil::angulos_hacia`]), con
/// `height` 0 (el único valor con el que se llama).
#[test]
fn vec_angles_to() {
    let n = sin_nivel("Vec_AnglesTo", |corrida, l| {
        assert_eq!(arg(l, "height"), 0);
        let (a, b) = (
            vec3(bytes(l, "from", false), 0),
            vec3(bytes(l, "to", false), 0),
        );
        let (g, c) = sim::proyectil::angulos_hacia(a, b);
        assert_eq!(
            (c << 16, g << 16),
            (
                campo(l, "out.x", true) as i32,
                campo(l, "out.y", true) as i32
            ),
            "{corrida} Vec_AnglesTo({a:?}, {b:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Vec_AnglesTo: {n} llamadas iguales");
}

/// `Vec_AnglesTo` con entradas al azar: las 20000 llamadas al C del nativo de `nativo_level --semilla 7
/// --angulos-prueba 20000:…` (`vectores_t2\azar\Vec_AnglesTo.txt`). La mitad son puntos en 16.16 del rango
/// del juego, con [`sim::proyectil::angulos_hacia`]. La otra mitad son puntos enteros en todo el rango de
/// 16 bits, con [`sim::arma_fija::angulos`], la de `Projectile_AimAngles` y `V2_StartDive`: el C resta en
/// 16.16 de 32 bits y desplaza, así que la diferencia da la vuelta en 16 bits. Ninguna grabación pasa de
/// 0x8000 (la mayor, 3320 en `level2p_12_1`); el picado del V2, que sí podría, no se da en ninguna.
#[test]
fn vec_angles_to_al_azar() {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return;
    };
    // La tabla de `ratan2` del disco (sin ella, la arcotangente puede diferir en una unidad).
    if disco().is_none() {
        return;
    }
    let ruta = Path::new(&raiz).join("azar").join("Vec_AnglesTo.txt");
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        eprintln!("prueba saltada: no hay {}", ruta.display());
        return;
    };
    let (mut n, mut enteros, mut vuelta) = (0, 0, 0);
    for (k, linea) in texto.lines().enumerate() {
        let v: Vec<i32> = linea
            .split_whitespace()
            .skip(1)
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(v[6], 0, "línea {}: height", k + 1);
        let nativo = (v[7], v[8]);
        let fx = |i: usize| Vec3Fx::new(Fx(v[i]), Fx(v[i + 1]), Fx(v[i + 2]));
        let (a, b) = (fx(0), fx(3));
        let (g, c) = sim::proyectil::angulos_hacia(a, b);
        assert_eq!(
            (c << 16, g << 16),
            nativo,
            "línea {}: Vec_AnglesTo({a:?}, {b:?})",
            k + 1
        );
        if v[..6].iter().all(|x| x & 0xFFFF == 0) {
            let u = |i: usize| [v[i] >> 16, v[i + 1] >> 16, v[i + 2] >> 16];
            let (desde, hasta) = (u(0), u(3));
            let (g, c) = sim::arma_fija::angulos(desde, hasta);
            assert_eq!(
                (c << 16, g << 16),
                nativo,
                "línea {}: arma_fija::angulos({desde:?}, {hasta:?})",
                k + 1
            );
            enteros += 1;
            vuelta += usize::from((0..3).any(|i| (hasta[i] - desde[i]).abs() >= 0x8000));
        }
        n += 1;
    }
    eprintln!(
        "Vec_AnglesTo al azar: {n} iguales; {enteros} con puntos enteros, {vuelta} con una diferencia de \
         0x8000 o más"
    );
    assert!(vuelta > 0);
}

/// `Projectile_AimAngles`: hacia el blanco desde `from`, o de `rear` a `tip` sin blanco
/// ([`sim::arma_fija::angulos`], el de los soldados y la ametralladora fija). `from` es la boca en
/// unidades (`tip << 16`): se comprueba que no lleva fracción.
#[test]
fn projectile_aim_angles() {
    let mut con_blanco = 0;
    let n = sin_nivel("Projectile_AimAngles", |corrida, l| {
        let from = vec3(bytes(l, "from", false), 0);
        assert!(
            [from.x, from.y, from.z].iter().all(|c| c.0 & 0xFFFF == 0),
            "{corrida} llamada {}: from con fracción",
            l.n
        );
        let f = [from.x.0 >> 16, from.y.0 >> 16, from.z.0 >> 16];
        let (g, c) = if arg_dir(l, "target") != 0 {
            con_blanco += 1;
            sim::arma_fija::angulos(f, ancho(sv(bytes(l, "target", false), 0)))
        } else {
            sim::arma_fija::angulos(
                ancho(sv(bytes(l, "rear", false), 0)),
                ancho(sv(bytes(l, "tip", false), 0)),
            )
        };
        assert_eq!(
            (c << 16, g << 16),
            (
                campo(l, "out.x", true) as i32,
                campo(l, "out.y", true) as i32
            ),
            "{corrida} Projectile_AimAngles llamada {}",
            l.n
        );
    });
    eprintln!("Projectile_AimAngles: {n} llamadas iguales ({con_blanco} hacia un blanco)");
}

/// `FormatNumber`: las dos o tres cifras del texto de munición ([`app::cifras`]), siempre desde
/// `pos` 0 (con el modo 3, el carácter de antes de las dos últimas es el que escribe).
#[test]
fn format_number() {
    let n = sin_nivel("FormatNumber", |corrida, l| {
        let (v, pos, modo) = (arg(l, "value"), arg(l, "pos"), arg(l, "mode"));
        assert_eq!(pos, 0);
        let largo = if modo == 3 { 3 } else { 2 };
        let nativo = String::from_utf8_lossy(&bytes(l, "buf", true)[..largo]).into_owned();
        assert_eq!(
            app::cifras(v, modo as u8),
            nativo,
            "{corrida} FormatNumber({v}, {modo}) llamada {}",
            l.n
        );
    });
    eprintln!("FormatNumber: {n} llamadas iguales");
}

/// `Projectile_SetTracer`: los colores de la trazadora (los del port, [`app::TRAZADORA`]), `PROJ_TRACER` y
/// `PROJ_TRACER_READY` en `ctl->flags`, y `prevPos = pos`. Solo la llaman `Bullet_Create` y
/// `Pellet_Create`, y el port dibuja la trazadora de las balas y los perdigones
/// ([`app::con_trazadora`]). Que el port deje `previo = pos` tras el retroceso de `WEAPON_PULL_BACK` lo
/// prueba `sim::proyectil::tests::la_bala_retrasada_nace_con_el_previo_en_su_sitio`: en las grabaciones
/// ningún arma retrocede y todas llegan con `prevPos == pos`.
#[test]
fn projectile_set_tracer() {
    let (mut n, mut retrocedidas) = (0, 0);
    for (corrida, v) in vectores("Projectile_SetTracer") {
        for l in &v.llamadas {
            let desde = l.desde.as_deref().unwrap_or("");
            assert!(
                matches!(desde, "Bullet_Create" | "Pellet_Create"),
                "{corrida} desde {desde}"
            );
            let clase = if desde == "Bullet_Create" {
                sim::proyectil::Clase::Bala
            } else {
                sim::proyectil::Clase::Perdigon
            };
            assert!(app::con_trazadora(clase));
            let colores = ["r0", "g0", "b0", "r1", "g1", "b1"].map(|a| arg(l, a) as u8);
            assert_eq!(
                [
                    [colores[0], colores[1], colores[2]],
                    [colores[3], colores[4], colores[5]]
                ],
                app::TRAZADORA,
                "{corrida} llamada {}",
                l.n
            );
            let pos = campo_fx(l, "obj.pos", false);
            if campo_fx(l, "obj.prevPos", false) != pos {
                retrocedidas += 1;
            }
            assert_eq!(
                campo_fx(l, "obj.prevPos", true),
                pos,
                "{corrida} llamada {}",
                l.n
            );
            let flags = l
                .mem
                .iter()
                .find(|m| m.nombre.ends_with(".ctl.flags"))
                .map(|m| {
                    (
                        m.antes.numero().unwrap_or(0),
                        m.despues.numero().unwrap_or(0),
                    )
                });
            let (a, d) =
                flags.unwrap_or_else(|| panic!("{corrida} llamada {}: sin ctl.flags", l.n));
            assert_eq!(d, a | 0xA0, "{corrida} llamada {}", l.n);
            n += 1;
        }
    }
    eprintln!(
        "Projectile_SetTracer: {n} llamadas iguales ({retrocedidas} con prevPos distinto de pos)"
    );
}

/// `Obj_Hurt` (LEVEL): la salud, `OBJ_DEAD` y `ST_DIED` del herido con [`sim::objetos::herir`], la que usan
/// el jugador (`Jugador::herir`) y los soldados y perros (`Enemigo::herir`). El daño de la llamada ya viene
/// escalado; el truco del daño (×4 con un jugador causante con `PL_CHEAT_DAMAGE`) no sale en las
/// grabaciones. La cuenta de bajas y aciertos y la flecha del golpe las lleva el port en sus llamadoras.
#[test]
fn obj_hurt() {
    const OBJ_PLAYER: i64 = 0x1;
    const OBJ_DEAD: i64 = 0x2000_0000;
    const ST_DIED: i64 = 0x4000;
    let (mut n, mut mueren, mut jugador, mut invulnerables) = (0, 0, 0, 0);
    for (corrida, v) in vectores("Obj_Hurt") {
        for l in &v.llamadas {
            let que = format!("{corrida} llamada {} paso {}", l.n, l.paso);
            let mut vida = campo(l, "obj.health", false) as i32;
            let invulnerable = campo(l, "obj.invulnFrames", false) as i32;
            let flags = campo(l, "obj.flags", false);
            let estado = campo(l, "obj.state", false);
            let r = sim::objetos::herir(&mut vida, invulnerable, arg(l, "damage"));
            assert_eq!(
                i64::from(vida),
                campo(l, "obj.health", true),
                "{que}: salud"
            );
            let (flags2, estado2) = (campo(l, "obj.flags", true), campo(l, "obj.state", true));
            // A cero, el que no estaba muerto (o el jugador, siempre) queda `OBJ_DEAD` con `ST_DIED`.
            let marca = r == Some(true) && (flags & OBJ_PLAYER != 0 || flags & OBJ_DEAD == 0);
            assert_eq!(
                flags2,
                if marca { flags | OBJ_DEAD } else { flags },
                "{que}: flags"
            );
            assert_eq!(
                estado2,
                if marca { estado | ST_DIED } else { estado },
                "{que}: state"
            );
            n += 1;
            mueren += usize::from(marca);
            jugador += usize::from(flags & OBJ_PLAYER != 0);
            invulnerables += usize::from(invulnerable > 0);
        }
    }
    eprintln!(
        "Obj_Hurt: {n} llamadas iguales ({jugador} al jugador, {mueren} mueren, {invulnerables} invulnerables)"
    );
}

// ---------------------------------------------------------------------------------------------------------
// Cajas de los objetos (`obj_collide.c`).

/// Un `Vec3` de 16.16 de los campos de `arg` (`pos`, `rot`…) en unidades.
fn campo_unidades(l: &Llamada, nombre: &str, despues: bool) -> [i16; 3] {
    ["x", "y", "z"].map(|c| (campo(l, &format!("{nombre}.{c}"), despues) >> 16) as i16)
}

/// Un `Vec3` de 16.16 de los campos de `arg`.
fn campo_fx(l: &Llamada, nombre: &str, despues: bool) -> Vec3Fx {
    let [x, y, z] = ["x", "y", "z"].map(|c| Fx(campo(l, &format!("{nombre}.{c}"), despues) as i32));
    Vec3Fx::new(x, y, z)
}

/// Si el objeto `arg` está escalado (`scale` distinto de 1 en algún eje): el port no escala los objetos
/// (divergencia «Sin escala de objetos»).
fn escalado(l: &Llamada, arg: &str) -> bool {
    ["x", "y", "z"]
        .iter()
        .any(|c| campo(l, &format!("{arg}.scale.{c}"), false) != 0x10000)
}

/// La caja del port ([`sim::objetos::Caja::new`]) del objeto `arg` con su posición, su giro y las
/// esquinas `boxLo`, `boxHi` que dejó `Obj_SetBoxFromPoints` (la única que pone planos, siempre sin
/// margen).
fn caja_de(l: &Llamada, arg: &str) -> sim::objetos::Caja {
    sim::objetos::Caja::new(
        campo_unidades(l, &format!("{arg}.pos"), false),
        campo_unidades(l, &format!("{arg}.rot"), false),
        campo_sv(l, &format!("{arg}.boxLo"), false),
        campo_sv(l, &format!("{arg}.boxHi"), false),
    )
}

/// `Obj_SetBoxFromPoints`: los seis planos (las palabras que escribe en `obj.planes`), la esfera
/// (`boundRadius`, `boundLocal`) y las esquinas ([`sim::objetos::Caja::new`]). Se llama siempre sin
/// margen (`pad` −1), y se comprueba.
#[test]
fn obj_set_box_from_points() {
    let (mut palabras, mut sin_cambio) = (0, 0);
    let n = sin_nivel("Obj_SetBoxFromPoints", |corrida, l| {
        assert_eq!(arg(l, "pad"), -1, "{corrida} llamada {}", l.n);
        let (a, b) = (sv(bytes(l, "av", false), 0), sv(bytes(l, "bv", false), 0));
        let c = caja_de(l, "obj");
        let c = sim::objetos::Caja::new(c.pos, c.rot, a, b);
        let ctx = format!(
            "{corrida} Obj_SetBoxFromPoints({a:?}, {b:?}) llamada {}",
            l.n
        );
        assert_eq!(campo(l, "obj.numPlanes", true), 6, "{ctx}");
        assert_eq!(
            campo(l, "obj.boundRadius", true),
            i64::from(c.radio),
            "{ctx}: radio"
        );
        assert_eq!(
            campo_sv(l, "obj.boundLocal", true),
            c.local,
            "{ctx}: boundLocal"
        );
        assert_eq!(
            (
                campo_sv(l, "obj.boxLo", true),
                campo_sv(l, "obj.boxHi", true)
            ),
            (c.lo, c.hi),
            "{ctx}: esquinas"
        );
        // `BoxPlane`: flags, nx|ny, nz|d, insideMask, insideVal, nearMask, nearVal (7 palabras).
        let base = dir(&l.antes["obj.planes"]);
        let mem: BTreeMap<u32, u32> = l
            .mem
            .iter()
            .filter_map(|m| {
                let a = u32::from_str_radix(
                    m.nombre.strip_prefix("ram:")?.split_whitespace().next()?,
                    16,
                )
                .ok()?;
                Some((a, m.despues.numero()? as u32))
            })
            .collect();
        for (i, p) in c.planos.iter().enumerate() {
            let w = |a: i16, b: i16| u32::from(a as u16) | (u32::from(b as u16) << 16);
            let port = [
                if p.suelo { 1 } else { 2 },
                w(p.n[0], p.n[1]),
                w(p.n[2], p.d),
                u32::from(p.dentro.0),
                u32::from(p.dentro.1),
                u32::from(p.cerca.0),
                u32::from(p.cerca.1),
            ];
            for (k, &v) in port.iter().enumerate() {
                match mem.get(&(base + (i * 28 + k * 4) as u32)) {
                    Some(&nat) => {
                        assert_eq!(v, nat, "{ctx}: plano {i}, palabra {k}");
                        palabras += 1;
                    }
                    None => sin_cambio += 1,
                }
            }
        }
    });
    eprintln!(
        "Obj_SetBoxFromPoints: {n} llamadas iguales ({palabras} palabras de planos, {sin_cambio} sin cambio)"
    );
}

/// `Obj_PointsToLocal`: los tres puntos en el espacio del objeto ([`sim::objetos::Caja::a_local`]).
#[test]
fn obj_points_to_local() {
    let n = sin_nivel("Obj_PointsToLocal", |corrida, l| {
        let c = caja_de(l, "obj");
        for (a, o) in [("a", "oa"), ("b", "ob"), ("c", "oc")] {
            let p = sv(bytes(l, a, false), 0);
            assert_eq!(
                c.a_local(p),
                sv(bytes(l, o, true), 0),
                "{corrida} Obj_PointsToLocal({p:?}) en {:?} {:?} llamada {}",
                c.pos,
                c.rot,
                l.n
            );
        }
    });
    eprintln!("Obj_PointsToLocal: {n} llamadas iguales");
}

/// `Obj_DirToLocal`: una dirección en el espacio del objeto ([`sim::objetos::Caja::dir_local`]).
#[test]
fn obj_dir_to_local() {
    let n = sin_nivel("Obj_DirToLocal", |corrida, l| {
        let c = caja_de(l, "obj");
        let v = sv(bytes(l, "vec", false), 0);
        assert_eq!(
            c.dir_local(v),
            sv(bytes(l, "out", true), 0),
            "{corrida} Obj_DirToLocal({v:?}) llamada {}",
            l.n
        );
    });
    eprintln!("Obj_DirToLocal: {n} llamadas iguales");
}

/// `Obj_TraceLine`: el segmento contra los planos de la caja ([`sim::objetos::Caja::segmento`], la que usa
/// la mira del port, `Mundo::mira_objetos`, como `Player_UpdateAim`): si la corta y, entonces, la
/// distancia, el punto, la normal (en el mundo) y las banderas del plano. Las llamadas son de
/// `Player_UpdateAim` y de `Obj_TraceMove`; el port no usa la segunda (divergencia «Los objetos del
/// escenario»).
#[test]
fn obj_trace_line() {
    let mut cortes = 0;
    let n = sin_nivel("Obj_TraceLine", |corrida, l| {
        assert_eq!(campo(l, "obj.numPlanes", false), 6);
        assert!(
            !escalado(l, "obj"),
            "{corrida} llamada {}: objeto escalado",
            l.n
        );
        let c = caja_de(l, "obj");
        let (p0, p1) = (sv(bytes(l, "p0", false), 0), sv(bytes(l, "p1", false), 0));
        let r = c.segmento(p0, p1);
        let ctx = format!("{corrida} Obj_TraceLine({p0:?}, {p1:?}) llamada {}", l.n);
        assert_eq!(r.is_some(), vuelve(l) != 0, "{ctx}");
        if let Some(r) = r {
            cortes += 1;
            assert_eq!(r.dist, s32(bytes(l, "dist", true), 0), "{ctx}: distancia");
            assert_eq!(r.punto, sv(bytes(l, "out", true), 0), "{ctx}: punto");
            assert_eq!(r.normal, sv(bytes(l, "nrm", true), 0), "{ctx}: normal");
            assert_eq!(
                if r.suelo { 1 } else { 2 },
                s32(bytes(l, "outflags", true), 0),
                "{ctx}: banderas"
            );
        } else {
            assert_eq!(s32(bytes(l, "dist", true), 0), 0x7FFF_FFFF, "{ctx}");
        }
    });
    eprintln!("Obj_TraceLine: {n} llamadas iguales ({cortes} cortan)");
}

/// `Obj_Collide` (sin forzar: es el único modo con que se llama): el choque del cilindro de `obj` con
/// la caja de `other` ([`sim::objetos::chocar_movil`]), con la velocidad en el mundo como la gira el
/// original (con la guiñada para el jugador, con `obj.m` para el resto). Sin planos no hace nada.
#[test]
fn obj_collide() {
    let (mut sin_planos, mut con_bits, mut escalados) = (0, 0, 0);
    let n = sin_nivel("Obj_Collide", |corrida, l| {
        assert_eq!(arg(l, "force"), 0);
        let ctx = format!("{corrida} Obj_Collide llamada {} paso {}", l.n, l.paso);
        if campo(l, "other.numPlanes", false) == 0 {
            sin_planos += 1;
            assert_eq!(vuelve(l), 0, "{ctx}");
            return;
        }
        if escalado(l, "other") || escalado(l, "obj") {
            escalados += 1;
            return;
        }
        let caja = caja_de(l, "other");
        let f = |c: &str| campo(l, &format!("obj.{c}"), false) as i32;
        let mut vel = [
            f("animStepX") + (f("vel.x") >> 16),
            f("animStepY") + (f("vel.y") >> 16),
            f("animStepZ") + (f("speed").wrapping_add(f("vel.z")) >> 16),
        ]
        .map(|v| v as i16);
        if vel == [0; 3] {
            let (p, q) = (
                campo_unidades(l, "obj.pos", false),
                campo_unidades(l, "obj.prevPos", false),
            );
            vel = std::array::from_fn(|k| p[k].wrapping_sub(q[k]));
        } else {
            let m = if f("flags") & 1 != 0 {
                sim::gte::rot_yxz([0, f("rot.y") >> 16, f("rot.z") >> 16])
            } else {
                std::array::from_fn(|i| std::array::from_fn(|j| f(&format!("m.m[{i}][{j}]"))))
            };
            vel = sim::gte::girar(&m, vel).map(|v| v.clamp(-0x8000, 0x7FFF) as i16);
        }
        let mut m = sim::objetos::Movil {
            pos: campo_fx(l, "obj.pos", false),
            centro: campo_sv(l, "obj.bound", false),
            radio_limites: f("boundRadius"),
            radio_pared: f("wallRadius"),
            altura: f("height") >> 16,
            vel,
            vel_y: f("vel.y"),
            en_suelo: f("onGround") != 0,
            sobre: f("rideFlags") & 1 != 0,
        };
        let t = sim::objetos::chocar_movil(&caja, &mut m);
        let r = vuelve(l);
        con_bits += usize::from(r != 0);
        assert_eq!(i32::from(t.bits), r, "{ctx}: bits");
        assert_eq!(m.pos, campo_fx(l, "obj.pos", true), "{ctx}: posición");
        assert_eq!(m.vel_y, campo(l, "obj.vel.y", true) as i32, "{ctx}: vel.y");
        assert_eq!(
            m.en_suelo,
            campo(l, "obj.onGround", true) != 0,
            "{ctx}: en el suelo"
        );
        assert_eq!(
            m.sobre,
            campo(l, "obj.rideFlags", true) & 1 != 0,
            "{ctx}: encima"
        );
        let subida = (campo(l, "obj.move.y", true) - campo(l, "obj.move.y", false)) as i32;
        assert_eq!(t.subida, subida, "{ctx}: move.y");
        if r & 2 != 0 {
            assert_eq!(t.normal, sv(bytes(l, "outn", true), 0), "{ctx}: normal");
        }
    });
    eprintln!(
        "Obj_Collide: {n} llamadas ({sin_planos} sin planos, {escalados} con un objeto escalado, {con_bits} chocan)"
    );
}

/// `Obj_TraceMove`: el tramo del paso del proyectil (`prevPos` → `pos`, en unidades con
/// `inl_ToSV16`) contra la caja de `other` con `Obj_TraceLine`; sin planos o yendo encima, nada. El port
/// no lo hace así: para las balas en las cajas con [`sim::objetos::Caja::corte_cara`] (divergencia «Los
/// objetos del escenario»). La prueba rehace la cuenta del original con piezas del port
/// ([`sim::objetos::unidades`], [`sim::objetos::Caja::segmento`]) y cuenta en cuántas llamadas
/// `corte_cara` da lo mismo (corta o no): no compara el código del juego.
#[test]
fn obj_trace_move() {
    let (mut sin_planos, mut cortan, mut corte_igual) = (0, 0, 0);
    let n = sin_nivel("Obj_TraceMove", |corrida, l| {
        let ctx = format!("{corrida} Obj_TraceMove llamada {} paso {}", l.n, l.paso);
        let r = vuelve(l);
        if campo(l, "other.numPlanes", false) == 0 || campo(l, "obj.rideFlags", false) & 1 != 0 {
            sin_planos += 1;
            assert_eq!(r, 0, "{ctx}");
            return;
        }
        assert!(!escalado(l, "other"), "{ctx}: objeto escalado");
        let caja = caja_de(l, "other");
        let (a, b) = (
            sim::objetos::unidades(campo_fx(l, "obj.prevPos", false)),
            sim::objetos::unidades(campo_fx(l, "obj.pos", false)),
        );
        let s = caja.segmento(a, b);
        assert_eq!(s.is_some(), r != 0, "{ctx}: {a:?} → {b:?}");
        if let Some(s) = s {
            cortan += 1;
            assert_eq!(s.dist, s32(bytes(l, "dist", true), 0), "{ctx}: distancia");
            assert_eq!(s.punto, sv(bytes(l, "out", true), 0), "{ctx}: punto");
            assert_eq!(s.normal, sv(bytes(l, "normal", true), 0), "{ctx}: normal");
        }
        let c = caja.corte_cara(ancho(a), ancho(b));
        corte_igual += usize::from(c.is_some() == (r != 0));
    });
    eprintln!(
        "Obj_TraceMove: {n} llamadas iguales ({sin_planos} sin planos, {cortan} cortan; corte_cara da lo mismo en {corte_igual})"
    );
}

/// `inl_ScaleDamage`: el daño según la clase de la pieza ([`sim::proyectil::escalar`]).
#[test]
fn inl_scale_damage() {
    let mut clases = std::collections::BTreeSet::new();
    let n = sin_nivel("inl_ScaleDamage", |corrida, l| {
        let (d, z) = (arg(l, "dmg"), arg(l, "zone"));
        clases.insert(z);
        assert_eq!(
            sim::proyectil::escalar(d, z),
            vuelve(l),
            "{corrida} inl_ScaleDamage({d}, {z}) llamada {}",
            l.n
        );
    });
    eprintln!("inl_ScaleDamage: {n} llamadas iguales (clases {clases:?})");
}

// ---------------------------------------------------------------------------------------------------------
// Piezas y esferas de los objetos (`obj_collide.c`).

/// Las palabras de la RAM que cambió la llamada, por su dirección (la `ram:` del nombre de la línea
/// `mem`).
fn mem_por_dir(l: &Llamada) -> BTreeMap<u32, u32> {
    l.mem
        .iter()
        .filter_map(|m| {
            let i = m.nombre.find("ram:")?;
            let h: String = m.nombre[i + 4..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect();
            Some((
                u32::from_str_radix(&h, 16).ok()?,
                m.despues.numero()? as u32,
            ))
        })
        .collect()
}

/// Cuántas piezas tiene el objeto `arg` y un campo de la pieza `i` antes de la llamada.
fn piezas_de(l: &Llamada, arg: &str) -> usize {
    if dir(&l.antes[&format!("{arg}.parts")]) == 0 {
        return 0;
    }
    campo(l, &format!("{arg}.numParts"), false) as usize
}

fn pieza(l: &Llamada, arg: &str, i: usize, c: &str) -> i32 {
    campo(l, &format!("{arg}.parts[{i}].{c}"), false) as i32
}

/// Las piezas del objeto `arg` como las ve [`sim::rayo::piezas`].
fn piezas_rayo(l: &Llamada, arg: &str) -> Vec<sim::rayo::Pieza> {
    (0..piezas_de(l, arg))
        .map(|i| sim::rayo::Pieza {
            pos: ["vx", "vy", "vz"].map(|c| pieza(l, arg, i, &format!("pos.{c}"))),
            radio_sq: pieza(l, arg, i, "radiusSq"),
            clase: pieza(l, arg, i, "kind"),
        })
        .collect()
}

/// `Obj_RayParts` y `Obj_RayPartsFromPrev`: la primera pieza por orden que corta la recta
/// ([`sim::rayo::piezas`]). No se comparan `touched` de las piezas cortadas ni `partHitDepth`: el
/// port no los lleva (el único que lee `touched` es `Player_OnDamage` con las `PART_HIT5`, que se
/// marcan con `Obj_PartsTouch`, y `partHitDepth` no lo lee nadie).
fn rayo_piezas(nombre: &str, pos: impl Fn(&Llamada) -> Vec3Fx, arg_obj: &str) {
    let mut cortan = 0;
    let n = sin_nivel(nombre, |corrida, l| {
        let (p, d, max) = (pos(l), sv(bytes(l, "dir", false), 0), arg(l, "maxSq"));
        let r = sim::rayo::piezas(p, d, max, &piezas_rayo(l, arg_obj));
        let ctx = format!("{corrida} {nombre}({p:?}, {d:?}, {max}) llamada {}", l.n);
        assert_eq!(r.is_some(), vuelve(l) != 0, "{ctx}");
        if let Some(i) = r {
            cortan += 1;
            assert_eq!(i as i32, s32(bytes(l, "out", true), 0), "{ctx}: pieza");
        }
    });
    eprintln!("{nombre}: {n} llamadas iguales ({cortan} cortan)");
}

#[test]
fn obj_ray_parts() {
    rayo_piezas("Obj_RayParts", |l| vec3(bytes(l, "pos", false), 0), "obj");
}

#[test]
fn obj_ray_parts_from_prev() {
    rayo_piezas(
        "Obj_RayPartsFromPrev",
        |l| campo_fx(l, "obj.prevPos", false),
        "other",
    );
}

/// `Obj_TraceSphere` y `Obj_TraceFromPrev`: la recta contra la esfera de límites del objeto y la
/// distancia aproximada a su centro ([`sim::rayo::esfera`], la que usa la mira del port,
/// `Mundo::mira_objetos`, como `Player_UpdateAim`). Las balas del port no la usan contra los soldados y
/// los jugadores (`Obj_TraceFromPrev` en `Obj_CollideAll`: divergencia «Las balas contra soldados y
/// jugadores»), así que la prueba de `Obj_TraceFromPrev` solo compara la cuenta con los datos.
fn rayo_esfera(nombre: &str, pos: impl Fn(&Llamada) -> Vec3Fx, arg_obj: &str) {
    let mut cortan = 0;
    let n = sin_nivel(nombre, |corrida, l| {
        let (p, d) = (pos(l), sv(bytes(l, "dir", false), 0));
        let c = campo_sv(l, &format!("{arg_obj}.bound"), false);
        let r = campo(l, &format!("{arg_obj}.boundRadius"), false) as i32;
        let e = sim::rayo::esfera(p, c, r, d);
        let ctx = format!(
            "{corrida} {nombre}({p:?}, {c:?}, {r}, {d:?}) llamada {}",
            l.n
        );
        assert_eq!(e.is_some(), vuelve(l) != 0, "{ctx}");
        if let Some(e) = e {
            cortan += 1;
            if arg_dir(l, "dist") != 0 {
                assert_eq!(e, s32(bytes(l, "dist", true), 0), "{ctx}: distancia");
            }
        }
    });
    eprintln!("{nombre}: {n} llamadas iguales ({cortan} cortan)");
}

#[test]
fn obj_trace_sphere() {
    rayo_esfera(
        "Obj_TraceSphere",
        |l| vec3(bytes(l, "pos", false), 0),
        "obj",
    );
}

/// Los vectores de la mira (`<corrida>/mira/<nombre>.txt`, todas las llamadas, también las repetidas:
/// `oraculo_moh\t2b`, `LEEME.md`), por corrida.
fn vectores_mira(nombre: &str) -> BTreeMap<String, Vectores> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(&raiz).into_iter().flatten().flatten() {
        let d = e.path().join("mira");
        if d.join(format!("{nombre}.txt")).is_file() {
            let v = Vectores::de_carpeta(&d, nombre).unwrap();
            out.insert(e.file_name().to_string_lossy().into_owned(), v);
        }
    }
    out
}

/// Las llamadas de `vs` hechas desde `Player_UpdateAim`, por paso y en su orden.
fn desde_la_mira(vs: Option<&Vectores>) -> BTreeMap<u32, Vec<&Llamada>> {
    let mut m: BTreeMap<u32, Vec<&Llamada>> = BTreeMap::new();
    for l in vs.map_or(&[][..], |v| &v.llamadas[..]) {
        if l.desde.as_deref() == Some("Player_UpdateAim") {
            m.entry(l.paso).or_default().push(l);
        }
    }
    m
}

/// La mira del jugador (`Player_UpdateAim`, player.c:2048-2125 y level2p/player.c) con
/// [`sim::proyectil::mira_cerca`], la que usa el juego, en cada llamada que llega a mirar los objetos.
///
/// Los datos de entrada salen de las llamadas que hace esa misma llamada:
///
/// - el ojo es el `start` del primer `World_TraceLine`;
/// - el blanco del escenario es el `outHit` del primero que choca o, si ninguno de los tres tramos
///   choca, el final del tercero en unidades (`inl_ToSV`);
/// - los candidatos son los objetos a los que pregunta `Obj_TraceSphere`, en el orden de
///   `g_pObjectList`, con su esfera, su posición, sus banderas y, los del escenario, su caja.
///
/// Se compara la salida, `ctl->aim` y las marcas `PL_ON_ENEMY` y `PL_ENEMY_FAR`. Además, todo objeto del
/// escenario que la mira del nativo mira es de un tipo que la del port también mira
/// ([`sim::proyectil::se_apunta`]).
#[test]
fn mira_del_jugador() {
    const OBJ_PLAYER: i64 = 0x1;
    const OBJ_ENEMY: i64 = 0x10;
    const OBJ_DOG: i64 = 0x40;
    const OBJ_PROP: i64 = 0x400;
    const OBJ_FIXED_GUN: i64 = 0x1_0000;
    const PL_ON_ENEMY: u32 = 0x10_0000;
    const PL_SMOOTH_ZOOM: u32 = 0x20_0000;
    const PL_ANIM_NO_AIM: u32 = 0x80_0000;
    const PL_ENEMY_FAR: u32 = 0x8000_0000;
    let miras = vectores_mira("Player_UpdateAim");
    if miras.is_empty() {
        eprintln!("prueba saltada: no hay vectores de la mira");
        return;
    }
    let (trazas, esferas) = (
        vectores_mira("World_TraceLine"),
        vectores_mira("Obj_TraceSphere"),
    );
    let (mut n, mut acercan, mut marcan, mut cajas, mut jugadores, mut objetos) =
        (0, 0, 0, 0, 0, 0);
    for (corrida, v) in &miras {
        let dos = corrida.starts_with("2p");
        let wt = desde_la_mira(trazas.get(corrida));
        let esf = desde_la_mira(esferas.get(corrida));
        let mut hechas: BTreeMap<u32, usize> = BTreeMap::new();
        for l in &v.llamadas {
            let flags = campo(l, "ctl.flags", false) as u32;
            if campo(l, "ctl.zoom", false) >= 0x191 && flags & PL_SMOOTH_ZOOM == 0
                || flags & PL_ANIM_NO_AIM != 0
            {
                continue;
            }
            // Los tramos de esta llamada: el k-ésimo grupo del paso, que empieza en el ojo y sigue
            // mientras cada tramo empiece donde acabó el anterior.
            let k = hechas.entry(l.paso).or_default();
            let tramos = &wt[&l.paso];
            let mut grupos: Vec<Vec<&Llamada>> = Vec::new();
            for t in tramos {
                let sigue = grupos.last().and_then(|g| g.last()).is_some_and(|p| {
                    bytes(p, "end", false)[..12] == bytes(t, "start", false)[..12]
                });
                if sigue {
                    grupos.last_mut().unwrap().push(t);
                } else {
                    grupos.push(vec![t]);
                }
            }
            let ctx = format!("{corrida} Player_UpdateAim llamada {} paso {}", l.n, l.paso);
            let g = grupos
                .get(*k)
                .unwrap_or_else(|| panic!("{ctx}: sin sus tramos"));
            *k += 1;
            let ojo_b = &bytes(g[0], "start", false)[..12];
            let ojo = vec3(ojo_b, 0);
            let blanco: [i32; 3] = match g.iter().find(|t| vuelve(t) >= 0) {
                Some(t) => ancho(sv(bytes(t, "outHit", true), 0)),
                None => {
                    assert_eq!(g.len(), 3, "{ctx}: tramos");
                    let f = vec3(bytes(g[2], "end", false), 0);
                    [f.x.0 >> 16, f.y.0 >> 16, f.z.0 >> 16].map(|c| i32::from(c as i16))
                }
            };
            let mut cands = Vec::new();
            for c in esf.get(&l.paso).map_or(&[][..], |v| &v[..]) {
                if bytes(c, "pos", false)[..12] != *ojo_b {
                    continue;
                }
                let f = campo(c, "obj.flags", false);
                let caja = (f & (OBJ_PROP | OBJ_FIXED_GUN) != 0).then(|| {
                    assert_ne!(campo(c, "obj.numPlanes", false), 0, "{ctx}: sin planos");
                    let tipo = campo(c, "obj.type", false) as i32;
                    assert!(
                        sim::proyectil::se_apunta(tipo),
                        "{ctx}: la mira del nativo mira el tipo {tipo:#x}"
                    );
                    std::borrow::Cow::Owned(caja_de(c, "obj"))
                });
                cajas += usize::from(caja.is_some());
                jugadores += usize::from(f & OBJ_PLAYER != 0);
                objetos += 1;
                cands.push(sim::proyectil::Candidato {
                    centro: campo_sv(c, "obj.bound", false),
                    radio: campo(c, "obj.boundRadius", false) as i32,
                    pos: campo_fx(c, "obj.pos", false),
                    caja,
                    marca: f & if dos { OBJ_PLAYER } else { OBJ_ENEMY | OBJ_DOG } != 0,
                });
            }
            let (aim, marca) = sim::proyectil::mira_cerca(ojo, blanco, &cands);
            let nat = campo_fx(l, "ctl.aim", true);
            assert_eq!(
                aim.map(|c| c << 16),
                [nat.x.0, nat.y.0, nat.z.0],
                "{ctx}: ctl->aim (ojo {ojo:?}, blanco {blanco:?}, {} candidatos)",
                cands.len()
            );
            let fl = campo(l, "ctl.flags", true) as u32;
            let mut esperada = 0;
            if fl & PL_ON_ENEMY != 0 {
                esperada |= sim::jugador::bajo_mira::ENEMIGO;
            }
            if fl & PL_ENEMY_FAR != 0 {
                esperada |= sim::jugador::bajo_mira::LEJOS;
            }
            assert_eq!(marca, esperada, "{ctx}: marcas");
            n += 1;
            acercan += usize::from(aim != blanco);
            marcan += usize::from(marca != 0);
        }
        // Cada grupo de tramos del paso es de una llamada.
        for (paso, tramos) in &wt {
            let grupos = tramos
                .windows(2)
                .filter(|w| bytes(w[0], "end", false)[..12] != bytes(w[1], "start", false)[..12])
                .count()
                + 1;
            assert_eq!(
                hechas.get(paso).copied().unwrap_or(0),
                grupos,
                "{corrida} paso {paso}"
            );
        }
    }
    eprintln!(
        "Player_UpdateAim: {n} llamadas iguales ({acercan} acercan el blanco, {marcan} marcan; {objetos} objetos mirados: {cajas} con caja, {jugadores} jugadores)"
    );
    assert!(acercan > 0);
}

/// Qué objetos del escenario ve la mira ([`sim::proyectil::se_apunta`]) frente a los del nativo: cada tipo,
/// banderas (`flags`, `flags2`) de objeto del escenario (0x1770-0x177F) que sale en las trazas del nativo
/// (`<corrida>/mira/objetos.txt`, de `oraculo_moh\t2b\copiar_objetos.py`). `Player_UpdateAim`
/// (player.c:2081-2083) mira todo objeto sin `OBJ2_NO_TOUCH | OBJ2_BULLET | OBJ2_NO_AIM`; el port, si
/// `se_apunta(tipo)`. Las dos cosas deben coincidir, en los dos sentidos. Además, los que se miran deben ser
/// `OBJ_PROP` (cajas con planos, `Obj_TraceLine`), que es como el port los mira.
#[test]
fn objetos_que_ve_la_mira() {
    const OBJ_PROP: i64 = 0x400;
    const NO_MIRA: i64 = 0x2 | 0x4 | 0x200;
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return;
    };
    let mut tipos: BTreeMap<i64, bool> = BTreeMap::new();
    for e in std::fs::read_dir(&raiz).into_iter().flatten().flatten() {
        let Ok(texto) = std::fs::read_to_string(e.path().join("mira").join("objetos.txt")) else {
            continue;
        };
        for l in texto.lines().filter(|l| !l.starts_with('#')) {
            let v: Vec<i64> = l.split(' ').map(|x| x.parse().unwrap()).collect();
            let (tipo, flags, flags2) = (v[0], v[1], v[2]);
            let mira = flags2 & NO_MIRA == 0;
            assert!(
                !mira || flags & OBJ_PROP != 0,
                "{:?}: tipo {tipo:#x} se mira sin OBJ_PROP (flags {flags:#x})",
                e.file_name()
            );
            assert_eq!(
                sim::proyectil::se_apunta(tipo as i32),
                mira,
                "{:?}: tipo {tipo:#x}, flags {flags:#x}, flags2 {flags2:#x}",
                e.file_name()
            );
            tipos.insert(tipo, mira);
        }
    }
    if tipos.is_empty() {
        eprintln!("prueba saltada: no hay objetos de la mira");
        return;
    }
    eprintln!("objetos que ve la mira: {tipos:x?}");
}

/// La esfera del otro jugador en la mira de dos jugadores. El port reproduce cada grabación de dos
/// jugadores que tiene vectores de la mira: `level2p_12_1` (`2p_12_1`) y la misma con los mandos de los dos
/// jugadores cambiados (`2p_12_1_cambiada`, ver el `LEEME.md` de los vectores), para que también cambie el
/// radio del jugador 1. En cada paso en que la mira del nativo pregunta por un jugador (`Obj_TraceSphere`
/// desde `Player_UpdateAim`), el candidato de ese jugador en [`sim::Mundo::candidatos_mira`] debe llevar el
/// `boundRadius` del nativo: 200, o lo que ponga su programa del arma (`QRY_BOUND_RADIUS`,
/// anim_cmd.c:699-700).
///
/// Se compara lo que usa la mira del port en el juego: `Mundo::paso` guarda las esferas de los jugadores al
/// empezar el paso (`Mundo::esferas_jugadores`) y llama a la mira (`mirar_enemigos` y `disparos`) cuando ya
/// han corrido los programas de las armas de los dos, que son lo único que cambia `radio_limites`. Así que
/// aquí se guardan las esferas antes de `mundo.paso` y se llama a `candidatos_mira` con ellas después. En
/// el original el jugador 1 va antes que el 0 en `g_pObjectList`: el 1 ve el radio del 0 de antes de su
/// paso y el 0 ve el del 1 de después. Se cuentan los dos sentidos. El jugador mirado se empareja por la
/// posición más cercana.
#[test]
fn radio_del_otro_jugador_en_la_mira() {
    const OBJ_PLAYER: i64 = 0x1;
    let esferas = vectores_mira("Obj_TraceSphere");
    let Some(mut disco) = disco() else { return };
    let mut corridas = 0;
    // Por sentido (el 1 mira al 0, el 0 mira al 1): iguales y cuántas de ellas en un paso en que el radio
    // del mirado cambia en el port.
    let mut cuenta = [[0usize; 2]; 2];
    for (corrida, grabacion) in [
        ("2p_12_1", None),
        ("2p_12_1_cambiada", Some("level2p_12_1_cambiada.opgrab")),
    ] {
        let Some(v) = esferas.get(corrida) else {
            eprintln!("{corrida}: no hay vectores de la mira");
            continue;
        };
        let ruta = match grabacion {
            None => Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../grabaciones/oraculo/level2p_12_1.opgrab"),
            Some(f) => {
                let raiz = std::env::var_os("ORACULO_VECTORES").unwrap();
                Path::new(&raiz).join(corrida).join(f)
            }
        };
        let g = sim::Grabacion::from_bytes(&std::fs::read(&ruta).unwrap()).unwrap();
        // Las esferas de jugador que mira el nativo, por paso: posición y radio.
        let mut por_paso: BTreeMap<u32, Vec<(Vec3Fx, i64)>> = BTreeMap::new();
        for l in &v.llamadas {
            if l.desde.as_deref() == Some("Player_UpdateAim")
                && campo(l, "obj.flags", false) & OBJ_PLAYER != 0
            {
                por_paso.entry(l.paso).or_default().push((
                    campo_fx(l, "obj.pos", false),
                    campo(l, "obj.boundRadius", false),
                ));
            }
        }
        let o = &g.arranque.partida;
        let mut nivel =
            game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o.armas, o.personajes).unwrap();
        let mut mundo = game::partida::crear(&nivel, &g.arranque);
        let mut esc = game::escenario::escenario(&nivel);
        for (i, c) in g.comandos.iter().enumerate() {
            let antes = mundo.esferas_jugadores();
            mundo.paso(&esc, c);
            // El paso `i + 1` del nativo.
            for &(pos, radio) in por_paso.get(&(i as u32 + 1)).into_iter().flatten() {
                let cerca = |k: usize| {
                    let e = mundo.entidades.get(mundo.jugadores[k].entidad).unwrap();
                    let d = |a: Fx, b: Fx| (i64::from(a.0 >> 16) - i64::from(b.0 >> 16)).abs();
                    d(e.pos.x, pos.x) + d(e.pos.z, pos.z)
                };
                let k = (0..mundo.jugadores.len())
                    .min_by_key(|&k| cerca(k))
                    .unwrap();
                let otro = 1 - k;
                let ahora = mundo.esferas_jugadores()[k].unwrap();
                // El candidato del jugador `k`, con su posición de antes o de después del paso; se compara
                // su radio, que es lo que tiene dato del nativo (las posiciones difieren desde el paso 1).
                let posiciones = [antes[k].unwrap().pos, ahora.pos];
                let cand = mundo
                    .candidatos_mira(&esc, otro, &antes)
                    .into_iter()
                    .find(|c| c.caja.is_none() && posiciones.contains(&c.pos))
                    .unwrap_or_else(|| {
                        panic!(
                            "{corrida} paso {}: el jugador {k} no es candidato de la mira",
                            i + 1
                        )
                    });
                assert_eq!(
                    i64::from(cand.radio),
                    radio,
                    "{corrida} paso {}: boundRadius del jugador {k} en la mira del jugador {otro} \
                     (antes de su paso {}, después {})",
                    i + 1,
                    antes[k].unwrap().radio,
                    ahora.radio
                );
                cuenta[k][0] += 1;
                cuenta[k][1] += usize::from(antes[k].unwrap().radio != ahora.radio);
            }
            game::partida::seguir(&mut disco, &g.arranque, &mut nivel, &mut esc, &mut mundo)
                .unwrap();
        }
        corridas += 1;
    }
    if corridas == 0 {
        eprintln!("prueba saltada: no hay vectores de la mira de dos jugadores");
        return;
    }
    eprintln!(
        "radio del otro jugador en la mira: el 1 mira al 0 {} iguales ({} en pasos en que cambia), \
         el 0 mira al 1 {} iguales ({} en pasos en que cambia)",
        cuenta[0][0], cuenta[0][1], cuenta[1][0], cuenta[1][1]
    );
    assert!(cuenta[0][1] > 0);
}

#[test]
fn obj_trace_from_prev() {
    rayo_esfera(
        "Obj_TraceFromPrev",
        |l| campo_fx(l, "obj.prevPos", false),
        "other",
    );
}

/// `Obj_BoundsTouch`: si las esferas de límites se tocan ([`sim::objetos::se_tocan`]).
#[test]
fn obj_bounds_touch() {
    let mut tocan = 0;
    let n = sin_nivel("Obj_BoundsTouch", |corrida, l| {
        let (a, b) = (
            campo_sv(l, "obj.bound", false),
            campo_sv(l, "other.bound", false),
        );
        let (ra, rb) = (
            campo(l, "obj.boundRadius", false) as i32,
            campo(l, "other.boundRadius", false) as i32,
        );
        let t = sim::objetos::se_tocan(a, ra, b, rb);
        tocan += usize::from(t);
        assert_eq!(
            t,
            vuelve(l) != 0,
            "{corrida} Obj_BoundsTouch({a:?}, {ra}, {b:?}, {rb}) llamada {}",
            l.n
        );
    });
    eprintln!("Obj_BoundsTouch: {n} llamadas iguales ({tocan} se tocan)");
}

/// `Obj_SetPartKinds`: la clase, el radio y el daño de las piezas de las zonas dadas
/// ([`sim::armas::poner_piezas`], el del jugador; el de los soldados hace lo mismo con los de partida
/// de su modelo), con las piezas del vector; se compara con las palabras que cambia (`kind` +0x8,
/// `damage` +0x10, `radius` +0x34, `radiusSq` +0x38, de 0x48 bytes por pieza).
#[test]
fn obj_set_part_kinds() {
    let (mut cambian, mut sin_piezas, mut enemigos) = (0, 0, 0);
    let n = sin_nivel("Obj_SetPartKinds", |corrida, l| {
        let np = piezas_de(l, "obj");
        if np == 0 {
            sin_piezas += 1;
            assert!(l.mem.is_empty(), "{corrida} llamada {}", l.n);
            return;
        }
        let (zonas, clase, radio, dano) = (
            arg(l, "zoneMask"),
            arg(l, "kind"),
            arg(l, "newRadius"),
            arg(l, "damage"),
        );
        let partes: Vec<sim::armas::ParteJugador> = (0..np)
            .map(|i| sim::armas::ParteJugador {
                clase: pieza(l, "obj", i, "baseKind"),
                radio: pieza(l, "obj", i, "baseRadius"),
                junta: 0,
                offset: [0; 3],
                zonas: pieza(l, "obj", i, "zoneMask"),
                dano: pieza(l, "obj", i, "damage"),
                dano_base: pieza(l, "obj", i, "baseDamage"),
            })
            .collect();
        let antes: Vec<sim::armas::PiezaArma> = (0..np)
            .map(|i| sim::armas::PiezaArma {
                clase: pieza(l, "obj", i, "kind"),
                radio: pieza(l, "obj", i, "radius"),
                dano: pieza(l, "obj", i, "damage"),
                dano_base: pieza(l, "obj", i, "baseDamage"),
            })
            .collect();
        // Los soldados y los perros, con la suya (`enemigo::poner_piezas`: el radio de partida es el del
        // modelo por `ANCHO_PIEZAS`); el resto (el jugador), con la del arma.
        let tipo = campo(l, "obj.type", false);
        let mut port = antes.clone();
        if matches!(tipo, 0x1402 | 0x1405) {
            enemigos += 1;
            let ancho = sim::enemigo::ANCHO_PIEZAS;
            let modelo: Vec<sim::escenario::Parte> = partes
                .iter()
                .map(|p| {
                    assert_eq!(p.radio % ancho, 0, "{corrida} llamada {}", l.n);
                    sim::escenario::Parte {
                        clase: p.clase,
                        radio: p.radio / ancho,
                        zonas: p.zonas,
                        dano: p.dano,
                        dano_base: p.dano_base,
                    }
                })
                .collect();
            let mut piezas: Vec<[i32; 3]> =
                antes.iter().map(|p| [p.clase, p.radio, p.dano]).collect();
            sim::enemigo::poner_piezas(&mut piezas, &modelo, zonas, clase, radio, dano);
            for (q, p) in port.iter_mut().zip(&piezas) {
                (q.clase, q.radio, q.dano) = (p[0], p[1], p[2]);
            }
        } else {
            sim::armas::poner_piezas(&mut port, &partes, zonas, clase, radio, dano);
        }
        let mem = mem_por_dir(l);
        let base = dir(&l.antes["obj.parts"]);
        let ctx = format!(
            "{corrida} Obj_SetPartKinds({zonas:#x}, {clase}, {radio}, {dano}) llamada {}",
            l.n
        );
        let mut cambiadas = 0;
        for (i, (p, a)) in port.iter().zip(&antes).enumerate() {
            let rsq = |r: i32| r.wrapping_mul(r);
            let a_sq = pieza(l, "obj", i, "radiusSq");
            for (off, v, va) in [
                (0x8, p.clase, a.clase),
                (0x10, p.dano, a.dano),
                (0x34, p.radio, a.radio),
                (
                    0x38,
                    if p.radio != a.radio || radio != 0 && partes[i].zonas & zonas != 0 {
                        rsq(p.radio)
                    } else {
                        a_sq
                    },
                    a_sq,
                ),
            ] {
                let nat = mem
                    .get(&(base + (i * 0x48 + off) as u32))
                    .map_or(va, |&w| w as i32);
                assert_eq!(v, nat, "{ctx}: pieza {i} +{off:#x}");
                cambiadas += usize::from(v != va);
            }
        }
        // Todo lo que cambió en la RAM es de esas palabras.
        assert!(cambiadas <= mem.len(), "{ctx}");
        cambian += usize::from(cambiadas > 0);
    });
    eprintln!(
        "Obj_SetPartKinds: {n} llamadas iguales ({cambian} cambian piezas, {sin_piezas} sin piezas, {enemigos} de soldados y perros)"
    );
}

// ---------------------------------------------------------------------------------------------------------
// El orden de la lista de objetos (`Obj_UpdateAll`).

/// Los tipos de proyectil del nativo: cohete, granada, bala de soldado, bala del jugador, perdigón.
const PROYECTILES: [u32; 5] = [0x13F1, 0x13F3, 0x13F4, 0x13F6, 0x13F7];

/// `Obj_UpdateAll` lee el siguiente de la lista antes de actualizar un objeto, y `Projectile_Create`
/// añade el proyectil al final (`ObjList_Append`; todo lo demás entra tras la cámara). El jugador es el
/// último de los que no son proyectiles (`CreateCameraAndPlayer`), así que su bala no se mueve en el
/// paso en que nace si no había ningún proyectil en la lista. En la traza del nativo de 1_1, toda
/// bala del jugador que nace sin otro proyectil vivo nace con `pos == prevPos`; el port, con la
/// grabación del oráculo, tiene que dejarla igual en su posición de salida (`previo`).
#[test]
fn la_bala_del_jugador_no_se_mueve_al_nacer_si_es_el_ultimo() {
    let Some(mut disco) = disco() else {
        return;
    };
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let texto = std::fs::read_to_string(carpeta.join("nivel_1_1.nativo")).unwrap();
    let estados = oraculo::traza::estados(&texto).unwrap();
    // Los pasos en que nace una bala del jugador sin otro proyectil vivo en el paso anterior.
    let mut nacen = Vec::new();
    let mut vivos_antes: Vec<oraculo::comparar::ObjNativo> = Vec::new();
    for (paso, e) in &estados {
        let vivos = oraculo::comparar::objetos_nativo(e, &PROYECTILES);
        for o in &vivos {
            if o.tipo == 0x13F6 && vivos_antes.is_empty() {
                let prev = ["x", "y", "z"]
                    .map(|c| e.numero(&format!("{}.prevPos.{c}", o.region)).unwrap() as i32);
                assert_eq!(
                    o.pos, prev,
                    "nativo, paso {paso}: {} se ha movido al nacer",
                    o.region
                );
                nacen.push(*paso);
            }
        }
        vivos_antes = vivos;
    }
    assert!(!nacen.is_empty());
    let g = sim::Grabacion::from_bytes(&std::fs::read(carpeta.join("nivel_1_1.opgrab")).unwrap())
        .unwrap();
    let o = &g.arranque.partida;
    let nivel =
        game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o.armas, o.personajes).unwrap();
    let mut mundo = game::partida::crear(&nivel, &g.arranque);
    let esc = game::escenario::escenario(&nivel);
    let ultimo = nacen[nacen.len().min(4) - 1];
    let mut comprobadas = 0;
    for (paso, c) in g.comandos.iter().enumerate().take(ultimo as usize + 1) {
        let habia = !mundo.proyectiles.is_empty();
        mundo.paso(&esc, c);
        if habia {
            continue;
        }
        for p in &mundo.proyectiles {
            if matches!(p.tirador, sim::proyectil::Tirador::Jugador(0)) {
                assert_eq!(
                    p.pos,
                    p.previo,
                    "port, paso {}: la bala del jugador se ha movido al nacer",
                    paso + 1
                );
                comprobadas += 1;
            }
        }
    }
    assert!(comprobadas > 0);
    eprintln!(
        "nativo: {} balas nacen quietas en 1_1; port: {comprobadas} comprobadas",
        nacen.len()
    );
}
