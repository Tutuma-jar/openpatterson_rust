//! Registro de llamadas y vectores por función, con los ganchos de `-finstrument-functions` (`c/llamadas.c`).
//!
//! - **Registro** (`--llamadas`): cuántas veces entra cada función del juego en cada paso (de un fin de fotograma al
//!   siguiente) y la cobertura total. Apagado, el gancho vuelve enseguida; ni encendido ni apagado toca el estado del
//!   juego, así que la traza no cambia (prueba `tests/nivel_1_1.rs`).
//! - **Vectores** (`--vectores lista`): de cada función de la lista, hasta N llamadas distintas (por sus argumentos y
//!   lo que apuntan). De cada una: los argumentos, leídos del marco con la firma generada por clang; las estructuras
//!   apuntadas, campo a campo; lo que cambió en la memoria del juego (RAM y scratchpad), nombrado «objeto/campo»; y el
//!   valor devuelto, que se ve con un trampolín puesto en la dirección de vuelta. Las funciones del SDK que se
//!   interpretan desde el disco pasan por `sdk_entra`/`sdk_sale` (argumentos a0-a3 y v0).
//!
//! El programa es de un hilo: el estado vive en un `static mut` y solo se toca desde los ganchos y el fin de fotograma.

use crate::mem;
use crate::tablas::{self, Catalogo};
use crate::traza::{self, Objetos};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

struct Registro {
    salida: BufWriter<File>,
    cuentas: Vec<u32>,
    tocadas: Vec<u32>,
}

struct Pendiente {
    id: usize,
    /// Número de la llamada capturada (1, 2...).
    n: u32,
    /// Lo apuntado por los argumentos antes de la llamada (para dar después solo lo que cambia).
    apuntado: Vec<String>,
    ret: u32,
    tick: i32,
    args: Vec<(String, String, u32)>,
    ram: Vec<u8>,
    scratch: Vec<u8>,
    texto: String,
    sdk: bool,
}

struct Vectores {
    objetivo: HashSet<usize>,
    max: u32,
    /// `--vectores-repetidas`: las N primeras llamadas, aunque se repitan los argumentos (para las que dependen
    /// de algo que no se ve en ellos, como `inl_Rand` de la semilla).
    repetidas: bool,
    hechos: HashMap<usize, u32>,
    vistos: HashMap<usize, HashSet<u64>>,
    dir: PathBuf,
    archivos: HashMap<usize, BufWriter<File>>,
    pila: Vec<Pendiente>,
    /// Cada copia de una función a la primera con su nombre: las `static inline` están una vez por unidad de
    /// compilación y comparten archivo, cuenta y llamadas ya vistas.
    canon: HashMap<usize, usize>,
}

impl Vectores {
    fn clave(&self, id: usize) -> usize {
        self.canon.get(&id).copied().unwrap_or(id)
    }
}

struct Estado {
    /// Dirección de la función - base -> id + 1 (0: no es una función conocida).
    tabla: Vec<u32>,
    base: u32,
    /// (dirección, id) de cada función, ordenadas: para saber en qué función cae una dirección de vuelta.
    inicios: Vec<(u32, usize)>,
    registro: Option<Registro>,
    total: Vec<u64>,
    primer_paso: Vec<i32>,
    vectores: Option<Vectores>,
    cobertura: Option<PathBuf>,
    dentro: bool,
    /// La última función del juego en la que se entró (para `NATIVO_RAND`).
    ultima: usize,
    /// `NATIVO_RAND=archivo`: una línea por cada `rand` (paso y última función del juego en la que se entró, que es
    /// quien lo llama salvo que una llamada intermedia ya haya vuelto). Diagnóstico de quién gasta el azar.
    rand: Option<BufWriter<File>>,
}

static mut ESTADO: Option<Estado> = None;

/// `--vectores-ctl`: de cada `Obj` de los vectores, también su `ctl` (`*o.ctl.<campo>`) con el tipo que le toca
/// ([`traza::tipo_ctl`]): el estado de los soldados (disparo, acoples) que no está en el `Obj`.
pub static CTL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--vectores-jugador`: en cada llamada, antes, también los campos del `Obj` del jugador (`*g_pPlayerObj.<campo>`,
/// sin sus piezas, su animación ni su `ctl`): lo que leen sin argumento las órdenes de los soldados (el lanzamiento de
/// la granada de `Enemy_SetAttachments`).
pub static JUGADOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--vectores-pasos A-B`: solo se capturan las llamadas de los pasos A a B (los dos incluidos), para llegar a las
/// que se dan tarde (la voz de alerta tras un golpe) sin llenar antes la cuenta de `--vectores-max`.
pub static DESDE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MIN);
pub static HASTA: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MAX);

/// `--vectores-mem N`: cuántas líneas `mem` se escriben como mucho por llamada (300 si no se da), para las funciones
/// de carga que reubican tablas enteras (fase T6).
pub static MEM_MAX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(300);

/// El paso de ahora cae en `--vectores-pasos`.
fn en_los_pasos() -> bool {
    let t = unsafe { nat_tick() };
    t >= DESDE.load(std::sync::atomic::Ordering::Relaxed)
        && t <= HASTA.load(std::sync::atomic::Ordering::Relaxed)
}

fn estado() -> Option<&'static mut Estado> {
    unsafe { (&raw mut ESTADO).as_mut().and_then(Option::as_mut) }
}

unsafe extern "C" {
    fn nat_tick() -> i32;
    fn nat_trampolin();
}

