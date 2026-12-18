//! Traza por paso lógico (`--traza`): el estado del juego campo a campo, con los nombres de las tablas generadas por
//! clang (`tablas.rs`). Formato en tools/nativo/FORMATO.md.
//!
//! Se escribe al final de cada fotograma (al entrar en `Frame_Sync`, parches/n2_fotograma.txt) si cambió el paso
//! (`g_TickCount`) o apareció o desapareció el jugador. El primer bloque lleva todo; los siguientes, solo lo que cambió.

use crate::mem;
use crate::tablas::{self, Campo, Catalogo};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};

/// Globales que no entran: son del dibujo, del sonido o del arnés y cambian cada fotograma sin ser lógica (o son
/// búferes). La lista y el motivo están en FORMATO.md.
const FUERA: &[&str] = &[
    "g_SectorBuf",
    "g_PrimNext",
    "g_GteSaveStack",
    "g_GteSaveTop",
    "g_LastVSync",
    "g_DrawCtx",
    "g_VisNodes",
    "g_NumVisNodes",
    "g_VisMask0",
    "g_VisMask1",
    "g_HeapFree",
];
/// Las globales más grandes no entran (tablas de datos del nivel, búferes).
const TAM_MAX: u32 = 4096;

/// Un campo hoja dentro de una región, con su nombre completo y su desplazamiento desde el principio de la región.
#[derive(Clone)]
struct Hoja {
    nombre: String,
    off: u32,
    base: i32,
    bit: u32,
    bits: u32,
    bytes: u32,
}

pub struct Traza {
    salida: BufWriter<File>,
    previo: HashMap<String, Vec<u8>>,
    hojas: HashMap<usize, Vec<Hoja>>,
    ultimo: Option<(i32, bool)>,
}

static mut TRAZA: Option<Traza> = None;

