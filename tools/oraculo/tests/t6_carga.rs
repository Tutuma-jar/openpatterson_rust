//! Tanda T6 (M05, carga): las funciones que reubican y montan lo que se lee del `.BSD` de un nivel
//! (`load_scene.c`, `spawn.c`), `AlignUp` (`script.c`) y `Obj_SetBoundsFromBox` (`prop.c`) frente a los vectores
//! del nativo del decomp (`tools/nativo --vectores`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t6c`, una
//! subcarpeta por grabación con los `<función>.txt`, con todas las líneas `mem` de cada llamada; su `LEEME.md` dice
//! cómo se hacen). Sin la variable o sin el disco (`OPENPATTERSON_DISC`, de donde sale el `.BSD`), las pruebas se
//! saltan con un aviso.
//!
//! Las funciones de reubicación pasan desplazamientos del archivo a punteros; el port no reubica: su parser
//! (`assets::bsd`, el que usa `game::nivel::cargar`) deja índices en las tablas de la escena o el contenido leído.
//! Cada prueba toma del nativo cada puntero que deja la función (de los campos `despues` y de las líneas `mem`, que
//! deben estar todas explicadas) y lo compara con lo del port: un puntero dentro de una tabla, como índice
//! (`(puntero − tabla) / tamaño`); uno a datos del archivo, por lo que hay en el `.BSD` en ese sitio
//! (`puntero − escena`, que es donde lo lee el C tras reubicar). Lo demás que la llamada ve del registro
//! (campos que no cambia y que el port también lee) se compara con lo que da el parser.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use assets::bsd::{Bsd, ClassExt, Entity, ObjDef, SECTOR, SkinPoly};
use oraculo::vectores::{Llamada, Valor, Vectores};