/// Prepara los ganchos. `llamadas`: archivo del registro por paso; `cobertura`: resumen final; `vectores`: (lista de
/// nombres, máximo por función, carpeta).
pub fn iniciar(
    llamadas: Option<PathBuf>,
    cobertura: Option<PathBuf>,
    vectores: Option<(Vec<String>, u32, PathBuf, bool)>,
) {
    if llamadas.is_none() && cobertura.is_none() && vectores.is_none() {
        return;
    }
    let cat = tablas::cat();
    let base = cat.funciones.iter().map(|f| f.dir).min().unwrap_or(0);
    let fin = cat.funciones.iter().map(|f| f.dir).max().unwrap_or(0);
    let mut tabla = vec![0u32; (fin - base + 1) as usize];
    for (&d, &i) in &cat.por_dir {
        tabla[(d - base) as usize] = i as u32 + 1;
    }
    let n = cat.funciones.len();
    let mut inicios: Vec<(u32, usize)> = cat.por_dir.iter().map(|(&d, &i)| (d, i)).collect();
    inicios.sort();
    let registro = llamadas.map(|p| {
        let f = File::create(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        Registro {
            salida: BufWriter::new(f),
            cuentas: vec![0; n],
            tocadas: Vec::new(),
        }
    });
    let vectores = vectores.map(|(nombres, max, dir, repetidas)| {
        let _ = std::fs::create_dir_all(&dir);
        let mut objetivo = HashSet::new();
        let mut canon = HashMap::new();
        for nom in &nombres {
            let mut hay = false;
            let mut primera = None;
            for (i, f) in cat.funciones.iter().enumerate() {
                if &f.nombre == nom || f.nombre.strip_prefix("psx_") == Some(nom.as_str()) {
                    objetivo.insert(i);
                    canon.insert(i, *primera.get_or_insert(i));
                    hay = true;
                }
            }
            if !hay {
                crate::registro::apunta(&format!("vectores: {nom} no está en las tablas"));
            }
        }
        Vectores {
            objetivo,
            max,
            repetidas,
            hechos: HashMap::new(),
            vistos: HashMap::new(),
            dir,
            archivos: HashMap::new(),
            pila: Vec::new(),
            canon,
        }
    });
    unsafe {
        drop(std::ptr::replace(
            &raw mut ESTADO,
            Some(Estado {
                tabla,
                base,
                inicios,
                registro,
                total: vec![0; n],
                primer_paso: vec![-1; n],
                vectores,
                cobertura,
                dentro: false,
                ultima: usize::MAX,
                rand: std::env::var_os("NATIVO_RAND").map(|p| {
                    BufWriter::new(File::create(&p).unwrap_or_else(|e| panic!("NATIVO_RAND: {e}")))
                }),
            }),
        ));
    }
}

/// Cuenta una entrada en la función `id` (registro y cobertura).
fn contar(e: &mut Estado, id: usize) {
    e.total[id] += 1;
    if e.primer_paso[id] < 0 {
        e.primer_paso[id] = unsafe { nat_tick() };
    }
    if let Some(r) = e.registro.as_mut() {
        if r.cuentas[id] == 0 {
            r.tocadas.push(id as u32);
        }
        r.cuentas[id] += 1;
    }
}

fn id_de(e: &Estado, f: u32) -> Option<usize> {
    match e.tabla.get(f.wrapping_sub(e.base) as usize) {
        Some(&id) if id > 0 => Some(id as usize - 1),
        _ => None,
    }
}

/// Gancho de entrada (`__cyg_profile_func_enter`): `marco` es el ebp de la función.
#[unsafe(no_mangle)]
pub extern "C" fn nat_entra(f: u32, sitio: u32, marco: *mut u32) {
    let Some(e) = estado() else { return };
    let Some(id) = id_de(e, f) else { return };
    contar(e, id);
    e.ultima = id;
    if e.dentro {
        return;
    }
    if let Some(v) = e.vectores.as_mut()
        && v.objetivo.contains(&id)
        && v.hechos.get(&v.clave(id)).copied().unwrap_or(0) < v.max
    {
        e.dentro = true;
        captura_entra(id, marco, sitio);
        e.dentro = false;
    }
}

/// Lee los argumentos del marco según la firma (`ret a:t b:t...`, `include/gen.h`).
fn argumentos(firma: &str, mut leer: impl FnMut(u32) -> u32) -> Vec<(String, String, u32)> {
    let mut partes = firma.split_whitespace();
    let ret = partes.next().unwrap_or("v");
    let mut slot = 0;
    let mut r = Vec::new();
    // Estructura de más de 8 bytes devuelta por valor: puntero oculto delante.
    if let Some(t) = ret.strip_prefix("r.")
        && t.rsplit('.')
            .next()
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0)
            > 8
    {
        r.push(("(vuelta)".into(), "p".into(), leer(slot)));
        slot += 1;
    }
    for p in partes {
        let (n, t) = p.split_once(':').unwrap_or((p, "u32"));
        let palabras = match t {
            "s64" | "u64" | "f64" => 2,
            _ if t.starts_with("r.") => t
                .rsplit('.')
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .unwrap_or(4)
                .div_ceil(4),
            _ => 1,
        };
        r.push((n.to_string(), t.to_string(), leer(slot)));
        slot += palabras;
    }
    r
}

#[repr(C)]
struct InfoMemoria {
    base: u32,
    base_reserva: u32,
    prot_reserva: u32,
    tam: u32,
    estado: u32,
    prot: u32,
    tipo: u32,
}

unsafe extern "system" {
    fn VirtualQuery(dir: *const u8, info: *mut InfoMemoria, tam: usize) -> usize;
}

/// Si se pueden leer `tam` bytes en `dir` sin fallar.
pub fn legible(dir: u32, tam: u32) -> bool {
    if dir < 0x10000 {
        return false;
    }
    let mut i = InfoMemoria {
        base: 0,
        base_reserva: 0,
        prot_reserva: 0,
        tam: 0,
        estado: 0,
        prot: 0,
        tipo: 0,
    };
    let n = unsafe {
        VirtualQuery(
            dir as usize as *const u8,
            &mut i,
            std::mem::size_of::<InfoMemoria>(),
        )
    };
    n != 0
        && i.estado == 0x1000
        && (i.prot & 0x66) != 0
        && (i.prot & 0x101) == 0
        && dir.wrapping_add(tam) <= i.base.wrapping_add(i.tam)
}

/// Bytes que se vuelcan de lo que apunta un puntero sin tipo de estructura (`p`, o `p.` de un tipo simple).
const BYTES_SIN_TIPO: u32 = 32;

/// Las matrices del GTE que usan las funciones de geometría: rotación (RT, 3×3 en 1.3.12), traslación (TR), luz
/// (LLM), color (LCM), fondo (BK), desplazamiento de pantalla (OFX, OFY en 16.16) y distancia (H).
pub fn gte_texto() -> String {
    crate::gte::con(|g| {
        let c = |r: u32| g.cfc2(r);
        let m = |base: u32| {
            let v = [c(base), c(base + 1), c(base + 2), c(base + 3), c(base + 4)];
            let h = |w: u32, alto: bool| if alto { (w >> 16) as i16 } else { w as i16 };
            [
                h(v[0], false),
                h(v[0], true),
                h(v[1], false),
                h(v[1], true),
                h(v[2], false),
                h(v[2], true),
                h(v[3], false),
                h(v[3], true),
                h(v[4], false),
            ]
            .map(|x| x.to_string())
            .join(",")
        };
        let t = |b: u32| format!("{},{},{}", c(b) as i32, c(b + 1) as i32, c(b + 2) as i32);
        format!(
            "rot={} tras={} luz={} color={} fondo={} ofs={},{} h={}",
            m(0),
            t(5),
            m(8),
            m(16),
            t(13),
            c(24) as i32,
            c(25) as i32,
            c(26) as u16
        )
    })
}

/// Con `--vectores-ctl`, de lo que suelta un jugador al morir en LEVEL2P (el `onTouch` es `Powerup_OnTouchDrop`), además
/// de su `PickupCtl` los campos propios de su `DropCtl` (`*o.ctl.drop.campo=`, sin el relleno ni `hPlayer`, que ya
/// salen): la munición y la ranura de cada una de sus cuatro armas, que `Player_DropPowerup` pone desde +0x24 en lugar
/// del efecto y `Powerup_OnTouchDrop` reparte (level2p/powerup.c:168 y :650).
fn drop_ctl(cat: &Catalogo, obj: u32, ctl: u32, nombre: &str, fmt: &dyn Fn(u32) -> String, out: &mut String) {
    let Some(&t) = cat.por_nombre.get("DropCtl") else {
        return;
    };
    let toca = mem::r32(obj + cat.campo("Obj", "onTouch"));
    if cat.funcion(toca).is_none_or(|f| f.nombre != "Powerup_OnTouchDrop") || !legible(ctl, cat.tipos[t].tam) {
        return;
    }
    for (n, c, off) in hojas_con_offsets(cat, t) {
        if n.starts_with("pad") || n == "hPlayer" {
            continue;
        }
        let val = tablas::texto(c.0, ctl + off, c.1, c.2, fmt);
        let _ = writeln!(out, "  *{nombre}.ctl.drop.{n}={val}");
    }
}