pub fn abrir(ruta: &std::path::Path, cabecera: &str) {
    let f = File::create(ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
    let mut salida = BufWriter::new(f);
    let _ = writeln!(salida, "# traza del nativo v1 {cabecera}");
    unsafe {
        drop(std::ptr::replace(
            &raw mut TRAZA,
            Some(Traza {
                salida,
                previo: HashMap::new(),
                hojas: HashMap::new(),
                ultimo: None,
            }),
        ));
    }
}

pub fn cerrar() {
    unsafe {
        if let Some(t) = (&raw mut TRAZA).as_mut().and_then(Option::as_mut) {
            let _ = t.salida.flush();
        }
    }
}

/// Las hojas de una estructura (aplanadas también las tablas y las estructuras de dentro).
fn hojas_de(cat: &Catalogo, t: usize, base: u32, prefijo: &str, out: &mut Vec<Hoja>) {
    for c in &cat.tipos[t].campos {
        if c.alias {
            continue;
        }
        hojas_campo(cat, c, base + c.off, prefijo, out);
    }
}

fn hojas_campo(cat: &Catalogo, c: &Campo, base: u32, prefijo: &str, out: &mut Vec<Hoja>) {
    for i in 0..c.cuenta() {
        let n = unir(prefijo, &c.nombre(i));
        let off = base + i * c.tam;
        if c.base == tablas::REG {
            if c.sub >= 0 {
                hojas_de(cat, c.sub as usize, off, &n, out);
            }
        } else if c.base != tablas::VOID {
            out.push(Hoja {
                nombre: n,
                off,
                base: c.base,
                bit: c.bit,
                bits: c.bits,
                bytes: tablas::bytes_de(c),
            });
        }
    }
}

/// `a.b`, o `a[3]` si `b` es un índice (las globales que son tablas tienen el nombre vacío).
pub fn unir(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else if b.is_empty() || b.starts_with('[') {
        format!("{a}{b}")
    } else {
        format!("{a}.{b}")
    }
}

/// Una región que se vuelca: nombre, dirección, tamaño y hojas (relativas a la dirección).
struct Region {
    nombre: String,
    dir: u32,
    tam: u32,
    hojas: Vec<Hoja>,
}

/// Lo que hay que saber del estado para nombrar punteros.
pub struct Objetos {
    /// (inicio, fin, handle) de cada objeto de la lista, ordenados.
    pub rangos: Vec<(u32, u32, u32)>,
}

impl Objetos {
    pub fn de_ahora(cat: &Catalogo) -> Objetos {
        let mut rangos = Vec::new();
        if !cat.tiene_obj() {
            return Objetos { rangos };
        }
        let tam = cat.tipos[cat.tipo("Obj")].tam;
        let h = cat.campo("Obj", "handle");
        for p in lista(cat) {
            rangos.push((p, p + tam, mem::r32(p + h)));
        }
        rangos.sort();
        Objetos { rangos }
    }

    pub fn puntero(&self, cat: &Catalogo, v: u32) -> String {
        if v == 0 {
            return "0".into();
        }
        if let Some(f) = cat.funcion(v) {
            return format!("&{}", f.nombre);
        }
        let i = self.rangos.partition_point(|r| r.0 <= v);
        if i > 0 {
            let (a, b, h) = self.rangos[i - 1];
            if v < b {
                return if v == a {
                    format!("obj[{h:08X}]")
                } else {
                    format!("obj[{h:08X}]+0x{:X}", v - a)
                };
            }
        }
        if (mem::RAM..mem::RAM + mem::RAM_TAM).contains(&v) {
            return format!("ram:{v:08X}");
        }
        if (mem::SCRATCH..mem::SCRATCH + 0x400).contains(&v) {
            return format!("scratch:{v:08X}");
        }
        format!("x86:{v:08X}")
    }
}

/// Recorre `g_pObjectList` por `next` (con tope, por si la lista se rompe).
pub fn lista(cat: &Catalogo) -> impl Iterator<Item = u32> {
    let g = cat.global("g_pObjectList").map_or(0, |g| g.dir);
    let next = if cat.tiene_obj() {
        cat.campo("Obj", "next")
    } else {
        0
    };
    let mut p = if g != 0 { mem::r32(g) } else { 0 };
    let mut n = 0;
    std::iter::from_fn(move || {
        if p == 0 || n > 4096 || !(mem::RAM..mem::RAM + mem::RAM_TAM).contains(&p) {
            return None;
        }
        let r = p;
        p = mem::r32(p + next);
        n += 1;
        Some(r)
    })
}

/// Prefijos de `onUpdate` que no son el de su creadora: en LEVEL2P, `Pickup_Create` pone `Powerup_Update` o
/// `Powerup_UpdateFalling` (level2p/pickup.c:49 y :71), y luego corren `Powerup_UpdateHidden` y los demás: su `ctl` es
/// el `PickupCtl` de `Pickup_Create`.
const OTRO_PREFIJO: &[(&str, &str)] = &[("Powerup", "Pickup")];

/// La estructura del `ctl` de un objeto: la de la creadora de su `onUpdate` (`Player_Update` -> `PlayerCtl`).
pub fn tipo_ctl(cat: &Catalogo, obj: u32) -> Option<usize> {
    let f = cat.funcion(mem::r32(obj + cat.campo("Obj", "onUpdate")))?;
    let pre = f.nombre.split('_').next()?;
    let pre = OTRO_PREFIJO
        .iter()
        .find(|(a, _)| *a == pre)
        .map_or(pre, |(_, b)| b);
    cat.clases_ctl
        .get(pre)
        .copied()
        .or_else(|| cat.por_nombre.get(&format!("{pre}Ctl")).copied())
}

impl Traza {
    fn hojas_tipo(&mut self, cat: &Catalogo, t: usize) -> Vec<Hoja> {
        self.hojas
            .entry(t)
            .or_insert_with(|| {
                let mut v = Vec::new();
                hojas_de(cat, t, 0, "", &mut v);
                v
            })
            .clone()
    }

    fn regiones(&mut self, cat: &Catalogo) -> Vec<Region> {
        let mut r = Vec::new();
        for g in &cat.globales {
            let tam = g.campo.tam * g.campo.cuenta();
            if tam == 0 || tam > TAM_MAX || FUERA.contains(&g.nombre.as_str()) {
                continue;
            }
            let mut hojas = Vec::new();
            let mut c = g.campo.clone();
            c.ruta = String::new();
            hojas_campo(cat, &c, 0, "", &mut hojas);
            r.push(Region {
                nombre: format!("g.{}", g.nombre),
                dir: g.dir,
                tam,
                hojas,
            });
        }
        if !cat.tiene_obj() {
            return r;
        }
        let t_obj = cat.tipo("Obj");
        let tam_obj = cat.tipos[t_obj].tam;
        let ctl = cat.campo("Obj", "ctl");
        let jugador = cat.global("g_pPlayerObj").map_or(0, |g| mem::r32(g.dir));
        if jugador != 0 {
            r.push(Region {
                nombre: "jugador.obj".into(),
                dir: jugador,
                tam: tam_obj,
                hojas: self.hojas_tipo(cat, t_obj),
            });
            let t = cat.tipo("PlayerCtl");
            r.push(Region {
                nombre: "jugador.ctl".into(),
                dir: mem::r32(jugador + ctl),
                tam: cat.tipos[t].tam,
                hojas: self.hojas_tipo(cat, t),
            });
        }
        let h = cat.campo("Obj", "handle");
        let objetos: Vec<u32> = lista(cat).filter(|&o| o != jugador).collect();
        for o in objetos {
            let nombre = format!("obj[{:08X}]", mem::r32(o + h));
            r.push(Region {
                nombre: nombre.clone(),
                dir: o,
                tam: tam_obj,
                hojas: self.hojas_tipo(cat, t_obj),
            });
            let c = mem::r32(o + ctl);
            if c != 0
                && let Some(t) = tipo_ctl(cat, o)
            {
                r.push(Region {
                    nombre: format!("{nombre}.ctl"),
                    dir: c,
                    tam: cat.tipos[t].tam,
                    hojas: self.hojas_tipo(cat, t),
                });
            }
        }
        // Entidades de la escena (el estado de los guiones y los disparadores).
        let escena = cat.global("g_pSceneObj").map_or(0, |g| mem::r32(g.dir));
        if escena != 0 {
            let sc = mem::r32(escena + ctl);
            if sc != 0 {
                let lista = mem::r32(sc + cat.campo("SceneCtl", "entityList"));
                let n = mem::r32(sc + cat.campo("SceneCtl", "numEntities")) as i32;
                let t = cat.tipo("Entity");
                let tam = cat.tipos[t].tam;
                if lista != 0 {
                    let hojas = self.hojas_tipo(cat, t);
                    for i in 0..n.clamp(0, 4096) as u32 {
                        r.push(Region {
                            nombre: format!("ent[{i}]"),
                            dir: lista + i * tam,
                            tam,
                            hojas: hojas.clone(),
                        });
                    }
                }
            }
        }
        r
    }

    fn paso(&mut self, tick: i32, semilla: u32) {
        let cat = tablas::cat();
        let objs = Objetos::de_ahora(cat);
        let fmt = |v: u32| objs.puntero(cat, v);
        let mut lineas = Vec::new();
        lineas.push(format!("@ {tick}"));
        lineas.push(format!("rand.semilla={semilla}"));
        let regiones = self.regiones(cat);
        let mut vistas = std::collections::HashSet::new();
        for reg in &regiones {
            vistas.insert(reg.nombre.clone());
            let ahora = unsafe {
                std::slice::from_raw_parts(reg.dir as usize as *const u8, reg.tam as usize)
            }
            .to_vec();
            let antes = self.previo.get(&reg.nombre);
            if antes.is_some_and(|a| *a == ahora) {
                continue;
            }
            if antes.is_none() && !reg.nombre.starts_with("g.") {
                lineas.push(format!("+ {}", reg.nombre));
            }
            for hj in &reg.hojas {
                let (a, b) = (hj.off as usize, (hj.off + hj.bytes) as usize);
                let cambia = match antes {
                    None => true,
                    Some(p) => {
                        if hj.bits > 0 {
                            let v = |s: &[u8]| {
                                let mut x = 0u64;
                                for (k, &y) in s[a..b].iter().enumerate() {
                                    x |= (y as u64) << (8 * k);
                                }
                                (x >> hj.bit) & ((1u64 << hj.bits) - 1)
                            };
                            v(p) != v(&ahora)
                        } else {
                            p[a..b] != ahora[a..b]
                        }
                    }
                };
                if cambia {
                    let val = tablas::texto(hj.base, reg.dir + hj.off, hj.bit, hj.bits, &fmt);
                    lineas.push(format!("{}={val}", unir(&reg.nombre, &hj.nombre)));
                }
            }
            self.previo.insert(reg.nombre.clone(), ahora);
        }
        let mut idas: Vec<String> = self
            .previo
            .keys()
            .filter(|k| !vistas.contains(*k))
            .cloned()
            .collect();
        idas.sort();
        for k in idas {
            self.previo.remove(&k);
            lineas.push(format!("- {k}"));
        }
        for l in lineas {
            let _ = writeln!(self.salida, "{l}");
        }
    }
}

unsafe extern "C" {
    fn nat_tick() -> i32;
    fn nat_semilla_rand() -> u32;
}

/// Fin de un fotograma: un bloque de la traza si cambió el paso o el jugador.
pub fn fin_fotograma() {
    let t = unsafe { (&raw mut TRAZA).as_mut().and_then(Option::as_mut) };
    let Some(t) = t else { return };
    let cat = tablas::cat();
    let tick = unsafe { nat_tick() };
    let jugador = cat
        .global("g_pPlayerObj")
        .is_some_and(|g| mem::r32(g.dir) != 0);
    if t.ultimo == Some((tick, jugador)) {
        return;
    }
    t.ultimo = Some((tick, jugador));
    let semilla = unsafe { nat_semilla_rand() };
    t.paso(tick, semilla);
}
