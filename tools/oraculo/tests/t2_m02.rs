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
use std::path::PathBuf;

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
/// nivel, en el orden del fichero (divergencia «Se dibuja el nivel entero»): la prueba solo comprueba que el
/// escenario de las demás pruebas es el que mira el nativo.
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