/// Las estructuras a las que apunta un argumento, campo a campo; de un puntero sin tipo de estructura, sus primeros
/// [`BYTES_SIN_TIPO`] bytes.
fn apuntada(cat: &Catalogo, objs: &Objetos, nombre: &str, tipo: &str, v: u32, out: &mut String) {
    let estructura = tipo
        .strip_prefix("p.")
        .and_then(|t| cat.por_nombre.get(t).copied());
    let Some(ti) = estructura else {
        if (tipo == "p" || tipo.starts_with("p.")) && v != 0 && legible(v, BYTES_SIN_TIPO) {
            let b: Vec<String> = (0..BYTES_SIN_TIPO)
                .map(|k| format!("{:02X}", mem::r8(v + k)))
                .collect();
            let _ = writeln!(out, "  *{nombre}[0..{BYTES_SIN_TIPO}]={}", b.join(" "));
        }
        return;
    };
    let tam = cat.tipos[ti].tam;
    if v == 0 || !legible(v, tam) {
        return;
    }
    let fmt = |x: u32| objs.puntero(cat, x);
    for (n, c, off) in hojas_con_offsets(cat, ti) {
        let val = tablas::texto(c.0, v + off, c.1, c.2, &fmt);
        let _ = writeln!(out, "  *{nombre}.{n}={val}");
    }
    // De un `Obj`, también sus piezas (`parts[0..numParts]`, `ObjPart`): las leen los choques entre objetos.
    if cat.tiene_obj() && ti == cat.tipo("Obj") {
        let n = u32::from(mem::r16(v + cat.campo("Obj", "numParts")));
        let p = mem::r32(v + cat.campo("Obj", "parts"));
        let tp = cat.tipo("ObjPart");
        let tam_p = cat.tipos[tp].tam;
        if p != 0 && n <= MAX_PIEZAS && legible(p, n * tam_p) {
            let hojas = hojas_con_offsets(cat, tp);
            for i in 0..n {
                for (h, c, off) in &hojas {
                    let val = tablas::texto(c.0, p + i * tam_p + off, c.1, c.2, &fmt);
                    let _ = writeln!(out, "  *{nombre}.parts[{i}].{h}={val}");
                }
            }
        }
        animacion(cat, objs, nombre, v, out);
        if CTL.load(std::sync::atomic::Ordering::Relaxed)
            && let Some(t) = traza::tipo_ctl(cat, v)
        {
            let ctl = mem::r32(v + cat.campo("Obj", "ctl"));
            if ctl != 0 && legible(ctl, cat.tipos[t].tam) {
                for (n, c, off) in hojas_con_offsets(cat, t) {
                    let val = tablas::texto(c.0, ctl + off, c.1, c.2, &fmt);
                    let _ = writeln!(out, "  *{nombre}.ctl.{n}={val}");
                    // El modelo de cada `RenderObj` del `ctl` (los acoples de los soldados): su `def.id`.
                    if n.ends_with("render.def") {
                        let def = mem::r32(ctl + off);
                        if def != 0 && legible(def, cat.tipos[cat.tipo("ObjDef")].tam) {
                            let id = mem::r32(def + cat.campo("ObjDef", "id")) as i32;
                            let _ = writeln!(out, "  *{nombre}.ctl.{n}.id={id}");
                        }
                    }
                }
                drop_ctl(cat, v, ctl, nombre, &fmt, out);
            }
        }
    }
    if Some(ti) == cat.tipo_si("ObjDef") {
        programas(cat, nombre, v, out);
    }
    if Some(ti) == cat.tipo_si("RenderObj") {
        pose_de(cat, nombre, v, out);
    }
}

/// Los campos del `Obj` del jugador (`g_pPlayerObj`), como `*g_pPlayerObj.<campo>=` ([`JUGADOR`]).
fn jugador(cat: &Catalogo, objs: &Objetos, out: &mut String) {
    let Some(g) = cat.global("g_pPlayerObj") else {
        return;
    };
    let ti = cat.tipo("Obj");
    let v = mem::r32(g.dir);
    if v == 0 || !legible(v, cat.tipos[ti].tam) {
        return;
    }
    let fmt = |x: u32| objs.puntero(cat, x);
    for (n, c, off) in hojas_con_offsets(cat, ti) {
        let val = tablas::texto(c.0, v + off, c.1, c.2, &fmt);
        let _ = writeln!(out, "  *g_pPlayerObj.{n}={val}");
    }
}

/// Cuántos cuaterniones de una pose se escriben como mucho.
const MAX_JUNTAS: u32 = 64;

/// `n` cuaterniones en `dir` como `*{pre}[i]=x,y,z,w`.
fn cuaterniones(pre: &str, dir: u32, n: u32, out: &mut String) {
    let n = n.min(MAX_JUNTAS);
    if dir == 0 || !legible(dir, 8 * n) {
        return;
    }
    for i in 0..n {
        let q = dir + 8 * i;
        let c = |k: u32| mem::r16(q + 2 * k) as i16;
        let _ = writeln!(out, "  *{pre}[{i}]={},{},{},{}", c(0), c(1), c(2), c(3));
    }
}

/// De un `RenderObj` (fase T4, `pose.c`, `matrix.c`): su modelo (`def.id`), dónde queda cada articulación
/// (`jointPos[i]`) y las poses en curso, anterior y calculada (`pose[i]`, `prevPose[i]`, `poseBuf[i]`, `numJoints`
/// cuaterniones).
fn pose_de(cat: &Catalogo, nombre: &str, v: u32, out: &mut String) {
    let def = mem::r32(v + cat.campo("RenderObj", "def"));
    if def != 0 && legible(def, cat.tipos[cat.tipo("ObjDef")].tam) {
        let _ = writeln!(out, "  *{nombre}.def.id={}", mem::r32(def + cat.campo("ObjDef", "id")) as i32);
    }
    let n = u32::from(mem::r16(v + cat.campo("RenderObj", "numJoints")));
    // Dónde queda cada articulación (`jointPos[i]`, SVECTOR: x,y,z).
    let jp = mem::r32(v + cat.campo("RenderObj", "jointPos"));
    if jp != 0 && legible(jp, 8 * n.min(MAX_JUNTAS)) {
        for i in 0..n.min(MAX_JUNTAS) {
            let c = |k: u32| mem::r16(jp + 8 * i + 2 * k) as i16;
            let _ = writeln!(out, "  *{nombre}.jointPos[{i}]={},{},{}", c(0), c(1), c(2));
        }
    }
    for c in ["pose", "prevPose", "poseBuf"] {
        let p = mem::r32(v + cat.campo("RenderObj", c));
        cuaterniones(&format!("{nombre}.{c}"), p, n, out);
    }
}