// ---------------------------------------------------------------------------------------------------------
// Vectores, disco y niveles.

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`): el nombre de la carpeta (la grabación) y la
/// carpeta del archivo.
fn vectores(nombre: &str) -> Vec<(String, PathBuf)> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        for sub in [d.join("vectores"), d.clone()] {
            if sub.join(format!("{nombre}.txt")).is_file() {
                out.push((d.file_name().unwrap().to_string_lossy().into_owned(), sub));
                break;
            }
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

fn leer(dir: &Path, nombre: &str) -> Vectores {
    Vectores::de_carpeta(dir, nombre).unwrap()
}

/// Un `.BSD` leído como lo lee el juego (`Bsd::parse`, sin la herencia entre `ObjDef`, que `LoadScene` hace
/// después de reubicar) y sus bytes desde `SceneDef` (el sector 1), que es lo que el juego carga en memoria.
struct Escena {
    bsd: Bsd,
    datos: Vec<u8>,
}

/// Lo que se usa de un nivel.
struct Carga {
    /// El nivel como lo carga el juego (`game::nivel::cargar`).
    nivel: game::nivel::Nivel,
    /// Su `.BSD`.
    escena: Escena,
    /// En un mapa de partida, los `.BSD` de los personajes y de las armas que añade `LoadExtraObjDefs`.
    extras: Vec<(String, Escena)>,
}

type Disco = disc::Disc<std::io::BufReader<std::fs::File>>;

fn escena(d: &mut Disco, ruta: &str) -> Result<Escena, String> {
    let bytes = d.read_file(ruta).map_err(|e| format!("{ruta}: {e}"))?;
    let bsd = Bsd::parse(&bytes).map_err(|e| format!("{ruta}: {e}"))?;
    Ok(Escena {
        bsd,
        datos: bytes[SECTOR..].to_vec(),
    })
}

/// Las opciones de partida de una corrida (juego de armas y personajes), de su grabación
/// (`grabaciones/oraculo/<corrida>.opgrab`, o `nivel_<corrida>`): son las que eligen los `.BSD` de personajes y
/// armas que carga LEVEL2P.
fn opciones(corrida: &str) -> sim::grabacion::OpcionesPartida {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let p = [
        format!("{corrida}.opgrab"),
        format!("nivel_{corrida}.opgrab"),
    ]
    .into_iter()
    .map(|n| dir.join(n))
    .find(|p| p.is_file())
    .unwrap_or_else(|| panic!("no está la grabación de {corrida}"));
    let g = sim::grabacion::Grabacion::from_bytes(&std::fs::read(&p).unwrap()).unwrap();
    g.arranque.partida
}

/// El nivel de una corrida (`1_1`, `apuntar_1_1`), cargado una vez por proceso para cada nivel y opciones.
fn carga(corrida: &str) -> Arc<Carga> {
    type Cargas = Mutex<HashMap<(String, u8, [u8; 2]), Arc<Carga>>>;
    static CARGAS: OnceLock<Cargas> = OnceLock::new();
    let partes: Vec<&str> = corrida.split('_').collect();
    let id = partes[partes.len().saturating_sub(2)..].join("_");
    let o = opciones(corrida);
    let k = (id.clone(), o.armas, o.personajes);
    let m = CARGAS.get_or_init(Default::default);
    if let Some(c) = m.lock().unwrap().get(&k) {
        return c.clone();
    }
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let nivel =
        game::nivel::cargar_con(&mut d, &id, o.armas, o.personajes).expect("cargar el nivel");
    let (ms, lv) = id.split_once('_').unwrap();
    let escena_nivel = escena(&mut d, &format!("DATA\\MSN{ms}\\LVL{lv}\\{id}.BSD")).unwrap();
    let mut extras = Vec::new();
    if nivel.partida {
        // Los de `LoadScene` (LEVEL2P): los dos personajes y el juego de armas.
        let t = &nivel.tablas2p;
        let pj = |k: u8| {
            t.char_files
                .get(usize::from(k))
                .or(t.char_files.first())
                .cloned()
                .unwrap_or_default()
        };
        let w = t
            .weapon_sets
            .get(usize::from(o.armas))
            .or(t.weapon_sets.first())
            .cloned()
            .unwrap_or_default();
        for r in [
            format!("{}{}_p1.BSD", t.players_dir, pj(o.personajes[0])),
            format!("{}{}_p2.BSD", t.players_dir, pj(o.personajes[1])),
            format!("{}{w}.BSD", t.weapons_dir),
        ] {
            let e = escena(&mut d, &r).unwrap();
            extras.push((r, e));
        }
    }
    let c = Arc::new(Carga {
        nivel,
        escena: escena_nivel,
        extras,
    });
    m.lock().unwrap().insert(k, c.clone());
    c
}

// ---------------------------------------------------------------------------------------------------------
// La cuenta.

#[derive(Default)]
struct Cuenta {
    hechas: usize,
    saltadas: BTreeMap<&'static str, usize>,
    /// Corridas con alguna llamada comparada.
    corridas: BTreeSet<String>,
    fallos: Vec<String>,
}

impl Cuenta {
    fn cerrar(self, nombre: &str, hay: bool) {
        eprintln!(
            "{nombre}: {} llamadas comparadas en {} grabaciones; saltadas {:?}",
            self.hechas,
            self.corridas.len(),
            self.saltadas
        );
        let n = std::env::var("ORACULO_FALLOS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        for f in self.fallos.iter().take(n) {
            eprintln!("  {f}");
        }
        assert!(
            self.fallos.is_empty(),
            "{nombre}: {} llamadas distintas del nativo; la primera: {}",
            self.fallos.len(),
            self.fallos[0]
        );
        if hay {
            assert!(self.hechas > 0, "{nombre}: ninguna llamada comparada");
        }
    }
}

/// Una corrida: su nombre y la carpeta de sus vectores (para leer otros archivos de la misma grabación).
struct Corrida<'a> {
    nombre: &'a str,
    dir: &'a Path,
}

/// Las llamadas de `nombre` en todas las corridas; `f` da las diferencias o el motivo para dejar la llamada fuera.
fn por_llamada(nombre: &str, f: impl Fn(&Corrida, &Llamada) -> Result<Vec<String>, &'static str>) {
    let todas = vectores(nombre);
    let mut cuenta = Cuenta::default();
    for (corrida, dir) in &todas {
        let v = leer(dir, nombre);
        let c = Corrida {
            nombre: corrida,
            dir,
        };
        for l in &v.llamadas {
            match f(&c, l) {
                Ok(d) if d.is_empty() => {
                    cuenta.hechas += 1;
                    cuenta.corridas.insert(corrida.clone());
                }
                Ok(d) => {
                    cuenta.corridas.insert(corrida.clone());
                    cuenta.fallos.push(format!(
                        "{corrida} llamada {} (paso {}): {}",
                        l.n,
                        l.paso,
                        d.join("; ")
                    ))
                }
                Err(m) => *cuenta.saltadas.entry(m).or_default() += 1,
            }
        }
    }
    cuenta.cerrar(nombre, !todas.is_empty());
}

fn dif<T: PartialEq + std::fmt::Debug>(d: &mut Vec<String>, k: &str, port: T, nat: T) {
    if port != nat {
        d.push(format!("{k}: port {port:?}, nativo {nat:?}"));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Lectura de los vectores.

/// Una dirección del nativo: un número (`x86:…` y los de la memoria sin nombre) o `ram:XXXXXXXX`.
fn dir(v: &Valor) -> Option<u32> {
    match v {
        Valor::Numero(n) => Some(*n as u32),
        Valor::Puntero(t) => u32::from_str_radix(t.strip_prefix("ram:")?, 16).ok(),
        Valor::Funcion(_) => None,
    }
}

/// La dirección de una línea `mem` (`ram:XXXXXXXX` o `nombre (ram:XXXXXXXX)`).
fn mem_dir(nombre: &str) -> Option<u32> {
    let h = match nombre.strip_prefix("ram:") {
        Some(h) => h,
        None => nombre.rsplit_once("(ram:")?.1.strip_suffix(')')?,
    };
    u32::from_str_radix(h, 16).ok()
}

/// Los cambios de memoria de una llamada por dirección: antes y después.
fn mem(l: &Llamada) -> BTreeMap<u32, (u32, u32)> {
    l.mem
        .iter()
        .filter_map(|m| Some((mem_dir(&m.nombre)?, (dir(&m.antes)?, dir(&m.despues)?))))
        .collect()
}

/// Los campos de la estructura a la que apunta `arg` (sin `arg.` delante): antes, o antes con los que cambiaron.
struct Est(BTreeMap<String, Valor>);

impl Est {
    fn de(l: &Llamada, arg: &str, despues: bool) -> Self {
        let pre = format!("{arg}.");
        let mut m: BTreeMap<String, Valor> = l
            .antes
            .iter()
            .filter_map(|(k, v)| Some((k.strip_prefix(&pre)?.to_string(), v.clone())))
            .collect();
        if despues {
            for (k, v) in &l.despues {
                if let Some(k) = k.strip_prefix(&pre) {
                    m.insert(k.into(), v.clone());
                }
            }
        }
        Self(m)
    }

    fn n(&self, k: &str) -> Result<i64, String> {
        self.0
            .get(k)
            .and_then(Valor::numero)
            .ok_or_else(|| format!("falta el campo {k}"))
    }

    fn d(&self, k: &str) -> Result<u32, String> {
        self.0
            .get(k)
            .and_then(dir)
            .ok_or_else(|| format!("falta el puntero {k}"))
    }
}

/// Las palabras de `*def.anims[k].cmds=` (en hexadecimal; una sola sin letras se lee como número decimal).
fn palabras(v: &Valor) -> Option<Vec<u32>> {
    match v {
        Valor::Numero(n) => Some(vec![u32::from_str_radix(&n.to_string(), 16).ok()?]),
        Valor::Puntero(t) => t
            .split_whitespace()
            .map(|w| u32::from_str_radix(w, 16).ok())
            .collect(),
        Valor::Funcion(_) => None,
    }
}

fn arg_dir(l: &Llamada, k: &str) -> Result<u32, String> {
    l.arg(k)
        .and_then(|a| dir(&a.valor))
        .ok_or_else(|| format!("falta el argumento {k}"))
}

/// Los bytes del `.BSD` desde `SceneDef`.
struct Datos<'a>(&'a [u8]);

impl Datos<'_> {
    fn b(&self, o: usize, n: usize) -> Result<&[u8], String> {
        self.0
            .get(o..o.checked_add(n).ok_or("desbordado")?)
            .ok_or_else(|| format!("0x{o:X}+{n} fuera del archivo"))
    }
    fn u8(&self, o: usize) -> Result<u8, String> {
        Ok(self.b(o, 1)?[0])
    }
    fn u16(&self, o: usize) -> Result<u16, String> {
        let b = self.b(o, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i16(&self, o: usize) -> Result<i16, String> {
        Ok(self.u16(o)? as i16)
    }
    fn u32(&self, o: usize) -> Result<u32, String> {
        let b = self.b(o, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&self, o: usize) -> Result<i32, String> {
        Ok(self.u32(o)? as i32)
    }
    fn svec(&self, o: usize) -> Result<[i16; 4], String> {
        Ok([
            self.i16(o)?,
            self.i16(o + 2)?,
            self.i16(o + 4)?,
            self.i16(o + 6)?,
        ])
    }
    fn svecs(&self, o: usize, n: usize) -> Result<Vec<[i16; 4]>, String> {
        (0..n).map(|i| self.svec(o + i * 8)).collect()
    }
    fn u32s(&self, o: usize, n: usize) -> Result<Vec<u32>, String> {
        (0..n).map(|i| self.u32(o + i * 4)).collect()
    }
    /// Una lista con su número delante (`s32` y las palabras).
    fn contada(&self, o: usize) -> Result<Vec<u32>, String> {
        let n = usize::try_from(self.i32(o)?).map_err(|_| format!("cuenta negativa en 0x{o:X}"))?;
        self.u32s(o + 4, n)
    }
}

/// Del nativo al archivo: el desplazamiento de `a` desde la escena `s`.
fn off(a: u32, s: u32) -> usize {
    a.wrapping_sub(s) as usize
}

/// La escena del nivel en la memoria del nativo (`g_pScene`): el `scene` de la llamada a `SceneDef_RelocBones` desde
/// `LoadScene` de la misma grabación. Los punteros a datos del `.BSD` menos ella dan el sitio en el archivo.
fn escena_nativo(dir: &Path) -> u32 {
    static ESCENAS: OnceLock<Mutex<HashMap<PathBuf, u32>>> = OnceLock::new();
    let m = ESCENAS.get_or_init(Default::default);
    if let Some(s) = m.lock().unwrap().get(dir) {
        return *s;
    }
    let v = leer(dir, "SceneDef_RelocBones");
    let s = v
        .llamadas
        .iter()
        .find(|l| l.desde.as_deref() == Some("LoadScene"))
        .and_then(|l| arg_dir(l, "scene").ok())
        .expect("SceneDef_RelocBones desde LoadScene");
    m.lock().unwrap().insert(dir.into(), s);
    s
}

/// `g_pEntityData` (el principio de las definiciones de entidad en la memoria del nativo) de la misma grabación,
/// de la llamada a `Scene_InitEntities`.
fn datos_entidades_nativo(carpeta: &Path) -> Option<u32> {
    static DATOS: OnceLock<Mutex<HashMap<PathBuf, Option<u32>>>> = OnceLock::new();
    let m = DATOS.get_or_init(Default::default);
    if let Some(s) = m.lock().unwrap().get(carpeta) {
        return *s;
    }
    let v = leer(carpeta, "Scene_InitEntities");
    let s = v.llamadas.first().and_then(|l| {
        l.mem
            .iter()
            .find(|m| m.nombre.starts_with("g_pEntityData"))
            .and_then(|m| dir(&m.despues))
    });
    m.lock().unwrap().insert(carpeta.into(), s);
    s
}

/// Los ids de las `ObjDef` que reubica `ObjDef_Relocate` con la escena `s` en una grabación, por su número en la
/// escena: lo que distingue dos `.BSD` de armas con las mismas secciones.
fn ids_nativo(carpeta: &Path, s: u32) -> Vec<(usize, u32)> {
    type Ids = Mutex<HashMap<(PathBuf, u32), Vec<(usize, u32)>>>;
    static IDS: OnceLock<Ids> = OnceLock::new();
    let m = IDS.get_or_init(Default::default);
    let k = (carpeta.to_path_buf(), s);
    if let Some(v) = m.lock().unwrap().get(&k) {
        return v.clone();
    }
    let v: Vec<(usize, u32)> = leer(carpeta, "ObjDef_Relocate")
        .llamadas
        .iter()
        .filter(|l| arg_dir(l, "sdef").ok() == Some(s))
        .filter_map(|l| {
            let rel = arg_dir(l, "def").ok()?.wrapping_sub(s) as usize;
            let id = Est::de(l, "def", false).n("id").ok()? as u32;
            Some((rel.checked_sub(0x5A8)? / 0x100, id))
        })
        .collect();
    m.lock().unwrap().insert(k, v.clone());
    v
}

/// La escena del port de una llamada que recibe la `SceneDef` en `arg`: la del nivel (desde `LoadScene`) o, desde
/// `LoadExtraObjDefs`, el `.BSD` de personajes o armas cuyas secciones (sitio y tamaño) son las de la llamada y cuyas
/// `ObjDef` tienen los ids de las que el nativo reubica con esa escena (todo, entradas de la llamada).
fn escena_de<'a>(
    c: &'a Carga,
    carpeta: &Path,
    l: &Llamada,
    arg: &str,
) -> Result<&'a Escena, String> {
    match l.desde.as_deref() {
        Some("LoadScene") => Ok(&c.escena),
        Some("LoadExtraObjDefs") => {
            let s = arg_dir(l, arg)?;
            let e = Est::de(l, arg, false);
            let firma = |sec: &assets::bsd::Sections| {
                let p = |o: Option<usize>| o.map_or(0, |o| o as u32);
                [
                    p(sec.anims),
                    sec.num_anims as u32,
                    p(sec.anim_keys),
                    sec.num_anim_keys as u32,
                    p(sec.anim_data),
                    sec.anim_data_size as u32,
                    p(sec.bones),
                    sec.num_bones as u32,
                    p(sec.skin_meshes),
                    sec.num_skin_meshes as u32,
                    p(sec.skin_polys),
                    sec.num_skin_polys as u32,
                    p(sec.skin_vert_sets),
                    sec.num_skin_vert_sets as u32,
                    p(sec.skin_vert_groups),
                    sec.num_skin_vert_groups as u32,
                    p(sec.skin_verts),
                    sec.num_skin_verts as u32,
                ]
            };
            let pt = |k: &str| -> Result<u32, String> {
                let v = e.d(k)?;
                Ok(if v == 0 { 0 } else { v.wrapping_sub(s) })
            };
            let n = |k: &str| -> Result<u32, String> { Ok(e.n(k)? as u32) };
            let nat = [
                pt("anims")?,
                n("numAnims")?,
                pt("animKeys")?,
                n("numAnimKeys")?,
                pt("animData")?,
                n("animDataSize")?,
                pt("bones")?,
                n("numBones")?,
                pt("skinMeshes")?,
                n("numSkinMeshes")?,
                pt("skinPolys")?,
                n("numSkinPolys")?,
                pt("skinVertSets")?,
                n("numSkinVertSets")?,
                pt("skinVertGroups")?,
                n("numSkinVertGroups")?,
                pt("skinVerts")?,
                n("skinVertsSize")?,
            ];
            let ids = ids_nativo(carpeta, s);
            let cand: Vec<&(String, Escena)> = c
                .extras
                .iter()
                .filter(|(_, x)| firma(&x.bsd.scene.sections) == nat)
                .filter(|(_, x)| {
                    ids.iter()
                        .all(|&(i, id)| x.bsd.obj_defs.get(i).map(|d| d.id) == Some(id))
                })
                .collect();
            match cand.as_slice() {
                [(_, x)] => Ok(x),
                [] => Err(format!(
                    "ningún .BSD de personajes o armas con las secciones {nat:?} y los ids {ids:?}"
                )),
                v => {
                    // Iguales en todo lo que se compara: vale cualquiera.
                    let (_, x) = v[0];
                    if v.iter().all(|(_, y)| y.datos == x.datos) {
                        Ok(x)
                    } else {
                        Err(format!(
                            "varios .BSD con las secciones y los ids de la llamada: {:?}",
                            v.iter().map(|(n, _)| n).collect::<Vec<_>>()
                        ))
                    }
                }
            }
        }
        d => Err(format!("llamada desde {d:?}")),
    }
}

// ---------------------------------------------------------------------------------------------------------
// SceneDef_Reloc*: las tablas de la escena.

/// Lo que dejó una de las `SceneDef_Reloc*` en la tabla `tabla` (de `num` entradas de `tam` bytes): por cada
/// entrada y cada campo de `campos`, el índice al que apunta en la tabla `destino` (de `tam_destino` bytes por
/// entrada), o `None` si queda nulo (`RELOC_OR_NULL`, −1 en el archivo). Las líneas `mem` que no son esos campos
/// van como diferencias.
struct Reubicada {
    /// La escena en la memoria del nativo.
    s: u32,
    n: usize,
    /// Del nativo: la tabla y el destino.
    tabla: u32,
    destino: u32,
    /// Por entrada, el índice de cada campo.
    indices: Vec<Vec<Option<usize>>>,
}

fn reubicada(
    l: &Llamada,
    (tabla, num, tam): (&str, &str, usize),
    campos: &[usize],
    (destino, tam_destino): (&str, usize),
    d: &mut Vec<String>,
) -> Result<Reubicada, String> {
    let s = arg_dir(l, "scene")?;
    let e = Est::de(l, "scene", false);
    let t = e.d(tabla)?;
    let dst = e.d(destino)?;
    let n = e.n(num)? as usize;
    let mut m = mem(l);
    let mut indices = vec![vec![None; campos.len()]; n];
    for (i, fila) in indices.iter_mut().enumerate() {
        for (k, &c) in campos.iter().enumerate() {
            let a = t.wrapping_add((i * tam + c) as u32);
            let Some((antes, despues)) = m.remove(&a) else {
                d.push(format!("{tabla}[{i}]+0x{c:X}: el nativo no lo cambia"));
                continue;
            };
            if despues == 0 {
                if antes != u32::MAX {
                    d.push(format!("{tabla}[{i}]+0x{c:X}: nulo desde 0x{antes:X}"));
                }
                continue;
            }
            let o = despues.wrapping_sub(dst) as usize;
            if antes as usize != o {
                d.push(format!(
                    "{tabla}[{i}]+0x{c:X}: 0x{antes:X} pasa a {destino}+0x{o:X}"
                ));
            }
            if o % tam_destino != 0 {
                d.push(format!(
                    "{tabla}[{i}]+0x{c:X}: {destino}+0x{o:X} no es una entrada"
                ));
            }
            fila[k] = Some(o / tam_destino);
        }
    }
    for (a, (x, y)) in m {
        d.push(format!("cambio no explicado ram:{a:08X}: {x} -> {y}"));
    }
    Ok(Reubicada {
        s,
        n,
        tabla: t,
        destino: dst,
        indices,
    })
}

#[test]
fn scene_def_reloc_anims() {
    // `anims[i].frames` (+4) pasa a puntero a `animKeys`: el port da el índice del primer fotograma.
    por_llamada("SceneDef_RelocAnims", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("anims", "numAnims", 8),
            &[4],
            ("animKeys", 0x14),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        dif(&mut d, "número", esc.bsd.anims.len(), r.n);
        for (i, a) in esc.bsd.anims.iter().enumerate().take(r.n) {
            dif(
                &mut d,
                &format!("anims[{i}].frames"),
                a.first_key,
                r.indices[i][0],
            );
        }
        Ok(d)
    });
}

#[test]
fn scene_def_reloc_anim_keys() {
    // `animKeys[i].quats` (+0x10) pasa a puntero a `animData`: el port da los cuaterniones desempaquetados, que han de
    // ser los de las palabras que hay en el archivo donde apunta el nativo (`numJoints` del fotograma, +0xF).
    por_llamada("SceneDef_RelocAnimKeys", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("animKeys", "numAnimKeys", 0x14),
            &[0x10],
            ("animData", 1),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        let datos = Datos(&esc.datos);
        dif(&mut d, "número", esc.bsd.anim_keys.len(), r.n);
        for (i, k) in esc.bsd.anim_keys.iter().enumerate().take(r.n) {
            let nat = match r.indices[i][0] {
                None => None,
                Some(o) => {
                    let nj = match datos.u8(off(r.tabla, r.s) + i * 0x14 + 0xF) {
                        Ok(n) => n as usize,
                        Err(e) => return Ok(vec![e]),
                    };
                    let w = datos.u32s(off(r.destino, r.s) + o, assets::bsd::packed_words(nj));
                    match w {
                        Ok(w) => Some(assets::bsd::unpack_quats(&w, nj)),
                        Err(e) => return Ok(vec![e]),
                    }
                }
            };
            if k.quats != nat {
                d.push(format!(
                    "animKeys[{i}].quats: port {:?}, nativo {:?}",
                    k.quats.as_ref().map(|q| q.len()),
                    r.indices[i][0]
                ));
            }
        }
        Ok(d)
    });
}

#[test]
fn scene_def_reloc_bones() {
    // `bones[i].child` (+0xC) y `sibling` (+0x10) pasan a punteros a otros huesos: el port da sus índices.
    por_llamada("SceneDef_RelocBones", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("bones", "numBones", 0x14),
            &[0xC, 0x10],
            ("bones", 0x14),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        dif(&mut d, "número", esc.bsd.bones.len(), r.n);
        for (i, b) in esc.bsd.bones.iter().enumerate().take(r.n) {
            dif(
                &mut d,
                &format!("bones[{i}].child"),
                b.child,
                r.indices[i][0],
            );
            dif(
                &mut d,
                &format!("bones[{i}].sibling"),
                b.sibling,
                r.indices[i][1],
            );
        }
        Ok(d)
    });
}

/// Un `SkinPoly` del port en los 0x1C bytes de la estructura del C (`level.h:44`).
fn skin_poly_bytes(p: &SkinPoly) -> Vec<u8> {
    let mut b = Vec::with_capacity(0x1C);
    for c in p.colors {
        b.extend(c.to_le_bytes());
    }
    b.extend(p.uv[0]);
    b.extend(p.clut.to_le_bytes());
    b.extend(p.uv[1]);
    b.extend(p.tpage.to_le_bytes());
    b.extend(p.uv[2]);
    for v in p.verts {
        b.extend(v);
    }
    b
}

#[test]
fn scene_def_reloc_skin_meshes() {
    // `skinMeshes[i].polys` (+0) pasa a puntero a `skinPolys`: los polígonos del port han de ser los `numPolys` (+4)
    // que hay en el archivo desde ahí.
    por_llamada("SceneDef_RelocSkinMeshes", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("skinMeshes", "numSkinMeshes", 8),
            &[0],
            ("skinPolys", 0x1C),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        let datos = Datos(&esc.datos);
        dif(&mut d, "número", esc.bsd.skin_meshes.len(), r.n);
        for (i, m) in esc.bsd.skin_meshes.iter().enumerate().take(r.n) {
            let Some(k) = r.indices[i][0] else {
                dif(
                    &mut d,
                    &format!("skinMeshes[{i}]: polígonos"),
                    m.polys.len(),
                    0,
                );
                continue;
            };
            let n = match datos.i32(off(r.tabla, r.s) + i * 8 + 4) {
                Ok(n) => n.max(0) as usize,
                Err(e) => return Ok(vec![e]),
            };
            dif(
                &mut d,
                &format!("skinMeshes[{i}]: polígonos"),
                m.polys.len(),
                n,
            );
            for (j, p) in m.polys.iter().enumerate().take(n) {
                match datos.b(off(r.destino, r.s) + (k + j) * 0x1C, 0x1C) {
                    Ok(b) if b == skin_poly_bytes(p).as_slice() => {}
                    Ok(b) => d.push(format!(
                        "skinMeshes[{i}].polys[{j}]: port {:02X?}, archivo {b:02X?}",
                        skin_poly_bytes(p)
                    )),
                    Err(e) => d.push(e),
                }
            }
        }
        Ok(d)
    });
}

/// Los vértices del grupo `g` de `skinVertGroups` según el archivo: el desplazamiento de +0 (−1 ninguno) en
/// `skinVerts` y el número de +4.
fn grupo_archivo(
    datos: &Datos,
    grupos: usize,
    verts: usize,
    g: usize,
) -> Result<Vec<[i16; 4]>, String> {
    let o = datos.i32(grupos + g * 8)?;
    let n = datos.i32(grupos + g * 8 + 4)?.max(0) as usize;
    if o == -1 {
        return Ok(Vec::new());
    }
    datos.svecs(verts + o as usize, n)
}

#[test]
fn scene_def_reloc_skin_vert_sets() {
    // `skinVertSets[i].groups` (+0) pasa a puntero a `skinVertGroups`: el port ha de dar los `numGroups` (+4) grupos
    // desde ahí, cada uno con los vértices que dice el archivo.
    por_llamada("SceneDef_RelocSkinVertSets", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("skinVertSets", "numSkinVertSets", 8),
            &[0],
            ("skinVertGroups", 8),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        let datos = Datos(&esc.datos);
        let verts = match Est::de(l, "scene", false).d("skinVerts") {
            Ok(v) => off(v, r.s),
            Err(e) => return Ok(vec![e]),
        };
        dif(&mut d, "número", esc.bsd.skin_vert_sets.len(), r.n);
        for (i, set) in esc.bsd.skin_vert_sets.iter().enumerate().take(r.n) {
            let Some(k) = r.indices[i][0] else {
                dif(
                    &mut d,
                    &format!("skinVertSets[{i}]: grupos"),
                    set.groups.len(),
                    0,
                );
                continue;
            };
            let n = match datos.i32(off(r.tabla, r.s) + i * 8 + 4) {
                Ok(n) => n.max(0) as usize,
                Err(e) => return Ok(vec![e]),
            };
            dif(
                &mut d,
                &format!("skinVertSets[{i}]: grupos"),
                set.groups.len(),
                n,
            );
            for (j, g) in set.groups.iter().enumerate().take(n) {
                match grupo_archivo(&datos, off(r.destino, r.s), verts, k + j) {
                    Ok(v) if &v == g => {}
                    Ok(v) => d.push(format!(
                        "skinVertSets[{i}].groups[{j}]: port {} vértices, archivo {} (grupo {})",
                        g.len(),
                        v.len(),
                        k + j
                    )),
                    Err(e) => d.push(e),
                }
            }
        }
        Ok(d)
    });
}

#[test]
fn scene_def_reloc_skin_vert_groups() {
    // `skinVertGroups[g].verts` (+0) pasa a puntero a `skinVerts`. El port guarda los grupos dentro de cada
    // conjunto (`skinVertSets[i]`, del `numGroups` del archivo): el grupo j del conjunto i, el `k + j` de la tabla,
    // ha de traer los `numVerts` (+4) vértices desde donde apunta el nativo. Los grupos que ningún conjunto nombra
    // no los guarda el port (no los alcanza nada); se cuentan.
    let sueltos = std::sync::atomic::AtomicUsize::new(0);
    por_llamada("SceneDef_RelocSkinVertGroups", |c, l| {
        let carga = carga(c.nombre);
        let esc = match escena_de(&carga, c.dir, l, "scene") {
            Ok(e) => e,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        let r = match reubicada(
            l,
            ("skinVertGroups", "numSkinVertGroups", 8),
            &[0],
            ("skinVerts", 8),
            &mut d,
        ) {
            Ok(r) => r,
            Err(e) => return Ok(vec![e]),
        };
        let datos = Datos(&esc.datos);
        let e = Est::de(l, "scene", false);
        let (sets, nsets) = match (e.d("skinVertSets"), e.n("numSkinVertSets")) {
            (Ok(s), Ok(n)) => (off(s, r.s), n as usize),
            _ => return Ok(vec!["faltan skinVertSets".into()]),
        };
        let mut vistos = vec![false; r.n];
        dif(&mut d, "conjuntos", esc.bsd.skin_vert_sets.len(), nsets);
        for (i, set) in esc.bsd.skin_vert_sets.iter().enumerate().take(nsets) {
            let (o, n) = match (datos.i32(sets + i * 8), datos.i32(sets + i * 8 + 4)) {
                (Ok(o), Ok(n)) => (o, n.max(0) as usize),
                _ => return Ok(vec!["skinVertSets fuera del archivo".into()]),
            };
            if o == -1 {
                continue;
            }
            for (j, g) in set.groups.iter().enumerate().take(n) {
                let k = o as usize / 8 + j;
                if k >= r.n {
                    d.push(format!("skinVertSets[{i}].groups[{j}]: grupo {k} fuera"));
                    continue;
                }
                vistos[k] = true;
                let nv = match datos.i32(off(r.tabla, r.s) + k * 8 + 4) {
                    Ok(n) => n.max(0) as usize,
                    Err(e) => return Ok(vec![e]),
                };
                let nat = match r.indices[k][0] {
                    None => Ok(Vec::new()),
                    Some(v) => datos.svecs(off(r.destino, r.s) + v * 8, nv),
                };
                match nat {
                    Ok(v) if &v == g => {}
                    Ok(v) => d.push(format!(
                        "grupo {k} (skinVertSets[{i}].groups[{j}]): port {} vértices, nativo {} desde {:?}",
                        g.len(),
                        v.len(),
                        r.indices[k][0]
                    )),
                    Err(e) => d.push(e),
                }
            }
        }
        sueltos.fetch_add(
            vistos.iter().filter(|v| !**v).count(),
            std::sync::atomic::Ordering::Relaxed,
        );
        Ok(d)
    });
    eprintln!(
        "SceneDef_RelocSkinVertGroups: {} grupos sin conjunto (no los guarda el port)",
        sueltos.into_inner()
    );
}

// ---------------------------------------------------------------------------------------------------------
// ObjDef_Relocate.

/// Un `MeshTri` (`level.h:1530`) del port frente a sus 0x10 bytes del archivo.
fn tri_igual(t: &assets::bsd::MeshTri, b: &[u8]) -> bool {
    let h = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let v = u32::from_le_bytes([b[0xC], b[0xD], b[0xE], b[0xF]]);
    t.uv == [[b[0], b[1]], [b[4], b[5]], [b[8], b[9]]]
        && t.clut == h(2)
        && t.tpage == h(6)
        && t.verts == [0, 10, 20].map(|s| (v >> s & 0x3FF) as u16)
        && t.top_bits == (v >> 30) as u8
}

/// Un `AnimTrigger` del port frente a sus 0x3C bytes del archivo (15 palabras: `flags` … `scriptNone`, la orden).
fn disparador_palabras(t: &assets::bsd::AnimTrigger) -> Vec<u32> {
    let mut w = vec![
        t.flags as u32,
        t.mode as u32,
        t.buttons,
        t.edge as u32,
        t.state_all as u32,
        t.state_none as u32,
        t.request_all as u32,
        t.request_none as u32,
        t.script_all as u32,
        t.script_none as u32,
    ];
    w.extend(t.op);
    w
}

/// Los campos de un `ObjDef` que `ObjDef_Relocate` no cambia (sin `ObjDef_RelocVerts`, que solo corre con
/// `vertFile`), frente a los del port. Las tablas de `SVECTOR` (`corners`, `throwPoint`) no las escribe el nativo.
fn objdef_campos(d: &mut Vec<String>, e: &Est, p: &ObjDef) -> Result<(), String> {
    let mut c = |k: &str, port: i64| -> Result<(), String> {
        dif(d, k, port, e.n(k)?);
        Ok(())
    };
    c("id", i64::from(p.id as i32))?;
    c("unused20", i64::from(p.unused20))?;
    c("unused28", i64::from(p.unused28))?;
    for (i, k) in ["vx", "vy", "vz", "pad"].iter().enumerate() {
        c(&format!("extent.{k}"), i64::from(p.extent[i]))?;
    }
    c("height", i64::from(p.height))?;
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        c(&format!("scale.{k}"), i64::from(p.scale[i]))?;
    }
    c("soundBank", i64::from(p.sound_bank))?;
    c("throwJoint", i64::from(p.throw_joint))?;
    c("throwJoint2", i64::from(p.throw_joint2))?;
    c("parentId", i64::from(p.parent_id.map_or(-1, |v| v as i32)))?;
    for (i, a) in p.alt_models.iter().enumerate() {
        c(&format!("altModels[{i}]"), i64::from(*a))?;
    }
    c("type", i64::from(p.kind))?;
    Ok(())
}

/// Trigger flags que el C pone a 0 (`ObjDef_RelocAnims`) y el port deja como en el archivo (no los lee nadie del
/// port: solo cuenta `triggers.len()`).
static FLAGS_SIN_BORRAR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn objdef_relocate(c: &Corrida, l: &Llamada) -> Result<Vec<String>, String> {
    let carga = carga(c.nombre);
    let esc = escena_de(&carga, c.dir, l, "sdef")?;
    let datos = Datos(&esc.datos);
    let s = arg_dir(l, "sdef")?;
    let base = arg_dir(l, "base")?;
    let dd = arg_dir(l, "def")?;
    let mut d = Vec::new();
    dif(&mut d, "base", base, s);
    let rel = dd.wrapping_sub(s) as usize;
    if rel < 0x5A8 || (rel - 0x5A8) % 0x100 != 0 {
        return Err(format!("def en escena+0x{rel:X}"));
    }
    let idx = (rel - 0x5A8) / 0x100;
    let Some(p) = esc.bsd.obj_defs.get(idx) else {
        return Err(format!("el port no tiene la ObjDef {idx}"));
    };
    let a = Est::de(l, "def", false);
    let e = Est::de(l, "def", true);
    let sd = Est::de(l, "sdef", false);
    let mut m = mem(l);
    // Las líneas dentro del `ObjDef` las explican sus campos (`despues *def.…`), que han de ser de los que se
    // comparan aquí.
    m.retain(|&x, _| x.wrapping_sub(dd) >= 0x100);
    const CAMBIAN: [&str; 18] = [
        "anim",
        "animFile",
        "skinMesh",
        "skinVerts",
        "bones",
        "triggers",
        "verts",
        "normals",
        "colors",
        "vertFile",
        "unused24",
        "tris",
        "trisColored",
        "trisFirst",
        "parts",
        "anims",
        "numAnims",
        "firstAnim",
    ];
    for k in l.despues.keys().filter_map(|k| k.strip_prefix("def.")) {
        let raiz = k.split(['[', '.']).next().unwrap_or(k);
        if !CAMBIAN.contains(&raiz) {
            d.push(format!("{k}: el nativo lo cambia y no se compara"));
        }
    }
    objdef_campos(&mut d, &a, p)?;
    let dentro = |x: u32| off(x, base);

    // anim: −1 → NULL; si no, la tabla de animaciones por número, cada una −1 → NULL o puntero a `sdef->anims`.
    let anim = e.d("anim")?;
    if anim == 0 {
        if p.anim.is_some() {
            d.push("anim: port con tabla, nativo NULL".into());
        }
    } else {
        let sanims = sd.d("anims")?;
        let n = datos.u16(dentro(anim))? as usize;
        let mut nat = Vec::with_capacity(n);
        for i in 0..n {
            let x = anim.wrapping_add(4 + 4 * i as u32);
            match m.remove(&x) {
                Some((_, 0)) => nat.push(None),
                Some((_, v)) => {
                    let o = v.wrapping_sub(sanims) as usize;
                    if o % 8 != 0 {
                        d.push(format!("anim[{i}]: anims+0x{o:X}"));
                    }
                    nat.push(Some(o / 8));
                }
                None => {
                    d.push(format!("anim[{i}]: el nativo no lo cambia"));
                    nat.push(None);
                }
            }
        }
        dif(&mut d, "anim", p.anim.clone(), Some(nat));
    }

    // Las tres de `RELOC_SECTION`: índices en las tablas de la escena.
    for (k, port, sec, tam) in [
        ("skinMesh", p.skin_mesh, "skinMeshes", 8),
        ("skinVerts", p.skin_verts, "skinVertSets", 8),
        ("bones", p.bones, "bones", 0x14),
    ] {
        let v = e.d(k)?;
        let nat = if v == 0 {
            None
        } else {
            let o = v.wrapping_sub(sd.d(sec)?) as usize;
            if o % tam != 0 {
                d.push(format!("{k}: {sec}+0x{o:X}"));
            }
            Some(o / tam)
        };
        dif(&mut d, k, port, nat);
    }

    // Disparadores: `numTriggers` de 0x3C bytes donde apunta.
    let tr = e.d("triggers")?;
    let nt = a.n("numTriggers")?.max(0) as usize;
    if tr == 0 {
        dif(&mut d, "triggers", p.triggers.len(), 0);
    } else {
        dif(&mut d, "triggers", p.triggers.len(), nt);
        for (i, t) in p.triggers.iter().enumerate().take(nt) {
            let w = datos.u32s(dentro(tr) + i * 0x3C, 15)?;
            dif(&mut d, &format!("triggers[{i}]"), disparador_palabras(t), w);
        }
    }

    // Vértices, normales y colores.
    let nv = a.n("numVerts")?.max(0) as usize;
    let nn = a.n("numNormals")?.max(0) as usize;
    let v = e.d("verts")?;
    let nat = if v == 0 {
        Vec::new()
    } else {
        datos.svecs(dentro(v), nv)?
    };
    dif(&mut d, "verts", &p.verts, &nat);
    let v = e.d("normals")?;
    let nat = if v == 0 {
        Vec::new()
    } else {
        datos.svecs(dentro(v), nn)?
    };
    dif(&mut d, "normals", &p.normals, &nat);
    let v = e.d("colors")?;
    let nat = if v == 0 {
        Vec::new()
    } else {
        datos.u32s(dentro(v), nv)?
    };
    dif(&mut d, "colors", &p.colors, &nat);

    // vertFile: ninguno en el disco; con uno, `ObjDef_RelocVerts` no se compara.
    if e.d("vertFile")? != 0 {
        d.push("vertFile: el nativo trae uno (ObjDef_RelocVerts no se compara)".into());
    } else if p.vert_file.is_some() {
        d.push("vertFile: port con archivo, nativo NULL".into());
    }

    // animFile y `ObjDef_RelocAnims`: número, primera, tabla de programas (`animFile + 8`) con sus órdenes ya
    // reubicadas, y los `flags` de los disparadores a 0.
    let af = e.d("animFile")?;
    match (&p.anim_file, af) {
        (None, 0) => dif(
            &mut d,
            "firstAnim",
            i64::from(p.first_anim),
            e.n("firstAnim")?,
        ),
        (None, _) => d.push("animFile: port NULL".into()),
        (Some(_), 0) => d.push("animFile: nativo NULL".into()),
        (Some(f), af) => {
            let n = e.n("numAnims")? as usize;
            dif(&mut d, "numAnims", f.anims.len(), n);
            dif(
                &mut d,
                "firstAnim",
                f.first_anim as i16,
                e.n("firstAnim")? as i16,
            );
            dif(&mut d, "anims", af.wrapping_add(8), e.d("anims")?);
            for (k, prog) in f.anims.iter().enumerate().take(n) {
                let pre = format!("anims[{k}]");
                dif(
                    &mut d,
                    &format!("{pre}.classes"),
                    i64::from(prog.classes),
                    e.n(&format!("{pre}.classes"))?,
                );
                dif(
                    &mut d,
                    &format!("{pre}.chance"),
                    i64::from(prog.chance),
                    e.n(&format!("{pre}.chance"))?,
                );
                dif(
                    &mut d,
                    &format!("{pre}.numCmds"),
                    prog.cmds.len() as i64,
                    e.n(&format!("{pre}.numCmds"))?,
                );
                let nat =
                    e.0.get(&format!("{pre}.cmds"))
                        .and_then(palabras)
                        .ok_or_else(|| format!("falta {pre}.cmds"))?;
                dif(&mut d, &format!("{pre}.cmds"), &prog.cmds, &nat);
                m.remove(&af.wrapping_add(8 + 0x10 * k as u32 + 0xC));
            }
            if tr != 0 {
                for (i, t) in p.triggers.iter().enumerate().take(nt) {
                    m.remove(&tr.wrapping_add(0x3C * i as u32));
                    let k = format!("triggers[{i}].flags");
                    if e.n(&k)? != 0 {
                        d.push(format!("{k}: el nativo no lo borra"));
                    } else if t.flags != 0 {
                        FLAGS_SIN_BORRAR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        }
    }

    // unused24: el desplazamiento.
    let u = e.d("unused24")?;
    dif(&mut d, "unused24", p.unused24, (u != 0).then(|| dentro(u)));

    // Las tres listas de triángulos (número y 0x10 o 4 bytes cada uno).
    for (k, port) in [("tris", &p.tris), ("trisFirst", &p.tris_first)] {
        let v = e.d(k)?;
        match (port, v) {
            (None, 0) => {}
            (Some(t), v) if v != 0 => {
                let n = datos.i32(dentro(v))?.max(0) as usize;
                dif(&mut d, k, t.len(), n);
                for (i, tri) in t.iter().enumerate().take(n) {
                    let b = datos.b(dentro(v) + 4 + i * 0x10, 0x10)?;
                    if !tri_igual(tri, b) {
                        d.push(format!("{k}[{i}]: port {tri:?}, archivo {b:02X?}"));
                    }
                }
            }
            _ => d.push(format!("{k}: port {:?}, nativo 0x{v:X}", port.is_some())),
        }
    }
    let v = e.d("trisColored")?;
    match (&p.tris_colored, v) {
        (None, 0) => {}
        (Some(t), v) if v != 0 => {
            let w = datos.contada(dentro(v))?;
            let nat: Vec<[u16; 3]> = w
                .iter()
                .map(|w| [0, 10, 20].map(|s| (w >> s & 0x3FF) as u16))
                .collect();
            dif(&mut d, "trisColored", t, &nat);
        }
        _ => d.push(format!("trisColored: nativo 0x{v:X}")),
    }

    // Piezas: `numParts` de 0x48 bytes (`ObjPart`, `level.h:2919`).
    let pt = e.d("parts")?;
    let np = a.n("numParts")?.max(0) as usize;
    if pt == 0 {
        dif(&mut d, "parts", p.parts.len(), 0);
    } else {
        dif(&mut d, "parts", p.parts.len(), np);
        for (i, q) in p.parts.iter().enumerate().take(np) {
            let o = dentro(pt) + i * 0x48;
            let b = datos.b(o, 0x48)?;
            let pre = format!("parts[{i}]");
            dif(&mut d, &format!("{pre}.raw"), q.raw.as_slice(), b);
            dif(
                &mut d,
                &format!("{pre}.zoneMask"),
                q.zone_mask,
                datos.i32(o + 4)?,
            );
            dif(&mut d, &format!("{pre}.kind"), q.kind, datos.i32(o + 8)?);
            dif(
                &mut d,
                &format!("{pre}.baseKind"),
                q.base_kind,
                datos.i32(o + 0xC)?,
            );
            dif(
                &mut d,
                &format!("{pre}.damage"),
                q.damage,
                datos.i32(o + 0x10)?,
            );
            dif(
                &mut d,
                &format!("{pre}.baseDamage"),
                q.base_damage,
                datos.i32(o + 0x14)?,
            );
            dif(
                &mut d,
                &format!("{pre}.joint0"),
                q.joint0,
                datos.u16(o + 0x1C)?,
            );
            dif(
                &mut d,
                &format!("{pre}.joint1"),
                q.joint1,
                datos.u16(o + 0x1E)?,
            );
            dif(
                &mut d,
                &format!("{pre}.baseRadius"),
                q.base_radius,
                datos.i32(o + 0x30)?,
            );
            dif(
                &mut d,
                &format!("{pre}.radius"),
                q.radius,
                datos.i32(o + 0x34)?,
            );
            dif(
                &mut d,
                &format!("{pre}.radiusSq"),
                q.radius_sq,
                datos.i32(o + 0x38)?,
            );
            dif(
                &mut d,
                &format!("{pre}.offset"),
                q.offset,
                datos.svec(o + 0x40)?,
            );
        }
    }

    for (x, (u, v)) in m {
        d.push(format!("cambio no explicado ram:{x:08X}: {u} -> {v}"));
    }
    Ok(d)
}

#[test]
fn obj_def_relocate() {
    por_llamada("ObjDef_Relocate", |c, l| {
        Ok(objdef_relocate(c, l).unwrap_or_else(|e| vec![e]))
    });
    eprintln!(
        "ObjDef_Relocate: {} disparadores con flags que el C borra y el port guarda (no los lee)",
        FLAGS_SIN_BORRAR.load(std::sync::atomic::Ordering::Relaxed)
    );
}

// ---------------------------------------------------------------------------------------------------------
// LoadPropertySets y LoadPaths.

#[test]
fn load_property_sets() {
    // `g_PropertySets`: `d[0] + 1` punteros a los conjuntos del archivo (o NULL con `d[0] == −1`). Cada conjunto del
    // port ha de estar donde apunta el nativo: el número de volúmenes, hasta el conjunto siguiente (el último, por su
    // primer byte), y los volúmenes y el byte de relleno, los del archivo ahí.
    por_llamada("LoadPropertySets", |c, l| {
        let carga = carga(c.nombre);
        let esc = &carga.escena;
        let datos = Datos(&esc.datos);
        let s = escena_nativo(c.dir);
        let f = arg_dir(l, "file").map_err(|_| "sin file")?;
        let mut d = Vec::new();
        dif(
            &mut d,
            "sección",
            esc.bsd.scene.sections.property_sets,
            Some(off(f, s)),
        );
        let Some(b) = l.bytes.get("file").filter(|b| b.len() >= 4) else {
            return Ok(vec!["faltan los bytes de file".into()]);
        };
        let n0 = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let tabla = l
            .mem
            .iter()
            .find(|m| m.nombre == "g.g_PropertySets")
            .map(|m| dir(&m.despues).unwrap_or(0))
            .unwrap_or(0);
        if n0 == -1 || tabla == 0 {
            dif(&mut d, "conjuntos", esc.bsd.property_sets.is_some(), false);
            dif(&mut d, "d[0]", n0, -1);
            return Ok(d);
        }
        let Some(sets) = &esc.bsd.property_sets else {
            return Ok(vec!["el port no tiene conjuntos".into()]);
        };
        let n = (n0 + 1) as usize;
        let m = mem(l);
        let mut ptrs = Vec::with_capacity(n);
        for i in 0..n {
            match m.get(&tabla.wrapping_add(4 * i as u32)) {
                Some(&(_, v)) => ptrs.push(v),
                None => return Ok(vec![format!("g_PropertySets[{i}]: no está en mem")]),
            }
        }
        dif(&mut d, "conjuntos", sets.len(), n);
        for (i, set) in sets.iter().enumerate().take(n) {
            let o = off(ptrs[i], s);
            let k = match ptrs.get(i + 1) {
                Some(&sig) => (sig.wrapping_sub(ptrs[i]) as usize).wrapping_sub(2) / 2,
                None => 0xFF - datos.u8(o).map_err(|_| "fuera")? as usize,
            };
            let ents: Result<Vec<i16>, String> = (0..k).map(|j| datos.i16(o + 2 + 2 * j)).collect();
            match ents {
                Ok(ents) => dif(&mut d, &format!("[{i}].ents"), &set.ents, &ents),
                Err(e) => d.push(e),
            }
            dif(&mut d, &format!("[{i}].pad"), Ok(set.pad), datos.u8(o + 1));
        }
        Ok(d)
    });
}

#[test]
fn load_paths() {
    // `g_Paths`: `g_PathCount` rutas de 8 bytes (clave, número de puntos y puntero a los puntos del archivo).
    por_llamada("LoadPaths", |c, l| {
        let carga = carga(c.nombre);
        let esc = &carga.escena;
        let datos = Datos(&esc.datos);
        let s = escena_nativo(c.dir);
        let p = arg_dir(l, "p").map_err(|_| "sin p")?;
        let mut d = Vec::new();
        dif(
            &mut d,
            "sección",
            esc.bsd.scene.sections.paths,
            Some(off(p, s)),
        );
        dif(
            &mut d,
            "vuelve",
            Some(0),
            l.vuelve.as_ref().and_then(Valor::numero),
        );
        let g = |k: &str| {
            l.mem
                .iter()
                .find(|m| m.nombre == k)
                .and_then(|m| dir(&m.despues))
        };
        let (Some(n), Some(t)) = (g("g.g_PathCount"), g("g.g_Paths")) else {
            return Ok(vec!["faltan g_PathCount o g_Paths en mem".into()]);
        };
        let n = n as usize;
        dif(&mut d, "rutas", esc.bsd.paths.len(), n);
        let m = mem(l);
        for (i, ruta) in esc.bsd.paths.iter().enumerate().take(n) {
            let (Some(&(_, w0)), Some(&(_, pts))) = (
                m.get(&t.wrapping_add(8 * i as u32)),
                m.get(&t.wrapping_add(8 * i as u32 + 4)),
            ) else {
                d.push(format!("g_Paths[{i}]: no está en mem"));
                continue;
            };
            dif(&mut d, &format!("[{i}].key"), ruta.key, w0 as u16);
            let np = (w0 >> 16) as i16;
            dif(
                &mut d,
                &format!("[{i}].numPoints"),
                ruta.points.len() as i64,
                i64::from(np),
            );
            let o = off(pts, s);
            for (j, q) in ruta.points.iter().enumerate() {
                let b = match datos.b(o + j * 0x14, 0x14) {
                    Ok(b) => b,
                    Err(e) => {
                        d.push(e);
                        break;
                    }
                };
                let pos = [0, 2, 4].map(|k| i16::from_le_bytes([b[k], b[k + 1]]));
                dif(&mut d, &format!("[{i}].points[{j}].pos"), q.pos, pos);
                dif(
                    &mut d,
                    &format!("[{i}].points[{j}].pad"),
                    q.raw.as_slice(),
                    &b[6..],
                );
            }
        }
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// Entidades.

/// Los campos que reubica `Entity_RelocBase` (`RELOC`, desde la propia definición): las cinco listas contadas y
/// `ptr50`.
const RELOC_BASE: [(usize, &str); 7] = [
    (0x38, "onEnterPlayer"),
    (0x3C, "onLeavePlayer"),
    (0x40, "onEnterOther"),
    (0x44, "onLeaveOther"),
    (0x48, "tags"),
    (0x4C, "onAction"),
    (0x50, "ptr50"),
];

/// El campo `objDefs` que reubica `Entity_RelocClass*` según la clase: +0x60 en las 2 y 6, +0x74 en la 3.
fn reloc_clase(klass: i32) -> Option<usize> {
    match klass {
        2 | 6 => Some(0x60),
        3 => Some(0x74),
        _ => None,
    }
}

/// Compara un puntero reubicado de una definición de entidad (en `o`, que pasó de `antes` a `despues`; la definición
/// está en `edef` en el nativo y en `de` en el archivo) con lo que da el port.
fn reloc_entidad(
    d: &mut Vec<String>,
    datos: &Datos,
    (de, edef): (usize, u32),
    o: usize,
    (antes, despues): (u32, u32),
    port: &Entity,
) {
    let Some(sl) = &port.def.script else {
        d.push(format!(
            "+0x{o:X}: el port no lee la clase {}",
            port.def.klass
        ));
        return;
    };
    let rel = despues.wrapping_sub(edef) as usize;
    if despues != 0 && antes as usize != rel {
        d.push(format!("+0x{o:X}: 0x{antes:X} pasa a +0x{rel:X}"));
    }
    let lista = |v: &Vec<u32>, k: &str, d: &mut Vec<String>| {
        let nat = if despues == 0 {
            Ok(Vec::new())
        } else {
            datos.contada(de + rel)
        };
        match nat {
            Ok(nat) => dif(d, k, v, &nat),
            Err(e) => d.push(format!("{k}: {e}")),
        }
    };
    match o {
        0x38 => lista(&sl.on_enter_player, "onEnterPlayer", d),
        0x3C => lista(&sl.on_leave_player, "onLeavePlayer", d),
        0x40 => lista(&sl.on_enter_other, "onEnterOther", d),
        0x44 => lista(&sl.on_leave_other, "onLeaveOther", d),
        0x48 => lista(&sl.tags, "tags", d),
        0x4C => lista(&sl.on_action, "onAction", d),
        0x50 => dif(d, "ptr50", sl.ptr50, (despues != 0).then_some(rel)),
        0x60 | 0x74 => match &sl.class {
            ClassExt::Prop { obj_defs, .. } if o == 0x60 => lista(obj_defs, "objDefs", d),
            ClassExt::Enemy { obj_defs, .. } if o == 0x74 => lista(obj_defs, "objDefs", d),
            c => d.push(format!("+0x{o:X}: el port da la clase {c:?}")),
        },
        _ => d.push(format!("+0x{o:X}: no es un campo que se reubique")),
    }
}

/// La entidad del port cuya definición está en `edef` en el nativo (por su desplazamiento desde `g_pEntityData`).
fn entidad_de<'a>(carga: &'a Carga, dir: &Path, edef: u32) -> Result<(usize, &'a Entity), String> {
    let datos = datos_entidades_nativo(dir).ok_or("sin g_pEntityData")?;
    let o = edef.wrapping_sub(datos) as usize;
    let ents = carga
        .escena
        .bsd
        .entities
        .as_ref()
        .ok_or("el port no tiene entidades")?;
    ents.list
        .iter()
        .enumerate()
        .find(|(_, e)| e.def_offset == o)
        .ok_or_else(|| format!("ninguna entidad del port con la definición en +0x{o:X}"))
}

/// Los campos de la cabecera común (`EntityDef`, `level.h:1391`) que la llamada ve, con el prefijo `pre`, frente a
/// los del port (los punteros, aparte).
fn entidad_cabecera(d: &mut Vec<String>, e: &Est, pre: &str, p: &Entity) -> Result<(), String> {
    let def = &p.def;
    let sl = def.script.as_ref().ok_or("el port no lee la cabecera")?;
    let mut c = |k: &str, port: i64| -> Result<(), String> {
        let k = format!("{pre}{k}");
        match e.n(&k) {
            Ok(v) => dif(d, &k, port, v),
            // `pad4` y `scriptFlags` solo los da el nativo con la cabecera sin prefijo.
            Err(_) if k.contains("pad4") || k.contains("scriptFlags") => {}
            Err(x) => return Err(x),
        }
        Ok(())
    };
    c("type", i64::from(def.kind as i32) & 0xFFFF_FFFF)?;
    for k in 0..8 {
        c(&format!("pad4[{k}]"), i64::from(def.raw[4 + k]))?;
    }
    c("klass", i64::from(def.klass))?;
    for (i, k) in ["vx", "vy", "vz", "pad"].iter().enumerate() {
        c(&format!("pos.{k}"), i64::from(def.pos[i]))?;
        c(&format!("rot.{k}"), i64::from(def.rot[i]))?;
    }
    for (k, f) in sl.script_flags.iter().enumerate() {
        c(&format!("scriptFlags[{k}]"), i64::from(*f))?;
    }
    c("var0", i64::from(sl.var0))?;
    for (i, k) in ["sizeX", "sizeY", "sizeZ"].iter().enumerate() {
        c(k, i64::from(sl.size[i]))?;
    }
    for (b, k) in ["var14", "var15", "var16", "respawns"].iter().enumerate() {
        c(k, i64::from(sl.bits >> b & 1))?;
    }
    c("var4", i64::from(sl.var4))?;
    c("var5", i64::from(sl.var5))?;
    c("var18", i64::from(sl.var18))?;
    c("script", i64::from(sl.script))?;
    Ok(())
}

/// `type` llega como número sin signo del nativo.
fn tipo_nativo(e: &Est, k: &str) -> Result<i64, String> {
    e.n(k).map(|v| v & 0xFFFF_FFFF)
}

/// Las líneas `mem` de una llamada que reubica campos de una definición: cada una ha de ser uno de `campos` (o un
/// cambio no explicado).
fn reloc_mem(
    d: &mut Vec<String>,
    l: &Llamada,
    edef: u32,
    campos: &[usize],
) -> BTreeMap<usize, (u32, u32)> {
    let mut out = BTreeMap::new();
    for (a, v) in mem(l) {
        let o = a.wrapping_sub(edef) as usize;
        if campos.contains(&o) {
            out.insert(o, v);
        } else {
            d.push(format!(
                "cambio no explicado ram:{a:08X}: {} -> {}",
                v.0, v.1
            ));
        }
    }
    if out.len() != l.mem.len() {
        d.push("líneas mem sin dirección".into());
    }
    out
}

fn entity_reloc_base(c: &Corrida, l: &Llamada) -> Result<Vec<String>, String> {
    let carga = carga(c.nombre);
    let s = escena_nativo(c.dir);
    let edef = arg_dir(l, "edef")?;
    let (_, p) = entidad_de(&carga, c.dir, edef)?;
    let datos = Datos(&carga.escena.datos);
    let de = off(edef, s);
    let a = Est::de(l, "edef", false);
    let e = Est::de(l, "edef", true);
    let mut d = Vec::new();
    entidad_cabecera(&mut d, &a, "", p)?;
    dif(
        &mut d,
        "type",
        i64::from(p.def.kind),
        tipo_nativo(&a, "type")?,
    );
    let m = reloc_mem(&mut d, l, edef, &RELOC_BASE.map(|(o, _)| o));
    for (o, k) in RELOC_BASE {
        let antes = a.d(k)?;
        let despues = e.d(k)?;
        if antes != 0 && m.get(&o) != Some(&(antes, despues)) {
            d.push(format!("{k}: el nativo no lo cambia en mem"));
        }
        reloc_entidad(&mut d, &datos, (de, edef), o, (antes, despues), p);
    }
    Ok(d)
}

#[test]
fn entity_reloc_base_() {
    por_llamada("Entity_RelocBase", |c, l| {
        Ok(entity_reloc_base(c, l).unwrap_or_else(|e| vec![e]))
    });
}

/// Los campos de la extensión de clase 2 o 6 (`EntityDefProp`) y de clase 3 (`EntityDefEnemy`), frente al port:
/// los que lee el parser, con su valor; los demás, con los bytes de la definición que guarda (`raw`).
fn entidad_clase(d: &mut Vec<String>, e: &Est, p: &Entity) -> Result<(), String> {
    let sl = p.def.script.as_ref().ok_or("el port no lee la clase")?;
    let raw = &p.def.raw;
    let b = |o: usize| i64::from(raw.get(o).copied().unwrap_or(0));
    let c = |d: &mut Vec<String>, k: &str, port: i64| -> Result<(), String> {
        dif(d, k, port, e.n(k)?);
        Ok(())
    };
    match &sl.class {
        ClassExt::Prop {
            offscreen,
            health,
            drop_amount,
            offscreen_frames,
            script,
            drop_kind,
            x6c,
            ..
        } => {
            c(d, "offscreen", i64::from(*offscreen))?;
            c(d, "x59", b(0x59))?;
            c(d, "x5A", b(0x5A))?;
            c(d, "x5B", b(0x5B))?;
            c(d, "health", i64::from(*health))?;
            c(d, "dropAmount", i64::from(*drop_amount))?;
            c(d, "offscreenFrames", i64::from(*offscreen_frames))?;
            c(d, "script", i64::from(*script))?;
            dif(
                d,
                "dropKind",
                i64::from(*drop_kind),
                tipo_nativo(e, "dropKind")?,
            );
            if let Some(x) = x6c {
                c(d, "x6C", i64::from(*x))?;
            }
        }
        ClassExt::Enemy {
            offscreen,
            aim_skill,
            health,
            drop_amount,
            spread,
            damage,
            offscreen_frames,
            fov,
            detect_range,
            sight_range,
            script,
            drop_kind,
            ..
        } => {
            let h = |o: usize| i64::from(i16::from_le_bytes([raw[o], raw[o + 1]]));
            c(d, "offscreen", i64::from(*offscreen))?;
            c(d, "x59", b(0x59))?;
            c(d, "x5A", b(0x5A))?;
            c(d, "aimSkill", i64::from(*aim_skill))?;
            for (k, o) in [
                ("x5C", 0x5C),
                ("x5D", 0x5D),
                ("x5E", 0x5E),
                ("x5F", 0x5F),
                ("x60", 0x60),
            ] {
                c(d, k, b(o))?;
            }
            c(d, "health", i64::from(*health))?;
            c(d, "dropAmount", i64::from(*drop_amount))?;
            c(d, "spread", i64::from(*spread))?;
            c(d, "damage", i64::from(*damage))?;
            c(d, "x65", b(0x65))?;
            c(d, "x66", b(0x66))?;
            c(d, "pad67", b(0x67))?;
            c(d, "offscreenFrames", i64::from(*offscreen_frames))?;
            c(d, "fov", i64::from(*fov))?;
            c(d, "detectRange", i64::from(*detect_range))?;
            c(d, "x6E", h(0x6E))?;
            c(d, "sightRange", i64::from(*sight_range))?;
            c(d, "pad72[0]", b(0x72))?;
            c(d, "pad72[1]", b(0x73))?;
            c(d, "script", i64::from(*script))?;
            dif(
                d,
                "dropKind",
                i64::from(*drop_kind),
                tipo_nativo(e, "dropKind")?,
            );
        }
        x => d.push(format!("el port da la clase {x:?}")),
    }
    Ok(())
}

fn entity_reloc_clase(c: &Corrida, l: &Llamada, klass: &[i32]) -> Result<Vec<String>, String> {
    let carga = carga(c.nombre);
    let s = escena_nativo(c.dir);
    let edef = arg_dir(l, "edef")?;
    let (_, p) = entidad_de(&carga, c.dir, edef)?;
    let datos = Datos(&carga.escena.datos);
    let de = off(edef, s);
    let a = Est::de(l, "edef", false);
    let e = Est::de(l, "edef", true);
    let mut d = Vec::new();
    let kn = a.n("hdr.klass")? as i32;
    if !klass.contains(&kn) {
        return Err(format!("clase {kn}"));
    }
    entidad_cabecera(&mut d, &a, "hdr.", p)?;
    entidad_clase(&mut d, &a, p)?;
    let o = reloc_clase(kn).ok_or("sin objDefs")?;
    let m = reloc_mem(&mut d, l, edef, &[o]);
    let antes = a.d("objDefs")?;
    let despues = e.d("objDefs")?;
    if antes != 0 && m.get(&o) != Some(&(antes, despues)) {
        d.push("objDefs: el nativo no lo cambia en mem".into());
    }
    reloc_entidad(&mut d, &datos, (de, edef), o, (antes, despues), p);
    Ok(d)
}

#[test]
fn entity_reloc_class2() {
    por_llamada("Entity_RelocClass2", |c, l| {
        Ok(entity_reloc_clase(c, l, &[2]).unwrap_or_else(|e| vec![e]))
    });
}

#[test]
fn entity_reloc_class3() {
    por_llamada("Entity_RelocClass3", |c, l| {
        Ok(entity_reloc_clase(c, l, &[3]).unwrap_or_else(|e| vec![e]))
    });
}

#[test]
fn entity_reloc_class6() {
    por_llamada("Entity_RelocClass6", |c, l| {
        Ok(entity_reloc_clase(c, l, &[6]).unwrap_or_else(|e| vec![e]))
    });
}

fn scene_init_entities(c: &Corrida, l: &Llamada) -> Result<Vec<String>, String> {
    let carga = carga(c.nombre);
    let esc = &carga.escena;
    let datos = Datos(&esc.datos);
    let s = escena_nativo(c.dir);
    let ctl = Est::de(l, "scene", false).d("ctl")?;
    let mut d = Vec::new();
    let vuelve = l.vuelve.as_ref().and_then(Valor::numero);
    let Some(ents) = &esc.bsd.entities else {
        dif(&mut d, "vuelve", Some(-1), vuelve);
        return Ok(d);
    };
    dif(&mut d, "vuelve", Some(0), vuelve);
    let sec = esc.bsd.scene.sections.entities.ok_or("sin sección")?;
    let mut m = mem(l);
    let gl = l
        .mem
        .iter()
        .find(|x| x.nombre.starts_with("g_pEntityData"))
        .ok_or("falta g_pEntityData")?;
    let g = dir(&gl.despues).ok_or("g_pEntityData")?;
    if let Some(a) = mem_dir(&gl.nombre) {
        m.remove(&a);
    }
    let mut campo = |o: u32| m.remove(&ctl.wrapping_add(o)).map(|x| x.1);
    let n = campo(0x10).ok_or("falta numEntities")? as usize;
    let lista = campo(0x14).ok_or("falta entityList")?;
    let data = campo(0x18).ok_or("falta entityData")?;
    dif(&mut d, "numEntities", ents.list.len(), n);
    dif(&mut d, "entityList", sec + 0x10, off(lista, s));
    dif(
        &mut d,
        "entityData",
        sec + 0x10 + 8 * ents.list.len(),
        off(data, s),
    );
    dif(&mut d, "g_pEntityData", data, g);
    // Cada `ent->def`, de desplazamiento a puntero.
    let mut defs = Vec::with_capacity(n);
    for (i, ent) in ents.list.iter().enumerate().take(n) {
        match m.remove(&lista.wrapping_add(8 * i as u32 + 4)) {
            Some((antes, despues)) => {
                let o = despues.wrapping_sub(data) as usize;
                dif(&mut d, &format!("[{i}].def"), ent.def_offset, o);
                dif(
                    &mut d,
                    &format!("[{i}].def antes"),
                    ent.def_offset,
                    antes as usize,
                );
                defs.push(despues);
            }
            None => {
                d.push(format!("[{i}].def: no está en mem"));
                defs.push(data.wrapping_add(ent.def_offset as u32));
            }
        }
    }
    // Y lo que reubican en cada definición `Entity_RelocBase` y `Entity_RelocClass*` según la clase (la del archivo,
    // +0xC): cada campo distinto de 0 ha de cambiar, y ningún otro.
    for (i, ent) in ents.list.iter().enumerate().take(n) {
        let edef = defs[i];
        let de = off(edef, s);
        let kn = datos.i32(de + 0xC)?;
        let mut campos: Vec<usize> = Vec::new();
        if (1..=6).contains(&kn) {
            campos.extend(RELOC_BASE.map(|(o, _)| o));
            campos.extend(reloc_clase(kn));
        }
        for o in campos {
            let antes = datos.u32(de + o)?;
            match m.remove(&edef.wrapping_add(o as u32)) {
                Some((u, v)) => {
                    dif(&mut d, &format!("[{i}]+0x{o:X} antes"), antes, u);
                    reloc_entidad(&mut d, &datos, (de, edef), o, (u, v), ent);
                }
                None if antes == 0 => reloc_entidad(&mut d, &datos, (de, edef), o, (0, 0), ent),
                None => d.push(format!("[{i}]+0x{o:X}: el nativo no lo cambia")),
            }
        }
    }
    for (x, (u, v)) in m {
        d.push(format!("cambio no explicado ram:{x:08X}: {u} -> {v}"));
    }
    Ok(d)
}

#[test]
fn scene_init_entities_() {
    por_llamada("Scene_InitEntities", |c, l| {
        Ok(scene_init_entities(c, l).unwrap_or_else(|e| vec![e]))
    });
}

#[test]
fn find_player_start() {
    // La entidad que devuelve (la de `ETYPE_START` con `var5` igual al número): el port da su posición y sus
    // ángulos (`Nivel::inicio`, lo que usa el juego para poner al jugador).
    por_llamada("FindPlayerStart", |c, l| {
        let carga = carga(c.nombre);
        let id = l.arg("id").and_then(|a| a.valor.numero()).ok_or("sin id")?;
        let port = carga.nivel.inicio(id as usize);
        let r = l.vuelve.as_ref().and_then(dir).ok_or("sin vuelve")?;
        if r == 0 {
            return Ok(if port.is_some() {
                vec![format!("port {port:?}, nativo NULL")]
            } else {
                Vec::new()
            });
        }
        let def = match Est::de(l, "vuelve", false).d("def") {
            Ok(v) => v,
            Err(e) => return Ok(vec![e]),
        };
        let (i, ent) = match entidad_de(&carga, c.dir, def) {
            Ok(x) => x,
            Err(e) => return Ok(vec![e]),
        };
        let mut d = Vec::new();
        // La entidad: `r` en la lista (`entityList` = `g_pEntityData` − 8·n).
        if let (Some(g), Some(ents)) = (datos_entidades_nativo(c.dir), &carga.escena.bsd.entities) {
            let lista = g.wrapping_sub(8 * ents.list.len() as u32);
            dif(&mut d, "entidad", i, r.wrapping_sub(lista) as usize / 8);
        }
        let p = &ent.def;
        dif(
            &mut d,
            "inicio",
            port,
            Some((
                [p.pos[0], p.pos[1], p.pos[2]],
                [p.rot[0], p.rot[1], p.rot[2]],
            )),
        );
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// AlignUp y Obj_SetBoundsFromBox.

#[test]
fn align_up() {
    // El port no tiene la función: en el intérprete de guiones (`sim::guion`, y el decodificador de
    // `assets::bsd::guion`) es `usize::next_multiple_of`, la expresión que se compara aquí.
    por_llamada("AlignUp", |_, l| {
        let v = l
            .arg("val")
            .and_then(|a| a.valor.numero())
            .ok_or("sin val")?;
        let a = l
            .arg("align")
            .and_then(|a| a.valor.numero())
            .ok_or("sin align")?;
        let r = l
            .vuelve
            .as_ref()
            .and_then(Valor::numero)
            .ok_or("sin vuelve")?;
        if v < 0 || a < 1 {
            return Err("val negativo o align menor que 1");
        }
        let mut d = Vec::new();
        dif(
            &mut d,
            "vuelve",
            (v as usize).next_multiple_of(a as usize) as i64,
            r,
        );
        Ok(d)
    });
}

#[test]
fn obj_set_bounds_from_box() {
    // Prop_Create, AnimProp_Create: la caja es la del modelo (`corners[0]` y `[7]`), y el port la toma de la
    // `ObjDef` con `app::limites_caja` (`personajes.rs`). BoxProp_Create la monta con el tamaño de la entidad en la pila, y
    // el port no tiene esa caja como función: se aparta por quién llama (una llamada, en 1_2).
    por_llamada("Obj_SetBoundsFromBox", |c, l| {
        if l.desde.as_deref() == Some("BoxProp_Create") {
            return Err("BoxProp_Create (la caja de la entidad)");
        }
        let carga = carga(c.nombre);
        let o = Est::de(l, "obj", false);
        let od = Est::de(l, "obj", true);
        let id = o.n("render.def.id").map_err(|_| "sin modelo")? as u32;
        let Some(def) = carga.nivel.bsd.obj_def(id) else {
            return Ok(vec![format!("el port no tiene la ObjDef {id:08X}")]);
        };
        let mut d = Vec::new();
        let svec = |k: &str| -> Option<[i16; 3]> {
            let b = l.bytes.get(k)?;
            Some([0, 2, 4].map(|i| i16::from_le_bytes([b[i], b[i + 1]])))
        };
        let c0 = def.corners[0];
        let c7 = def.corners[7];
        dif(&mut d, "lo", Some([c0[0], c0[1], c0[2]]), svec("lo"));
        dif(&mut d, "hi", Some([c7[0], c7[1], c7[2]]), svec("hi"));
        let (cen, r) = app::limites_caja(def);
        let nat = |k: &str| od.n(k).map(|v| v as f32).unwrap_or(f32::NAN);
        dif(
            &mut d,
            "boundLocal",
            [cen.x, cen.y, cen.z],
            [
                nat("boundLocal.vx"),
                nat("boundLocal.vy"),
                nat("boundLocal.vz"),
            ],
        );
        dif(&mut d, "boundRadius", r, nat("boundRadius"));
        Ok(d)
    });
}