/// Listas que leen o escriben las funciones de las poses (fase T4) y que no se ven por su tipo: antes, las palabras
/// de `Pose_Unpack` (`src.w`, las de `n` cuaterniones empaquetados) y los cuaterniones de entrada de las
/// interpolaciones (`pa[i]`, `pb[i]`); después, los de salida (`dst[i]`, `pd[i]`).
fn listas(cat: &Catalogo, funcion: &str, args: &[(String, String, u32)], despues: bool, out: &mut String) {
    let arg = |n: &str| args.iter().find(|a| a.0 == n).map(|a| a.2);
    match funcion {
        "Pose_Unpack" => {
            let (Some(src), Some(dst), Some(n)) = (arg("src"), arg("dst"), arg("n")) else {
                return;
            };
            let n = n.min(MAX_JUNTAS);
            if despues {
                cuaterniones("dst", dst, n, out);
            } else {
                let w = n / 2 * 3 + (n & 1) * 2;
                if src != 0 && legible(src, 4 * w) {
                    let t: Vec<String> = (0..w).map(|i| format!("{:08X}", mem::r32(src + 4 * i))).collect();
                    let _ = writeln!(out, "  *src.w={}", t.join(" "));
                }
            }
        }
        "inl_SlerpQuarter" | "inl_SlerpHalf" | "inl_Slerp3Quarters" | "Pose_SlerpQuarter" | "Pose_Blend" => {
            let (Some(pa), Some(pb), Some(pd), Some(n)) = (arg("pa"), arg("pb"), arg("pd"), arg("count")) else {
                return;
            };
            let n = n & 0xFF;
            if despues {
                cuaterniones("pd", pd, n, out);
            } else {
                cuaterniones("pa", pa, n, out);
                cuaterniones("pb", pb, n, out);
            }
        }
        "RenderObj_UnpackPose" if despues => {
            let (Some(mdl), Some(anim), Some(frame), Some(dst)) = (arg("mdl"), arg("anim"), arg("frame"), arg("dst"))
            else {
                return;
            };
            // `mdl->poseAnims[anim]->frames[frame].numJoints` (PoseAnim: `frames` en +4; PoseFrame, 0x14 bytes,
            // `numJoints` en +0xF).
            let pa = mem::r32(mdl + cat.campo("RenderObj", "poseAnims"));
            if pa == 0 || !legible(pa + 4 * anim, 4) {
                return;
            }
            let a = mem::r32(pa + 4 * anim);
            if a == 0 || !legible(a, 8) {
                return;
            }
            let f = mem::r32(a + 4) + 0x14 * frame;
            if legible(f, 0x14) {
                cuaterniones("dst", dst, u32::from(mem::r8(f + 0xF)), out);
            }
        }
        // La cola de la voz de alerta (fase T5): la llena `Enemy_AlertOthers` y la vacía `Enemy_AlertStep`, que
        // no tiene argumentos; antes y después, con sus campos (`*g_AlertQueue.campo=`).
        // Las granadas (`TYPE_GRENADE`) de la lista, después (fase T5): las que crea `Grenade_Create` en un hueco que ya
        // fue una granada no sacan en `mem` lo que no cambió (`onDamage`, a veces `vel.y`).
        "Enemy_SetAttachments" if despues && cat.tiene_obj() => {
            let c = |k: &str| cat.campo("Obj", k);
            let (h, t, ry, sp, vy) = (c("handle"), c("type"), c("rot.y"), c("speed"), c("vel.y"));
            for o in traza::lista(cat) {
                if mem::r32(o + t) != 0x13F3 {
                    continue;
                }
                let n = format!("granada[{:08X}]", mem::r32(o + h));
                let _ = writeln!(out, "  *{n}.rot.y={}", mem::r32(o + ry) as i32);
                let _ = writeln!(out, "  *{n}.speed={}", mem::r32(o + sp) as i32);
                let _ = writeln!(out, "  *{n}.vel.y={}", mem::r32(o + vy) as i32);
            }
        }
        "Enemy_AlertOthers" | "Enemy_AlertStep" => {
            // `AlertQueue` (level.h): `others[5]` en +0, `caller` en +0x14, `pos` (SVECTOR) en +0x18 y `count` (u8)
            // en +0x20, que los símbolos dan aparte (`g_AlertQueueCount`).
            let Some(g) = simbolo(cat, "g_AlertQueue") else {
                return;
            };
            for k in 0..5 {
                let _ = writeln!(out, "  *g_AlertQueue.others[{k}]={}", mem::r32(g + 4 * k) as i32);
            }
            let _ = writeln!(out, "  *g_AlertQueue.caller={}", mem::r32(g + 0x14) as i32);
            for (k, e) in ["vx", "vy", "vz"].iter().enumerate() {
                let _ = writeln!(out, "  *g_AlertQueue.pos.{e}={}", mem::r16(g + 0x18 + 2 * k as u32) as i16);
            }
            let _ = writeln!(out, "  *g_AlertQueue.count={}", mem::r8(g + 0x20));
            // `Enemy_AlertOthers`, antes: la lista de objetos en su orden (`g_pObjectList`), con el tipo y los
            // bits de variable (`varBits`) de cada uno: de ahí elige a quién apunta.
            if funcion == "Enemy_AlertOthers" && !despues {
                let (h, t, b) = (cat.campo("Obj", "handle"), cat.campo("Obj", "type"), cat.campo("Obj", "varBits"));
                for (i, o) in traza::lista(cat).enumerate() {
                    let _ = writeln!(out, "  *g_pObjectList[{i}].handle={}", mem::r32(o + h) as i32);
                    let _ = writeln!(out, "  *g_pObjectList[{i}].type={}", mem::r32(o + t) as i32);
                    let _ = writeln!(out, "  *g_pObjectList[{i}].varBits={}", mem::r32(o + b) as i32);
                }
            }
            // `Enemy_AlertStep`, antes: el que da la voz (`a`) y el último apuntado (`b`), los dos de
            // `Ai_CanSee(b, a, …)`, como los argumentos de tipo `Obj`.
            if funcion == "Enemy_AlertStep" && !despues {
                let objs = Objetos::de_ahora(cat);
                let k = u32::from(mem::r8(g + 0x20));
                let por_handle = |h: u32| objs.rangos.iter().find(|r| r.2 == h && h != 0).map(|r| r.0);
                if k > 0 {
                    if let Some(pa) = por_handle(mem::r32(g + 0x14)) {
                        apuntada(cat, &objs, "a", "p.Obj", pa, out);
                    }
                    if let Some(pb) = por_handle(mem::r32(g + 4 * (k - 1))) {
                        apuntada(cat, &objs, "b", "p.Obj", pb, out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// De un `ObjDef` (fase T4, `ObjDef_RelocAnims`): las banderas de sus disparadores (`triggers[i].flags`) y sus
/// programas de animación (`anims[k].`: `classes`, `chance`, `numCmds` y las palabras de las órdenes, `cmds[i]`).
fn programas(cat: &Catalogo, nombre: &str, def: u32, out: &mut String) {
    let tam_t = cat.tipos[cat.tipo("AnimTrigger")].tam;
    let nt = mem::r32(def + cat.campo("ObjDef", "numTriggers")).min(MAX_ANIM);
    let triggers = mem::r32(def + cat.campo("ObjDef", "triggers"));
    if triggers != 0 && legible(triggers, nt * tam_t) {
        for i in 0..nt {
            let f = mem::r32(triggers + i * tam_t + cat.campo("AnimTrigger", "flags"));
            let _ = writeln!(out, "  *{nombre}.triggers[{i}].flags={f}");
        }
    }
    let na = u32::from(mem::r16(def + cat.campo("ObjDef", "numAnims"))).min(MAX_ANIM);
    let anims = mem::r32(def + cat.campo("ObjDef", "anims"));
    let tam_a = cat.tipos[cat.tipo("AnimDef")].tam;
    if anims == 0 || !legible(anims, na * tam_a) {
        return;
    }
    for k in 0..na {
        let a = anims + k * tam_a;
        let clases = mem::r32(a + cat.campo("AnimDef", "classes"));
        let chance = mem::r16(a + cat.campo("AnimDef", "chance"));
        let n = u32::from(mem::r16(a + cat.campo("AnimDef", "numCmds")));
        let _ = writeln!(out, "  *{nombre}.anims[{k}].classes={clases}");
        let _ = writeln!(out, "  *{nombre}.anims[{k}].chance={chance}");
        let _ = writeln!(out, "  *{nombre}.anims[{k}].numCmds={n}");
        let cmds = mem::r32(a + cat.campo("AnimDef", "cmds"));
        if cmds != 0 && legible(cmds, 4 * n) {
            let w: Vec<String> = (0..n).map(|i| format!("{:08X}", mem::r32(cmds + 4 * i))).collect();
            let _ = writeln!(out, "  *{nombre}.anims[{k}].cmds={}", w.join(" "));
        }
    }
}

/// Las hojas de la estructura `tipo` que hay en `dir`, como `*{pre}.campo=`; nada si no se puede leer.
fn hojas_en(cat: &Catalogo, objs: &Objetos, pre: &str, tipo: &str, dir: u32, out: &mut String) {
    let Some(&t) = cat.por_nombre.get(tipo) else {
        return;
    };
    if dir == 0 || !legible(dir, cat.tipos[t].tam) {
        return;
    }
    let fmt = |x: u32| objs.puntero(cat, x);
    for (n, c, off) in hojas_con_offsets(cat, t) {
        let val = tablas::texto(c.0, dir + off, c.1, c.2, &fmt);
        let _ = writeln!(out, "  *{pre}.{n}={val}");
    }
}

/// Cuántos disparadores o programas de un modelo se escriben como mucho.
const MAX_ANIM: u32 = 1024;

/// De un `Obj`, lo que leen y escriben sus programas de animación fuera de él (fase T4): su `RenderObj` (`render.`:
/// la pose, la mezcla, la semitransparencia), sus bloques de IA (`ai.`), el programa en curso de cada canal y el de
/// cada subrutina abierta (`chan[j].anim.`, con `cmds`, el principio de sus órdenes), los disparadores de cada canal
/// (`chan[j].trig[i].`, `numTriggers`) y, de su `ObjDef` (`def.`), la animación inicial, los disparadores del modelo
/// (`def.triggers[i].`) y la probabilidad de cada programa (`def.anims[k].chance`).
fn animacion(cat: &Catalogo, objs: &Objetos, nombre: &str, v: u32, out: &mut String) {
    let render = mem::r32(v + cat.campo("Obj", "render"));
    hojas_en(cat, objs, &format!("{nombre}.render"), "RenderObj", render, out);
    if render != 0 && legible(render, cat.tipos[cat.tipo("RenderObj")].tam) {
        pose_de(cat, &format!("{nombre}.render"), render, out);
    }
    let ai = mem::r32(v + cat.campo("Obj", "ai"));
    hojas_en(cat, objs, &format!("{nombre}.ai"), "AiBlock", ai, out);
    let n = mem::r32(v + cat.campo("Obj", "numTriggers")).min(MAX_ANIM);
    let tam_t = cat.tipos[cat.tipo("AnimTrigger")].tam;
    for j in 0..2u32 {
        let c = v + cat.campo("Obj", "chan") + j * cat.tipos[cat.tipo("AnimChan")].tam;
        let anim = mem::r32(c + cat.campo("AnimChan", "anim"));
        hojas_en(cat, objs, &format!("{nombre}.chan[{j}].anim"), "AnimDef", anim, out);
        let trig = mem::r32(c + cat.campo("AnimChan", "trig"));
        for i in 0..n {
            let pre = format!("{nombre}.chan[{j}].trig[{i}]");
            hojas_en(cat, objs, &pre, "AnimTrigger", trig + i * tam_t, out);
        }
    }
    if render == 0 || !legible(render, cat.tipos[cat.tipo("RenderObj")].tam) {
        return;
    }
    let def = mem::r32(render + cat.campo("RenderObj", "def"));
    if def == 0 || !legible(def, cat.tipos[cat.tipo("ObjDef")].tam) {
        return;
    }
    let _ = writeln!(
        out,
        "  *{nombre}.def.firstAnim={}",
        mem::r16(def + cat.campo("ObjDef", "firstAnim")) as i16
    );
    let nt = mem::r32(def + cat.campo("ObjDef", "numTriggers")).min(MAX_ANIM);
    let _ = writeln!(out, "  *{nombre}.def.numTriggers={nt}");
    let triggers = mem::r32(def + cat.campo("ObjDef", "triggers"));
    for i in 0..nt {
        let pre = format!("{nombre}.def.triggers[{i}]");
        hojas_en(cat, objs, &pre, "AnimTrigger", triggers + i * tam_t, out);
    }
    let na = u32::from(mem::r16(def + cat.campo("ObjDef", "numAnims"))).min(MAX_ANIM);
    let anims = mem::r32(def + cat.campo("ObjDef", "anims"));
    let tam_a = cat.tipos[cat.tipo("AnimDef")].tam;
    let chance = cat.campo("AnimDef", "chance");
    if anims != 0 && legible(anims, na * tam_a) {
        for k in 0..na {
            let p = anims + k * tam_a + chance;
            let _ = writeln!(out, "  *{nombre}.def.anims[{k}].chance={}", mem::r16(p));
        }
        // El programa de cada subrutina abierta, por su número en el modelo (`calls[k].prog`; −1, ninguno): el C
        // solo guarda el principio de sus órdenes.
        let cmds = cat.campo("AnimDef", "cmds");
        let tam_c = cat.tipos[cat.tipo("AnimCall")].tam;
        for j in 0..2u32 {
            let c = v + cat.campo("Obj", "chan") + j * cat.tipos[cat.tipo("AnimChan")].tam;
            for k in 0..5u32 {
                let p = mem::r32(c + cat.campo("AnimChan", "calls") + k * tam_c + cat.campo("AnimCall", "cmds"));
                if p == 0 {
                    continue;
                }
                // El primero con ese principio y ese largo (dos pueden compartir órdenes con otro largo).
                let largo = mem::r16(c + cat.campo("AnimChan", "calls") + k * tam_c + cat.campo("AnimCall", "numCmds"));
                let i = (0..na).find(|&i| {
                    mem::r32(anims + i * tam_a + cmds) == p
                        && mem::r16(anims + i * tam_a + cat.campo("AnimDef", "numCmds")) == largo
                });
                let i = i.map_or(-1, |i| i as i64);
                let _ = writeln!(out, "  *{nombre}.chan[{j}].calls[{k}].prog={i}");
            }
        }
    }
    let _ = writeln!(out, "  *{nombre}.def.id={}", mem::r32(def + cat.campo("ObjDef", "id")) as i32);
}

/// Cuántas piezas de un `Obj` se escriben como mucho (las de un personaje son 17).
const MAX_PIEZAS: u32 = 64;

/// (nombre, (base, bit, bits), desplazamiento) de cada hoja de una estructura.
fn hojas_con_offsets(cat: &Catalogo, t: usize) -> Vec<(String, (i32, u32, u32), u32)> {
    let mut r = Vec::new();
    fn rec(
        cat: &Catalogo,
        t: usize,
        base: u32,
        pre: &str,
        r: &mut Vec<(String, (i32, u32, u32), u32)>,
    ) {
        for c in &cat.tipos[t].campos {
            if c.alias {
                continue;
            }
            for i in 0..c.cuenta() {
                let n = traza::unir(pre, &c.nombre(i));
                let off = base + c.off + i * c.tam;
                if c.base == tablas::REG {
                    if c.sub >= 0 {
                        rec(cat, c.sub as usize, off, &n, r);
                    }
                } else if c.base != tablas::VOID {
                    r.push((n, (c.base, c.bit, c.bits), off));
                }
            }
        }
    }
    rec(cat, t, 0, "", &mut r);
    r
}

fn hash(datos: &[u32]) -> u64 {
    // FNV-1a.
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for d in datos {
        for b in d.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn foto() -> (Vec<u8>, Vec<u8>) {
    let ram = mem::ram().to_vec();
    let scr =
        unsafe { std::slice::from_raw_parts(mem::SCRATCH as usize as *const u8, 0x400) }.to_vec();
    (ram, scr)
}

/// Entrada en una función de la lista: argumentos, variedad y foto de la memoria.
fn captura_entra(id: usize, marco: *mut u32, sitio: u32) {
    let cat = tablas::cat();
    let f = &cat.funciones[id];
    let mut args = argumentos(&f.firma, |s| unsafe { *marco.add(2 + s as usize) });
    // Las órdenes de animación con la firma `(s32 unused, AnimOp *op)` no reciben el objeto: se añade como
    // argumento `obj` el que corre la orden, el dueño del canal `g_AnimChan` (`Anim_Exec`) (fase T4).
    if f.nombre.starts_with("AnimCmd_")
        && !args.iter().any(|a| a.1 == "p.Obj")
        && let (Some(c), Some(k)) = (simbolo(cat, "g_AnimChan"), simbolo(cat, "g_AnimChanIdx"))
    {
        let chan = mem::r32(c);
        let tam = cat.tipos[cat.tipo("AnimChan")].tam;
        let obj = chan.wrapping_sub(cat.campo("Obj", "chan") + mem::r32(k).wrapping_mul(tam));
        if chan != 0 {
            args.push(("obj".into(), "p.Obj".into(), obj));
            // `AnimCmd_Null49` no recibe ni la orden: la de su canal.
            if !args.iter().any(|a| a.1 == "p.AnimOp") {
                let pos = mem::r32(chan + cat.campo("AnimChan", "pos"));
                args.push(("op".into(), "p.AnimOp".into(), pos));
            }
        }
    }
    if !empieza(id, args, false) {
        return;
    }
    // Quién llama: la función que contiene la dirección de vuelta.
    let desde = estado()
        .and_then(|e| {
            let i = e.inicios.partition_point(|x| x.0 <= sitio);
            (i > 0).then(|| e.inicios[i - 1].1)
        })
        .map_or("?".to_string(), |k| cat.funciones[k].nombre.clone());
    let Some(v) = estado().and_then(|e| e.vectores.as_mut()) else {
        return;
    };
    let p = v.pila.last_mut().unwrap();
    p.texto.insert_str(
        0,
        &format!(
            "  desde {desde}
"
        ),
    );
    unsafe {
        p.ret = *marco.add(1);
        *marco.add(1) = nat_trampolin as *const () as usize as u32;
    }
}

/// La dirección de un dato del decomp por su nombre (los símbolos, también los que no tienen tipo en las tablas).
fn simbolo(cat: &Catalogo, nombre: &str) -> Option<u32> {
    cat.global(nombre)
        .map(|g| g.dir)
        .or_else(|| cat.simbolos.iter().find(|s| s.1 == nombre).map(|s| s.0))
}

/// Decide si se captura esta llamada (variedad) y, si sí, apila su foto. Devuelve si se capturó.
fn empieza(id: usize, args: Vec<(String, String, u32)>, sdk: bool) -> bool {
    let cat = tablas::cat();
    let Some(v) = estado().and_then(|e| e.vectores.as_mut()) else {
        return false;
    };
    if !en_los_pasos() {
        return false;
    }
    // Variedad: los valores de los argumentos y los bytes de lo que apuntan.
    let mut clave: Vec<u32> = args.iter().map(|a| a.2).collect();
    for (_, t, x) in &args {
        if let Some(n) = t.strip_prefix("p.")
            && let Some(&ti) = cat.por_nombre.get(n)
        {
            let tam = cat.tipos[ti].tam;
            if *x != 0 && legible(*x, tam) {
                for k in (0..tam).step_by(4) {
                    clave.push(mem::r32(*x + k));
                }
            }
        } else if t.starts_with('p') && t != "fp" && *x != 0 && legible(*x, BYTES_SIN_TIPO) {
            for k in (0..BYTES_SIN_TIPO).step_by(4) {
                clave.push(mem::r32(*x + k));
            }
        }
    }
    if !v.repetidas
        && !v
        .vistos
        .entry(v.clave(id))
        .or_default()
        .insert(hash(&clave))
    {
        return false;
    }
    let n = {
        let h = v.hechos.entry(v.clave(id)).or_default();
        *h += 1;
        *h
    };
    let objs = Objetos::de_ahora(cat);
    let mut texto = String::new();
    for (n, t, x) in &args {
        let val = match t.as_str() {
            "p" | "fp" | "u32" => objs.puntero(cat, *x),
            _ if t.starts_with("p.") => objs.puntero(cat, *x),
            "s8" => format!("{}", *x as i8),
            "u8" => format!("{}", *x as u8),
            "s16" => format!("{}", *x as i16),
            "u16" => format!("{}", *x as u16),
            "s32" => format!("{}", *x as i32),
            "f32" => format!("{}", f32::from_bits(*x)),
            _ => format!("0x{x:08X}"),
        };
        let _ = writeln!(texto, "  arg {n}:{t}={val}");
    }
    let mut ap = String::new();
    for (n, t, x) in &args {
        apuntada(cat, &objs, n, t, *x, &mut ap);
    }
    listas(cat, &cat.funciones[id].nombre, &args, false, &mut ap);
    if JUGADOR.load(std::sync::atomic::Ordering::Relaxed) && cat.tiene_obj() {
        jugador(cat, &objs, &mut ap);
    }
    let _ = writeln!(ap, "  gte {}", gte_texto());
    texto.push_str(&ap);
    let (ram, scratch) = foto();
    v.pila.push(Pendiente {
        id,
        n,
        apuntado: ap.lines().map(String::from).collect(),
        ret: 0,
        tick: unsafe { nat_tick() },
        args,
        ram,
        scratch,
        texto,
        sdk,
    });
    true
}

/// Vuelta de una función capturada (desde `nat_trampolin`): devuelve la dirección de vuelta original.
#[unsafe(no_mangle)]
pub extern "C" fn nat_vuelta(eax: u32, edx: u32) -> u32 {
    let e = estado().unwrap();
    let antes = e.dentro;
    e.dentro = true;
    let p = e.vectores.as_mut().unwrap().pila.pop().unwrap();
    let ret = p.ret;
    termina(p, eax, edx);
    e.dentro = antes;
    ret
}

/// La parte común de la vuelta: valor devuelto, estructuras apuntadas después y diferencias de memoria.
fn termina(p: Pendiente, eax: u32, edx: u32) {
    let cat = tablas::cat();
    let f = &cat.funciones[p.id];
    let objs = Objetos::de_ahora(cat);
    let mut t = String::new();
    let _ = writeln!(t, "llamada {} paso={}", p.n, p.tick);
    t.push_str(&p.texto);
    let ret = f
        .firma
        .split_whitespace()
        .next()
        .unwrap_or(if p.sdk { "u32" } else { "v" });
    let ret = if p.sdk { "u32" } else { ret };
    let val = match ret {
        "v" => None,
        "s8" => Some(format!("{}", eax as i8)),
        "u8" => Some(format!("{}", eax as u8)),
        "s16" => Some(format!("{}", eax as i16)),
        "u16" => Some(format!("{}", eax as u16)),
        "s32" => Some(format!("{}", eax as i32)),
        "u32" => Some(format!("{eax} (0x{eax:08X})")),
        "s64" | "u64" => Some(format!("{}", (eax as u64 | ((edx as u64) << 32)) as i64)),
        "f32" | "f64" => Some("(coma flotante en st0: no se captura)".into()),
        _ if ret.starts_with('p') || ret == "fp" => Some(objs.puntero(cat, eax)),
        _ => Some(format!("eax=0x{eax:08X} edx=0x{edx:08X}")),
    };
    if let Some(v) = val {
        let _ = writeln!(t, "  vuelve={v}");
    }
    // Lo que apunta la vuelta, si es de un tipo conocido (fase T4: `inl_PoseFrame`): `*vuelve.campo=`.
    if ret.starts_with("p.") {
        let mut v = String::new();
        apuntada(cat, &objs, "vuelve", ret, eax, &mut v);
        t.push_str(&v);
    }
    // Lo apuntado, después.
    let mut despues = String::new();
    for (n, ty, x) in &p.args {
        apuntada(cat, &objs, n, ty, *x, &mut despues);
    }
    listas(cat, &cat.funciones[p.id].nombre, &p.args, true, &mut despues);
    let _ = writeln!(despues, "  gte {}", gte_texto());
    // Solo lo que cambió (lo de la RAM sale también abajo, en «mem»; esto cubre lo que vive en la pila del x86).
    let antes: HashSet<&str> = p.apuntado.iter().map(|s| s.as_str()).collect();
    for l in despues.lines() {
        if !antes.contains(l) {
            let _ = writeln!(t, "  despues {}", l.trim_start());
        }
    }
    // Memoria del juego: lo que cambió.
    diferencias(cat, &objs, &p, &mut t);
    escribir(p.id, &t);
}

/// Añade al archivo de vectores de la función `id`.
fn escribir(id: usize, t: &str) {
    let cat = tablas::cat();
    let f = &cat.funciones[id];
    let Some(v) = estado().and_then(|e| e.vectores.as_mut()) else {
        return;
    };
    let dir = v.dir.clone();
    let a = v.archivos.entry(v.clave(id)).or_insert_with(|| {
        let nombre = f.nombre.strip_prefix("psx_").unwrap_or(&f.nombre);
        let ruta = dir.join(format!("{nombre}.txt"));
        let mut w = BufWriter::new(
            File::create(&ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display())),
        );
        let firma = if f.firma.is_empty() {
            "(SDK: a0-a3 -> v0)"
        } else {
            &f.firma
        };
        let _ = writeln!(w, "# {} {} firma: {firma}", f.nombre, f.donde);
        w
    });
    let _ = a.write_all(t.as_bytes());
}

/// Las regiones con nombre de la memoria del juego: objetos (y su `ctl` y su `render`) y globales.
/// Una región con nombre de la memoria: (inicio, fin, nombre, tipo de la estructura, índice de la global).
type Region = (u32, u32, String, Option<usize>, Option<usize>);

fn regiones(cat: &Catalogo) -> Vec<Region> {
    let mut r = Vec::new();
    if cat.tiene_obj() {
        objetos(cat, &mut r);
    }
    globales(cat, &mut r);
    r.sort_by_key(|x| (x.0, std::cmp::Reverse(x.1)));
    r
}

/// Los objetos de la lista, su `ctl` y su `render` (no en la shell, que no tiene objetos).
fn objetos(cat: &Catalogo, r: &mut Vec<Region>) {
    let t_obj = cat.tipo("Obj");
    let tam = cat.tipos[t_obj].tam;
    let (h, ctl, render) = (
        cat.campo("Obj", "handle"),
        cat.campo("Obj", "ctl"),
        cat.campo("Obj", "render"),
    );
    let t_render = cat.por_nombre.get("RenderObj").copied();
    let jugador = cat.global("g_pPlayerObj").map_or(0, |g| mem::r32(g.dir));
    for o in traza::lista(cat) {
        let nombre = if o == jugador {
            "jugador".to_string()
        } else {
            format!("obj[{:08X}]", mem::r32(o + h))
        };
        r.push((o, o + tam, nombre.clone(), Some(t_obj), None));
        let c = mem::r32(o + ctl);
        let tc = if o == jugador {
            cat.por_nombre.get("PlayerCtl").copied()
        } else {
            traza::tipo_ctl(cat, o)
        };
        if c != 0
            && let Some(t) = tc
        {
            r.push((
                c,
                c + cat.tipos[t].tam,
                format!("{nombre}.ctl"),
                Some(t),
                None,
            ));
        }
        let rd = mem::r32(o + render);
        if rd != 0
            && let Some(t) = t_render
        {
            r.push((
                rd,
                rd + cat.tipos[t].tam,
                format!("{nombre}.render"),
                Some(t),
                None,
            ));
        }
    }
}

fn globales(cat: &Catalogo, r: &mut Vec<Region>) {
    for (i, g) in cat.globales.iter().enumerate() {
        let t = g.campo.tam * g.campo.cuenta();
        if t > 0 {
            r.push((g.dir, g.dir + t, format!("g.{}", g.nombre), None, Some(i)));
        }
    }
}

fn diferencias(cat: &Catalogo, objs: &Objetos, p: &Pendiente, t: &mut String) {
    let ram = mem::ram();
    let scr = unsafe { std::slice::from_raw_parts(mem::SCRATCH as usize as *const u8, 0x400) };
    let regs = regiones(cat);
    let mut cambios: Vec<u32> = Vec::new();
    for (k, (a, b)) in p.ram.iter().zip(ram.iter()).enumerate() {
        if a != b {
            cambios.push(mem::RAM + k as u32);
        }
    }
    for (k, (a, b)) in p.scratch.iter().zip(scr.iter()).enumerate() {
        if a != b {
            cambios.push(mem::SCRATCH + k as u32);
        }
    }
    let viejo = |d: u32| -> u8 {
        if d >= mem::RAM {
            p.ram[(d - mem::RAM) as usize]
        } else {
            p.scratch[(d - mem::SCRATCH) as usize]
        }
    };
    let fmt = |x: u32| objs.puntero(cat, x);
    let mut hechos: HashSet<(String, u32)> = HashSet::new();
    let mut lineas = Vec::new();
    for &d in &cambios {
        // La región más interior que lo contiene.
        let reg = regs.iter().rev().find(|r| r.0 <= d && d < r.1);
        let (nombre, dir_campo, base, bit, bits, bytes) = match reg {
            Some((a, _, n, Some(ti), _)) => match cat.nombrar(*ti, d - a) {
                Some((cn, c, off)) => (
                    format!("{n}.{cn}"),
                    a + off,
                    c.base,
                    c.bit,
                    c.bits,
                    tablas::bytes_de(c),
                ),
                None => (
                    format!("{n}+0x{:X}", (d - a) & !3),
                    d & !3,
                    tablas::U32,
                    0,
                    0,
                    4,
                ),
            },
            Some((a, _, n, None, Some(gi))) => {
                let g = &cat.globales[*gi];
                let c = &g.campo;
                let rel = d - a;
                let i = rel.checked_div(c.tam).unwrap_or(0);
                let nombre = c.nombre(i);
                if c.base == tablas::REG && c.sub >= 0 {
                    match cat.nombrar(c.sub as usize, rel - i * c.tam) {
                        Some((cn, cc, off)) => (
                            traza::unir(&format!("g.{nombre}"), &cn),
                            a + i * c.tam + off,
                            cc.base,
                            cc.bit,
                            cc.bits,
                            tablas::bytes_de(cc),
                        ),
                        None => (
                            format!("{n}+0x{:X}", rel & !3),
                            d & !3,
                            tablas::U32,
                            0,
                            0,
                            4,
                        ),
                    }
                } else {
                    (
                        traza::unir(&format!("g.{}", g.nombre), &nombre[g.nombre.len()..]),
                        a + i * c.tam,
                        c.base,
                        c.bit,
                        c.bits,
                        tablas::bytes_de(c).max(1),
                    )
                }
            }
            _ => {
                let w = d & !3;
                let n = if let Some(s) = cat.simbolo(w).filter(|_| w < cat.fin_datos()) {
                    format!("{s} (ram:{w:08X})")
                } else if d >= mem::RAM {
                    format!("ram:{w:08X}")
                } else {
                    format!("scratch:{w:08X}")
                };
                (n, w, tablas::U32, 0, 0, 4)
            }
        };
        if !hechos.insert((nombre.clone(), dir_campo)) {
            continue;
        }
        // Valor antes: el mismo campo leído de la foto.
        let mut b8 = [0u8; 8];
        for (k, x) in b8.iter_mut().enumerate().take(bytes.min(8) as usize) {
            *x = viejo(dir_campo + k as u32);
        }
        let antes = tablas::texto_de_bytes(base, b8, bit, bits, &fmt);
        let ahora = tablas::texto(base, dir_campo, bit, bits, &fmt);
        if antes != ahora {
            lineas.push(format!("  mem {nombre}: {antes} -> {ahora}"));
        }
    }
    let max = MEM_MAX.load(std::sync::atomic::Ordering::Relaxed);
    let total = lineas.len();
    for l in lineas.into_iter().take(max) {
        t.push_str(&l);
        t.push('\n');
    }
    if total > max {
        let _ = writeln!(t, "  mem ... ({} cambios más)", total - max);
    }
}

/// Entrada en una función del SDK interpretada (`sdk.rs`, por la dirección de su envoltorio). Devuelve si hay que
/// llamar a `sdk_sale` a la vuelta.
pub fn sdk_entra(f: u32, args: &[u32]) -> bool {
    let Some(e) = estado() else { return false };
    let Some(id) = id_de(e, f) else { return false };
    contar(e, id);
    if let Some(w) = e.rand.as_mut() {
        let cat = tablas::cat();
        if cat.funciones[id].nombre == "psx_rand" {
            let quien = cat
                .funciones
                .get(e.ultima)
                .map_or("?", |f| f.nombre.as_str());
            let _ = writeln!(w, "{} {quien}", unsafe { nat_tick() });
        }
    }
    if e.dentro {
        return false;
    }
    let Some(v) = e.vectores.as_mut() else {
        return false;
    };
    if !v.objetivo.contains(&id) || v.hechos.get(&v.clave(id)).copied().unwrap_or(0) >= v.max {
        return false;
    }
    let a = args
        .iter()
        .take(4)
        .enumerate()
        .map(|(i, x)| (format!("a{i}"), "u32".to_string(), *x))
        .collect();
    e.dentro = true;
    let r = empieza(id, a, true);
    e.dentro = false;
    r
}

pub fn sdk_sale(v0: u32) {
    let Some(e) = estado() else { return };
    e.dentro = true;
    if let Some(p) = e.vectores.as_mut().and_then(|v| v.pila.pop()) {
        termina(p, v0, 0);
    }
    e.dentro = false;
}

/// Fin de fotograma: la línea del paso en el registro.
pub fn fin_fotograma(tick: i32) {
    let Some(e) = estado() else { return };
    let cat = tablas::cat();
    if let Some(r) = e.registro.as_mut() {
        let mut l = format!("{tick}:");
        for &id in &r.tocadas {
            let _ = write!(
                l,
                " {}={}",
                cat.funciones[id as usize].nombre, r.cuentas[id as usize]
            );
            r.cuentas[id as usize] = 0;
        }
        r.tocadas.clear();
        let _ = writeln!(r.salida, "{l}");
    }
}

/// Al acabar: vacía los archivos y escribe la cobertura (una línea por función: veces, primer paso, dónde).
pub fn cerrar() {
    let Some(e) = estado() else { return };
    let cat = tablas::cat();
    if let Some(r) = e.registro.as_mut() {
        let _ = r.salida.flush();
    }
    if let Some(w) = e.rand.as_mut() {
        let _ = w.flush();
    }
    // Las llamadas capturadas que no han vuelto (MainLoop, level_entry...): con lo que se sabe de la entrada.
    let pendientes: Vec<Pendiente> = e
        .vectores
        .as_mut()
        .map_or(Vec::new(), |v| std::mem::take(&mut v.pila));
    for mut p in pendientes.into_iter().rev() {
        p.texto.push_str(
            "  (no vuelve antes de acabar el programa)
",
        );
        p.ram.clear();
        p.scratch.clear();
        escribir(
            p.id,
            &format!(
                "llamada {} paso={}
{}",
                p.n, p.tick, p.texto
            ),
        );
    }
    if let Some(v) = e.vectores.as_mut() {
        for w in v.archivos.values_mut() {
            let _ = w.flush();
        }
    }
    if let Some(p) = &e.cobertura {
        // Por nombre: las copias de una misma función (static inline en cada unidad) se suman.
        let mut por: std::collections::BTreeMap<&str, (u64, i32, &str)> =
            std::collections::BTreeMap::new();
        for (i, f) in cat.funciones.iter().enumerate() {
            let x = por.entry(&f.nombre).or_insert((0, -1, &f.donde));
            x.0 += e.total[i];
            if e.primer_paso[i] >= 0 && (x.1 < 0 || e.primer_paso[i] < x.1) {
                x.1 = e.primer_paso[i];
            }
        }
        let mut s = String::from("# función\tveces\tprimer_paso\tdónde\n");
        for (n, (c, pp, d)) in por {
            let _ = writeln!(s, "{n}\t{c}\t{pp}\t{d}");
        }
        let _ = std::fs::write(p, s);
    }
}
