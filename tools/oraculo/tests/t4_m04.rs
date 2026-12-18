//! Tanda T4 (M04): los programas de animación (`anim.c`, `anim_cmd.c`), las matrices de dibujo (`matrix.c`), las
//! poses (`pose.c`) y las texturas animadas (`tex_anim.c`) del port frente a los vectores del nativo del decomp
//! (`tools/nativo --vectores`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t4`, una
//! subcarpeta por nivel con los `<función>.txt`; su `LEEME.md` dice cómo se hacen). Desde T4 el nativo escribe de
//! cada `Obj` también lo que tocan sus programas fuera de él (`render.`, `ai.`, `chan[j].anim.`, `chan[j].trig[i].`,
//! `chan[j].calls[k].prog` y `def.`: `tools/nativo/FORMATO.md`). Sin la variable o sin el disco
//! (`OPENPATTERSON_DISC`, de donde salen los programas de cada modelo), las pruebas se saltan con un aviso.
//!
//! El intérprete del port es [`sim::anim::Animador`]: cada prueba de una orden monta un `Animador` con el `Obj` del
//! nativo antes de la llamada (variables, banderas, canales, disparadores, pose y mezcla, los disparadores y las
//! probabilidades del modelo), ejecuta las palabras de la orden con [`Animador::orden`], que es lo que corre el
//! juego, y compara el estado y la orden siguiente con los del nativo después.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::anim::{Animador, Disparador, Entorno, Llamada as Marco, Modelo, PALABRAS, Sig};
use sim::rand::Rand;

// ---------------------------------------------------------------------------------------------------------
// Vectores, disco y modelos.

/// Las corridas con vectores de una función: la carpeta de cada una, por nombre de la carpeta (el nivel). Los
/// vectores de cada corrida se leen al llegar a ella y se sueltan al pasar a la siguiente: leídos todos a la vez, las
/// pruebas que corren juntas no caben en la memoria (cientos de MB de texto por función y nivel).
struct Corridas {
    nombre: String,
    carpetas: Vec<(String, PathBuf)>,
}

impl Corridas {
    fn is_empty(&self) -> bool {
        self.carpetas.is_empty()
    }
}

impl<'a> IntoIterator for &'a Corridas {
    type Item = (&'a String, Vectores);
    type IntoIter = Box<dyn Iterator<Item = Self::Item> + 'a>;
    fn into_iter(self) -> Self::IntoIter {
        Box::new(
            self.carpetas
                .iter()
                .map(|(c, d)| (c, Vectores::de_carpeta(d, &self.nombre).unwrap())),
        )
    }
}

impl IntoIterator for Corridas {
    type Item = (String, Vectores);
    type IntoIter = Box<dyn Iterator<Item = Self::Item>>;
    fn into_iter(self) -> Self::IntoIter {
        let nombre = self.nombre;
        Box::new(
            self.carpetas
                .into_iter()
                .map(move |(c, d)| (c, Vectores::de_carpeta(&d, &nombre).unwrap())),
        )
    }
}

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`), por nombre de la carpeta (el nivel).
fn vectores(nombre: &str) -> Corridas {
    let mut out = Corridas {
        nombre: nombre.to_string(),
        carpetas: Vec::new(),
    };
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return out;
    };
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return out;
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        for sub in [d.join("vectores"), d.clone()] {
            if sub.join(format!("{nombre}.txt")).is_file() {
                let corrida = d.file_name().unwrap().to_string_lossy().into_owned();
                out.carpetas.push((corrida, sub));
                break;
            }
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

/// Lo que se usa de un nivel: los modelos de animación de sus `ObjDef` por `ObjDef.id` (los que hace el juego con
/// `game::escenario::modelo`).
struct Nivel {
    modelos: HashMap<u32, Modelo>,
    bsd: assets::bsd::Bsd,
    /// El escenario como lo monta el juego (`game::escenario::escenario`): puntos de la escena, personajes y
    /// colisiones.
    esc: sim::escenario::Escenario,
}

/// El nivel de una corrida (`1_1`), cargado una vez por proceso.
fn nivel(corrida: &str) -> Arc<Nivel> {
    static NIVELES: OnceLock<Mutex<HashMap<String, Arc<Nivel>>>> = OnceLock::new();
    // `1_1`, `w_1_1` o `fija_9_4`: los dos últimos números.
    let partes: Vec<&str> = corrida.split('_').collect();
    let id = partes[partes.len().saturating_sub(2)..].join("_");
    let m = NIVELES.get_or_init(Default::default);
    if let Some(n) = m.lock().unwrap().get(&id) {
        return n.clone();
    }
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    let n = game::nivel::cargar(&mut d, &id).expect("cargar el nivel");
    let modelos = n
        .bsd
        .obj_defs
        .iter()
        .map(|def| (def.id, game::escenario::modelo(&n.bsd, def)))
        .collect();
    let esc = game::escenario::escenario(&n);
    let n = Arc::new(Nivel {
        modelos,
        bsd: n.bsd,
        esc,
    });
    m.lock().unwrap().insert(id, n.clone());
    n
}

// ---------------------------------------------------------------------------------------------------------
// Estado de un `Obj` en un vector.

/// Un puntero del nativo: la región (`ram`, `scratch`, `obj[H]`, `x86`) y la dirección o el desplazamiento.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ptr(String, i64);

fn ptr(v: &Valor) -> Option<Ptr> {
    match v {
        Valor::Numero(n) => Some(Ptr("ram".into(), *n)),
        Valor::Funcion(_) => None,
        Valor::Puntero(t) => {
            if let Some(h) = t.strip_prefix("ram:") {
                return Some(Ptr("ram".into(), i64::from_str_radix(h, 16).ok()?));
            }
            if let Some(h) = t.strip_prefix("scratch:") {
                return Some(Ptr("scratch".into(), i64::from_str_radix(h, 16).ok()?));
            }
            let (base, off) = match t.split_once("+0x") {
                Some((b, o)) => (b, i64::from_str_radix(o, 16).ok()?),
                None => (t.as_str(), 0),
            };
            Some(Ptr(base.into(), off))
        }
    }
}

impl Ptr {
    /// `(self − otro) / 4`, si están en la misma región.
    fn palabras_desde(&self, otro: &Ptr) -> Option<i64> {
        (self.0 == otro.0).then(|| (self.1 - otro.1) / 4)
    }

    fn nulo(&self) -> bool {
        self.0 == "ram" && self.1 == 0
    }
}

/// Los campos de un `Obj` (sin el `obj.` delante) antes o después de una llamada.
#[derive(Debug, Clone, Default)]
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

    fn n(&self, k: &str) -> i64 {
        self.0
            .get(k)
            .and_then(Valor::numero)
            .unwrap_or_else(|| panic!("falta el campo numérico {k}"))
    }

    fn get(&self, k: &str) -> Option<i64> {
        self.0.get(k).and_then(Valor::numero)
    }

    fn p(&self, k: &str) -> Ptr {
        self.0
            .get(k)
            .and_then(ptr)
            .unwrap_or_else(|| panic!("falta el puntero {k}"))
    }

    fn tiene(&self, k: &str) -> bool {
        self.0.contains_key(k)
    }

    /// El principio de las órdenes del programa de arriba de la pila del canal `j`.
    fn base(&self, j: usize) -> Option<Ptr> {
        let d = self.n(&format!("chan[{j}].depth"));
        let k = if d > 0 {
            format!("chan[{j}].calls[{}].cmds", d - 1)
        } else if self.p(&format!("chan[{j}].anim")).nulo() {
            return None;
        } else {
            format!("chan[{j}].anim.cmds")
        };
        self.0.get(&k).and_then(ptr)
    }

    /// Un disparador (`AnimTrigger`) en `pre` (`chan[0].trig[2]`, `def.triggers[0]`).
    fn disparador(&self, pre: &str) -> Disparador {
        let g = |c: &str| self.n(&format!("{pre}.{c}"));
        let w0 = (g("opArg") as u32 & 0xFFFF)
            | ((g("pad2A") as u32 & 0xFF) << 16)
            | ((g("type") as u32 & 0xFF) << 24);
        let mut orden = vec![w0];
        for k in 0..4 {
            let b = |i: usize| g(&format!("pad2C[{i}]")) as u32 & 0xFF;
            orden.push(b(4 * k) | b(4 * k + 1) << 8 | b(4 * k + 2) << 16 | b(4 * k + 3) << 24);
        }
        let largo = PALABRAS.get((w0 >> 24) as usize).copied().unwrap_or(1) as usize;
        orden.truncate(largo.min(5));
        Disparador {
            flags: g("flags") as u8,
            modo: g("mode") as u8,
            botones: g("buttons") as u32,
            flanco: g("edge") as u32,
            estado_todos: g("stateAll") as u32,
            estado_ninguno: g("stateNone") as u32,
            peticion_todos: g("requestAll") as u32,
            peticion_ninguno: g("requestNone") as u32,
            guion_todos: g("scriptAll") as u32,
            guion_ninguno: g("scriptNone") as u32,
            orden,
        }
    }
}

/// El modelo del objeto: el del `ObjDef` de su `RenderObj` (`def.id`).
fn modelo<'a>(niv: &'a Nivel, e: &Est) -> Option<&'a Modelo> {
    niv.modelos.get(&(e.get("def.id")? as u32))
}

/// El `Animador` del port con el estado de animación del `Obj` del nativo.
fn animador(e: &Est, m: &Modelo) -> Animador {
    let nt = e.n("numTriggers") as usize;
    let mut a = Animador::new(m, nt);
    for (i, v) in a.vars.iter_mut().enumerate() {
        *v = e.n(&format!("vars[{i}]")) as i32;
    }
    a.bits = e.n("varBits[0]") as u32;
    a.flags = e.n("flags") as u32;
    a.flags2 = e.n("flags2") as u32;
    a.estado = e.n("state") as u32;
    a.peticion = e.n("request") as u32;
    a.guion = e.n("scriptFlags") as u32;
    a.invulnerable = e.n("invulnFrames") as i32;
    a.sin_toques = e.n("touchMuteFrames") as i32;
    for (j, c) in a.canales.iter_mut().enumerate() {
        let g = |c: &str| e.n(&format!("chan[{j}].{c}"));
        c.programa = if e.p(&format!("chan[{j}].anim")).nulo() {
            None
        } else {
            Some(g("animIdx") as u16)
        };
        c.corta = g("cutMask") as i32;
        c.mezcla = g("blendMask") as i32;
        c.bloquea = g("lockMask") as i32;
        c.bloquea2 = g("lockMask2") as i32;
        c.espera = i32::from(g("wait") as i16);
        c.hasta = i32::from(g("toFrame") as i16);
        // Con el canal parado (`AnimCmd_StopAnim1` deja `depth` como estaba) no hay llamadas.
        let depth = if c.programa.is_some() {
            g("depth").max(0) as usize
        } else {
            0
        };
        c.llamadas = (0..depth)
            .map(|k| {
                let abajo = if k == 0 {
                    e.p(&format!("chan[{j}].anim.cmds"))
                } else {
                    e.p(&format!("chan[{j}].calls[{}].cmds", k - 1))
                };
                let ret = e.p(&format!("chan[{j}].calls[{k}].ret"));
                Marco {
                    programa: e.n(&format!("chan[{j}].calls[{k}].prog")) as u16,
                    vuelta: ret.palabras_desde(&abajo).unwrap_or(-1) as u32,
                }
            })
            .collect();
        c.pos = match (e.base(j), e.p(&format!("chan[{j}].pos"))) {
            (Some(b), p) if !p.nulo() => p.palabras_desde(&b).unwrap_or(0) as u32,
            _ => 0,
        };
        for (i, d) in c.disparadores.iter_mut().enumerate() {
            *d = e.disparador(&format!("chan[{j}].trig[{i}]"));
        }
    }
    a.pose.anim = e.n("render.sel[0].anim") as i16;
    a.pose.fotograma = e.n("render.sel[0].frame") as i16;
    a.pose.fotograma_mezcla = e.n("render.sel[0].blendFrame") as i16;
    a.pose.mezcla = e.n("render.blend") as i8;
    a.pose.mezclas = 0;
    a.semitransparente = e.n("render.semiTrans") as i32;
    a.alfa = e.n("render.alpha") as i32;
    let ntm = e.get("def.numTriggers").unwrap_or(0) as usize;
    a.disparadores_modelo = (0..ntm)
        .map(|i| e.disparador(&format!("def.triggers[{i}]")))
        .collect();
    for (k, p) in a.prob.iter_mut().enumerate() {
        if let Some(c) = e.get(&format!("def.anims[{k}].chance")) {
            *p = c as u16;
        }
    }
    a
}

/// Las diferencias entre dos animadores (nombre del campo del decomp, port, nativo). Un disparador libre
/// (`flags` 0) solo compara `flags`: el C no lee lo demás. Un canal sin animación no compara su `pos` (el C
/// la deja donde estaba y nadie la lee hasta `Obj_SetAnim`, que la pone al principio), y el programa de una
/// subrutina se compara por sus órdenes: el nativo da el primer `AnimDef` con ese puntero `cmds`, y dos
/// pueden compartirlo.
fn diferencias(port: &Animador, nat: &Animador, m: &Modelo) -> Vec<String> {
    let mut d = Vec::new();
    let mut cmp = |n: String, a: String, b: String| {
        if a != b {
            d.push(format!("{n}: port {a}, nativo {b}"));
        }
    };
    macro_rules! c {
        ($n:expr, $x:expr, $y:expr) => {
            cmp($n.to_string(), format!("{:?}", $x), format!("{:?}", $y))
        };
    }
    c!("vars", port.vars, nat.vars);
    c!("varBits", port.bits, nat.bits);
    c!("flags", port.flags, nat.flags);
    c!("flags2", port.flags2, nat.flags2);
    c!("state", port.estado, nat.estado);
    c!("request", port.peticion, nat.peticion);
    c!("scriptFlags", port.guion, nat.guion);
    c!("invulnFrames", port.invulnerable, nat.invulnerable);
    c!("touchMuteFrames", port.sin_toques, nat.sin_toques);
    c!("sel.anim", port.pose.anim, nat.pose.anim);
    c!("sel.frame", port.pose.fotograma, nat.pose.fotograma);
    c!(
        "sel.blendFrame",
        port.pose.fotograma_mezcla,
        nat.pose.fotograma_mezcla
    );
    c!("blend", port.pose.mezcla, nat.pose.mezcla);
    c!("semiTrans", port.semitransparente, nat.semitransparente);
    c!("alpha", port.alfa, nat.alfa);
    c!("chance", port.prob, nat.prob);
    let trig = |a: &Disparador, b: &Disparador| {
        if a.flags == 0 || b.flags == 0 {
            a.flags == b.flags
        } else {
            let n = a.orden.len().min(b.orden.len());
            Disparador {
                orden: a.orden[..n].to_vec(),
                ..a.clone()
            } == Disparador {
                orden: b.orden[..n].to_vec(),
                ..b.clone()
            }
        }
    };
    for (i, (a, b)) in port
        .disparadores_modelo
        .iter()
        .zip(&nat.disparadores_modelo)
        .enumerate()
    {
        if !trig(a, b) {
            cmp(
                format!("def.triggers[{i}]"),
                format!("{a:?}"),
                format!("{b:?}"),
            );
        }
    }
    for j in 0..2 {
        let (a, b) = (&port.canales[j], &nat.canales[j]);
        c!(format!("chan[{j}].animIdx"), a.programa, b.programa);
        if a.programa.is_some() || b.programa.is_some() {
            c!(format!("chan[{j}].pos"), a.pos, b.pos);
        }
        c!(format!("chan[{j}].wait"), a.espera, b.espera);
        c!(format!("chan[{j}].toFrame"), a.hasta, b.hasta);
        let ordenes = |n: u16| m.programas.get(usize::from(n)).map(|p| &p.ordenes);
        let mismas = a.llamadas.len() == b.llamadas.len()
            && a.llamadas.iter().zip(&b.llamadas).all(|(x, y)| {
                x.vuelta == y.vuelta
                    && (x.programa == y.programa || ordenes(x.programa) == ordenes(y.programa))
            });
        // Con los dos canales parados la pila no se lee: `Obj_SetAnim` la vacía al arrancar otra (`depth = 0`,
        // anim.c:139) y `AnimCmd_StopAnim1` la deja como estaba (el port la conserva igual).
        if !mismas && (a.programa.is_some() || b.programa.is_some()) {
            c!(format!("chan[{j}].calls"), a.llamadas, b.llamadas);
        }
        c!(format!("chan[{j}].cutMask"), a.corta, b.corta);
        c!(format!("chan[{j}].blendMask"), a.mezcla, b.mezcla);
        c!(format!("chan[{j}].lockMask"), a.bloquea, b.bloquea);
        c!(format!("chan[{j}].lockMask2"), a.bloquea2, b.bloquea2);
        for (i, (x, y)) in a.disparadores.iter().zip(&b.disparadores).enumerate() {
            if !trig(x, y) {
                cmp(
                    format!("chan[{j}].trig[{i}]"),
                    format!("{x:?}"),
                    format!("{y:?}"),
                );
            }
        }
    }
    d
}

// ---------------------------------------------------------------------------------------------------------
// El entorno de las órdenes que solo tocan el `Animador`.

/// Sin mundo: apunta si la orden lo pidió (una variable de sistema, una orden del mundo) para dejar la llamada
/// fuera de la cuenta.
#[derive(Default)]
struct SinMundo {
    sistema: std::cell::Cell<bool>,
    mundo: bool,
    arrancadas: Vec<usize>,
}

impl Entorno for SinMundo {
    fn sistema(&self, _n: i32) -> i32 {
        self.sistema.set(true);
        0
    }

    fn poner_sistema(&mut self, _n: i32, _v: i32) {
        self.sistema.set(true);
    }

    fn orden(&mut self, _a: &mut Animador, _o: &[u32], _rand: &mut Rand) -> Option<u32> {
        self.mundo = true;
        None
    }

    fn arrancada(&mut self, canal: usize) {
        self.arrancadas.push(canal);
    }
}

/// La semilla de `rand` antes y después de la llamada (`mem … (ram:800CA2A4)`), si cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    let m = l.mem.iter().find(|m| m.nombre.contains("ram:800CA2A4"))?;
    Some((m.antes.numero()? as u32, m.despues.numero()? as u32))
}

/// Si la llamada dejó `g_AnimYield` a 1 (las órdenes que acaban el paso).
fn acaba(l: &Llamada) -> bool {
    l.mem
        .iter()
        .any(|m| m.nombre.starts_with("g_AnimYield") && m.despues.numero() == Some(1))
}

/// La cuenta de una prueba: comparadas, saltadas por motivo y fallos.
#[derive(Default)]
struct Cuenta {
    hechas: usize,
    saltadas: BTreeMap<&'static str, usize>,
    fallos: Vec<String>,
}

impl Cuenta {
    fn saltar(&mut self, motivo: &'static str) {
        *self.saltadas.entry(motivo).or_default() += 1;
    }

    fn cerrar(self, nombre: &str, hay: bool) {
        eprintln!(
            "{nombre}: {} llamadas comparadas; saltadas {:?}",
            self.hechas, self.saltadas
        );
        for f in self.fallos.iter().take(10) {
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

/// El canal en que corre la orden `op`: aquel cuya orden en curso es ella, o el de la tabla de disparadores en
/// que está (la orden de un disparador).
fn canal_de(e: &Est, op: &Ptr) -> Option<usize> {
    let nt = e.n("numTriggers");
    for j in 0..2 {
        let t = e.p(&format!("chan[{j}].trig"));
        if let Some(d) = op.palabras_desde(&t)
            && (0..nt * 15).contains(&d)
        {
            return Some(j);
        }
    }
    (0..2).find(|&j| e.p(&format!("chan[{j}].pos")) == *op)
}

/// Compara una orden del programa de animación (`AnimCmd_*` con firma `(obj, op, mask)`) en todas sus llamadas.
fn orden_del_animador(nombre: &str) {
    let todas = vectores(nombre);
    let mut cuenta = Cuenta::default();
    for (corrida, v) in &todas {
        let niv = nivel(corrida);
        for l in &v.llamadas {
            let donde = format!("{corrida} llamada {} (paso {})", l.n, l.paso);
            // La orden (`p.AnimOp`) y el objeto (`p.Obj`; en las que no lo reciben, el nativo añade el del canal
            // `g_AnimChan`, y en `AnimCmd_Null49` también la orden).
            let Some(arg_op) = l.args.iter().find(|a| a.tipo == "p.AnimOp") else {
                cuenta.saltar("sin la orden");
                continue;
            };
            let Some(op) = ptr(&arg_op.valor) else {
                cuenta.saltar("sin la orden");
                continue;
            };
            let Some(obj) = l
                .args
                .iter()
                .find(|a| a.tipo == "p.Obj")
                .map(|a| a.nombre.as_str())
            else {
                cuenta.saltar("sin el objeto");
                continue;
            };
            let antes = Est::de(l, obj, false);
            let despues = Est::de(l, obj, true);
            if !antes.tiene("render.blend") {
                cuenta.saltar("sin RenderObj");
                continue;
            }
            let Some(m) = modelo(&niv, &antes) else {
                cuenta.saltar("modelo sin programas en el port");
                continue;
            };
            let Some(j) = canal_de(&antes, &op) else {
                cuenta.saltar("canal desconocido");
                continue;
            };
            let n = &arg_op.nombre;
            let palabras: Vec<u32> = std::iter::once(format!("{n}.h.flags"))
                .chain((0..7).map(|i| format!("{n}.arg[{i}]")))
                .map(|k| l.antes.get(&k).and_then(Valor::numero).unwrap_or(0) as u32)
                .collect();
            let mut a = animador(&antes, m);
            // Las palabras del programa que tiene el port en ese sitio (si la orden no es la de un disparador)
            // son las del nativo: lo que lee el port del disco (`ObjDef_RelocAnims`) es lo que corre.
            let mut f = Vec::new();
            if antes.p(&format!("chan[{j}].pos")) == op {
                let c = &a.canales[j];
                let prog = c.llamadas.last().map(|l| l.programa).or(c.programa);
                let ordenes = prog
                    .and_then(|p| m.programas.get(usize::from(p)))
                    .map(|p| &p.ordenes);
                let suyas = ordenes.map(|o| &o[(c.pos as usize).min(o.len())..]);
                match suyas {
                    Some(o) if !o.is_empty() => {
                        let k = o.len().min(palabras.len());
                        if o[..k] != palabras[..k] {
                            f.push(format!(
                                "palabras: port {:08X?}, nativo {:08X?}",
                                &o[..k],
                                &palabras[..k]
                            ));
                        }
                    }
                    _ => f.push(format!(
                        "el port no tiene la orden {} del programa {prog:?}",
                        c.pos
                    )),
                }
            }
            let mut s = SinMundo::default();
            let (s0, s1) = semilla(l).unwrap_or((0, 0));
            let mut r = Rand::new(s0);
            let (sig, parar) = a.orden(m, j, &palabras, &mut s, &mut r);
            if s.sistema.get() || s.mundo {
                cuenta.saltar("lee o escribe el mundo");
                continue;
            }
            f.extend(diferencias(&a, &animador(&despues, m), m));
            // La orden siguiente.
            let Some(vuelve) = l.vuelve.as_ref().and_then(ptr) else {
                cuenta.saltar("sin vuelta");
                continue;
            };
            let siguiente = match sig {
                Sig::Avanza(n) => Some(Ptr(op.0.clone(), op.1 + 4 * (1 + i64::from(n)))),
                Sig::Ir(u32::MAX) => Some(Ptr("ram".into(), 0)),
                Sig::Ir(p) => despues.base(j).map(|b| Ptr(b.0, b.1 + 4 * i64::from(p))),
                Sig::Queda => Some(op.clone()),
            };
            if siguiente.as_ref() != Some(&vuelve) {
                f.push(format!(
                    "siguiente: port {siguiente:?} ({sig:?}), nativo {vuelve:?}"
                ));
            }
            if parar != acaba(l) {
                f.push(format!("g_AnimYield: port {parar}, nativo {}", acaba(l)));
            }
            if semilla(l).is_some() && r.estado() != s1 {
                f.push(format!(
                    "semilla de rand: port {:08X}, nativo {s1:08X}",
                    r.estado()
                ));
            }
            if f.is_empty() {
                cuenta.hechas += 1;
            } else {
                cuenta.fallos.push(format!("{donde}: {}", f.join("; ")));
            }
        }
    }
    cuenta.cerrar(nombre, !todas.is_empty());
}

macro_rules! ordenes {
    ($($prueba:ident: $nombre:literal),* $(,)?) => {
        $(
            #[test]
            fn $prueba() {
                orden_del_animador($nombre);
            }
        )*
    };
}

ordenes! {
    anim_cmd_set_masks: "AnimCmd_SetMasks",
    anim_cmd_goto: "AnimCmd_Goto",
    anim_cmd_set_anim: "AnimCmd_SetAnim",
    anim_cmd_nop9: "AnimCmd_Nop9",
    anim_cmd_nop11: "AnimCmd_Nop11",
    anim_cmd_set_trigger: "AnimCmd_SetTrigger",
    anim_cmd_set_trigger_alt: "AnimCmd_SetTriggerAlt",
    anim_cmd_nop15: "AnimCmd_Nop15",
    anim_cmd_set_flags: "AnimCmd_SetFlags",
    anim_cmd_clear_flags: "AnimCmd_ClearFlags",
    anim_cmd_set_var: "AnimCmd_SetVar",
    anim_cmd_set_anim_chance: "AnimCmd_SetAnimChance",
    anim_cmd_wait: "AnimCmd_Wait",
    anim_cmd_force_anim: "AnimCmd_ForceAnim",
    anim_cmd_random_var: "AnimCmd_RandomVar",
    anim_cmd_random_var_rare: "AnimCmd_RandomVarRare",
    anim_cmd_goto_b: "AnimCmd_GotoB",
    anim_cmd_if: "AnimCmd_If",
    anim_cmd_xor_var: "AnimCmd_XorVar",
    anim_cmd_or_var: "AnimCmd_OrVar",
    anim_cmd_and_var: "AnimCmd_AndVar",
    anim_cmd_nop43: "AnimCmd_Nop43",
    anim_cmd_add_var: "AnimCmd_AddVar",
    anim_cmd_sub_var: "AnimCmd_SubVar",
    anim_cmd_mul_var: "AnimCmd_MulVar",
    anim_cmd_call: "AnimCmd_Call",
    anim_cmd_return: "AnimCmd_Return",
    anim_cmd_set_anim1: "AnimCmd_SetAnim1",
    anim_cmd_stop_anim1: "AnimCmd_StopAnim1",
    anim_cmd_get_anim1: "AnimCmd_GetAnim1",
    anim_cmd_has_anim: "AnimCmd_HasAnim",
    anim_cmd_clear_triggers: "AnimCmd_ClearTriggers",
    anim_cmd_null49: "AnimCmd_Null49",
    anim_cmd_set_semi_trans: "AnimCmd_SetSemiTrans",
    anim_cmd_set_alpha: "AnimCmd_SetAlpha",
}

// ---------------------------------------------------------------------------------------------------------
// Funciones del objeto con el `Animador`: arranque de programas y variables.

/// Lo que ve cada comparación de una llamada.
struct Caso<'a> {
    l: &'a Llamada,
    antes: Est,
    despues: Est,
    m: &'a Modelo,
}

impl Caso<'_> {
    /// Un argumento numérico de la llamada.
    fn arg(&self, nombre: &str) -> i64 {
        self.l
            .args
            .iter()
            .find(|a| a.nombre == nombre)
            .and_then(|a| a.valor.numero())
            .unwrap_or_else(|| panic!("falta el argumento {nombre}"))
    }

    fn vuelve(&self) -> Option<i64> {
        self.l.vuelve.as_ref().and_then(Valor::numero)
    }
}

/// Recorre las llamadas de `nombre` con un `Obj` (el argumento `p.Obj`) y su modelo; `f` da las diferencias o
/// el motivo para dejar la llamada fuera de la cuenta.
fn por_objeto(nombre: &str, f: impl Fn(&Caso) -> Result<Vec<String>, &'static str>) {
    let todas = vectores(nombre);
    let mut cuenta = Cuenta::default();
    for (corrida, v) in &todas {
        let niv = nivel(corrida);
        for l in &v.llamadas {
            let Some(obj) = l.args.iter().find(|a| a.tipo == "p.Obj") else {
                cuenta.saltar("sin el objeto");
                continue;
            };
            let antes = Est::de(l, &obj.nombre, false);
            if !antes.tiene("render.blend") {
                cuenta.saltar("sin RenderObj");
                continue;
            }
            let Some(m) = modelo(&niv, &antes) else {
                cuenta.saltar("modelo sin programas en el port");
                continue;
            };
            let despues = Est::de(l, &obj.nombre, true);
            let c = Caso {
                l,
                antes,
                despues,
                m,
            };
            match f(&c) {
                Ok(d) if d.is_empty() => cuenta.hechas += 1,
                Ok(d) => cuenta.fallos.push(format!(
                    "{corrida} llamada {} (paso {}): {}",
                    l.n,
                    l.paso,
                    d.join("; ")
                )),
                Err(m) => cuenta.saltar(m),
            }
        }
    }
    cuenta.cerrar(nombre, !todas.is_empty());
}

/// Si `idx` es una variable de sistema (`VAR_SYSTEM + n`): las da el entorno, no el `Animador`.
fn de_sistema(idx: i64) -> bool {
    ((idx as i32).wrapping_sub(0x60) as u32) < 0x20
}

/// `Obj_SetAnim` es [`Animador::poner`]: lo que arranca y si arranca.
#[test]
fn obj_set_anim() {
    por_objeto("Obj_SetAnim", |c| {
        // Sin programas (`def->anims` nulo: los recogibles), el C lee la dirección 0 y deja el canal sin
        // programa (`anim` nulo); el port no anima esos objetos.
        if c.m.programas.is_empty() {
            return Err("modelo sin programas");
        }
        let mut a = animador(&c.antes, c.m);
        let ok = a.poner(
            c.m,
            c.arg("anim") as i32,
            c.arg("force") != 0,
            c.arg("slot") as usize,
        );
        let mut d = diferencias(&a, &animador(&c.despues, c.m), c.m);
        if c.vuelve() != Some(i64::from(ok)) {
            d.push(format!("vuelve: port {ok}, nativo {:?}", c.vuelve()));
        }
        Ok(d)
    });
}

/// `Obj_SetVar` es [`Animador::poner_var_en`] (las de sistema, del entorno, quedan fuera).
#[test]
fn obj_set_var() {
    por_objeto("Obj_SetVar", |c| {
        let idx = c.arg("idx");
        if de_sistema(idx) {
            return Err("de sistema");
        }
        let mut a = animador(&c.antes, c.m);
        a.poner_var_en(idx as i32, c.arg("val") as i32, &mut SinMundo::default());
        Ok(diferencias(&a, &animador(&c.despues, c.m), c.m))
    });
}

/// `Obj_GetVar` es [`Animador::var`] (las de sistema, del entorno, quedan fuera).
#[test]
fn obj_get_var() {
    por_objeto("Obj_GetVar", |c| {
        let idx = c.arg("idx");
        if de_sistema(idx) {
            return Err("de sistema");
        }
        let a = animador(&c.antes, c.m);
        let v = a.var(idx as i32, &SinMundo::default());
        Ok(if c.vuelve() == Some(i64::from(v)) {
            Vec::new()
        } else {
            vec![format!("vuelve: port {v}, nativo {:?}", c.vuelve())]
        })
    });
}

/// `Obj_XorVar`, `Obj_OrVar` y `Obj_AndVar` solo los llaman sus órdenes (40, 41 y 42): el port las hace dentro
/// de [`Animador::orden`]. Se ejecuta la orden con la variable y el valor de la llamada, sin máscara.
fn var_logica(nombre: &str, op: u32) {
    por_objeto(nombre, |c| {
        let idx = c.arg("idx");
        if de_sistema(idx) {
            return Err("de sistema");
        }
        let mut a = animador(&c.antes, c.m);
        let palabras = [op << 24, idx as u32, c.arg("val") as u32];
        let mut s = SinMundo::default();
        a.orden(c.m, 0, &palabras, &mut s, &mut Rand::new(0));
        if s.sistema.get() || s.mundo {
            return Err("lee o escribe el mundo");
        }
        Ok(diferencias(&a, &animador(&c.despues, c.m), c.m))
    });
}

#[test]
fn obj_xor_var() {
    var_logica("Obj_XorVar", 0x28);
}

#[test]
fn obj_or_var() {
    var_logica("Obj_OrVar", 0x29);
}

#[test]
fn obj_and_var() {
    var_logica("Obj_AndVar", 0x2A);
}

/// `Obj_ClearVars` (al crear el objeto, antes de su `RenderObj`) es el `Animador` nuevo: las 40 variables y los
/// bits a 0, sea cual sea el modelo.
#[test]
fn obj_clear_vars() {
    let todas = vectores("Obj_ClearVars");
    let mut cuenta = Cuenta::default();
    let a = Animador::new(&Modelo::default(), 0);
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let Some(obj) = l.args.iter().find(|a| a.tipo == "p.Obj") else {
                cuenta.saltar("sin el objeto");
                continue;
            };
            let e = Est::de(l, &obj.nombre, true);
            let vars: Vec<i32> = (0..40).map(|i| e.n(&format!("vars[{i}]")) as i32).collect();
            let bits = e.n("varBits[0]") as u32;
            if a.vars == vars && a.bits == bits {
                cuenta.hechas += 1;
            } else {
                cuenta.fallos.push(format!(
                    "{corrida} llamada {}: vars {vars:?}, varBits {bits}",
                    l.n
                ));
            }
        }
    }
    cuenta.cerrar("Obj_ClearVars", !todas.is_empty());
}

/// `Obj_VarPtr` (de `AddVar`, `SubVar`, `MulVar` y `HasAnim`) da `&obj->vars[idx]` sin mirar el índice; el port
/// escribe solo dentro de las 40. Se comprueba que el puntero es ese y que el índice cae dentro, que es cuando
/// los dos hacen lo mismo.
#[test]
fn obj_var_ptr() {
    por_objeto("Obj_VarPtr", |c| {
        let idx = c.arg("idx");
        let obj =
            c.l.args
                .iter()
                .find(|a| a.tipo == "p.Obj")
                .and_then(|a| ptr(&a.valor))
                .ok_or("sin el objeto")?;
        let vuelve = c.l.vuelve.as_ref().and_then(ptr).ok_or("sin vuelta")?;
        let mut d = Vec::new();
        if !(0..40).contains(&idx) {
            d.push(format!("índice {idx} fuera de las 40 variables"));
        }
        // `vars` está en 0x4C del `Obj` (`level.h`).
        let esperado = Ptr(obj.0.clone(), obj.1 + 0x4C + 4 * idx);
        if vuelve != esperado {
            d.push(format!("vuelve: {vuelve:?}, esperado {esperado:?}"));
        }
        Ok(d)
    });
}

/// `Anim_EvalArg` es [`Animador::arg`] (las variables de sistema, del entorno, quedan fuera).
#[test]
fn anim_eval_arg() {
    por_objeto("Anim_EvalArg", |c| {
        let (bit, mask, v) = (c.arg("bit"), c.arg("mask"), c.arg("v"));
        if mask & (1 << (bit - 1)) != 0 && de_sistema(v) {
            return Err("de sistema");
        }
        let a = animador(&c.antes, c.m);
        let r = a.arg(bit as u32, mask as u32, v as i32, &SinMundo::default());
        Ok(if c.vuelve() == Some(i64::from(r)) {
            Vec::new()
        } else {
            vec![format!("vuelve: port {r}, nativo {:?}", c.vuelve())]
        })
    });
}

/// `ObjDef_RelocAnims`: los programas del modelo que lee el port del disco (`assets::bsd::objdef`,
/// `game::escenario::modelo`) frente a los que deja el nativo: cuántos, el primero, y de cada uno sus clases, su
/// probabilidad y sus palabras; y los disparadores del modelo apagados ([`Animador::new`]).
#[test]
fn obj_def_reloc_anims() {
    let todas = vectores("ObjDef_RelocAnims");
    let mut cuenta = Cuenta::default();
    for (corrida, v) in &todas {
        let niv = nivel(corrida);
        for l in &v.llamadas {
            let g = |k: &str| {
                l.despues
                    .get(&format!("def.{k}"))
                    .or_else(|| l.antes.get(&format!("def.{k}")))
            };
            let n = |k: &str| g(k).and_then(Valor::numero);
            let Some(id) = n("id") else {
                cuenta.saltar("sin el ObjDef");
                continue;
            };
            let Some(m) = niv.modelos.get(&(id as u32)) else {
                cuenta.fallos.push(format!(
                    "{corrida} llamada {}: el port no tiene el ObjDef {id}",
                    l.n
                ));
                continue;
            };
            let mut f = Vec::new();
            if l.vuelve.as_ref().and_then(Valor::numero) != Some(0) {
                // Sin archivo de animaciones: el port no tiene programas.
                if !m.programas.is_empty() {
                    f.push(format!(
                        "sin animFile, el port tiene {} programas",
                        m.programas.len()
                    ));
                }
            } else {
                let na = n("numAnims").unwrap_or(-1);
                if na != m.programas.len() as i64 {
                    f.push(format!("numAnims: port {}, nativo {na}", m.programas.len()));
                }
                if n("firstAnim") != Some(i64::from(m.primera)) {
                    f.push(format!(
                        "firstAnim: port {}, nativo {:?}",
                        m.primera,
                        n("firstAnim")
                    ));
                }
                for (k, p) in m.programas.iter().enumerate() {
                    let a = |c: &str| n(&format!("anims[{k}].{c}"));
                    if a("classes").map(|x| x as i32) != Some(p.clases) {
                        f.push(format!(
                            "anims[{k}].classes: port {}, nativo {:?}",
                            p.clases,
                            a("classes")
                        ));
                    }
                    if a("chance") != Some(i64::from(p.prob)) {
                        f.push(format!(
                            "anims[{k}].chance: port {}, nativo {:?}",
                            p.prob,
                            a("chance")
                        ));
                    }
                    let palabras: Option<Vec<u32>> = match g(&format!("anims[{k}].cmds")) {
                        Some(Valor::Puntero(t)) => t
                            .split_whitespace()
                            .map(|w| u32::from_str_radix(w, 16).ok())
                            .collect(),
                        // Una sola palabra solo de cifras («03000000») se lee como número decimal.
                        Some(Valor::Numero(x)) => u32::from_str_radix(&x.to_string(), 16)
                            .ok()
                            .map(|w| vec![w]),
                        _ if a("numCmds") == Some(0) => Some(Vec::new()),
                        _ => None,
                    };
                    if palabras.as_ref() != Some(&p.ordenes) {
                        f.push(format!(
                            "anims[{k}].cmds: {} palabras en el port, nativo {:?}",
                            p.ordenes.len(),
                            a("numCmds")
                        ));
                    }
                }
                let nt = n("numTriggers").unwrap_or(0);
                let apagados = (0..nt).all(|i| n(&format!("triggers[{i}].flags")) == Some(0));
                let a = Animador::new(m, nt as usize);
                if !apagados
                    || a.disparadores_modelo.len() != nt as usize
                    || a.disparadores_modelo.iter().any(|d| d.flags != 0)
                {
                    f.push(format!(
                        "disparadores del modelo: port {}, nativo {nt} (apagados {apagados})",
                        a.disparadores_modelo.len()
                    ));
                }
            }
            if f.is_empty() {
                cuenta.hechas += 1;
            } else {
                cuenta
                    .fallos
                    .push(format!("{corrida} llamada {}: {}", l.n, f.join("; ")));
            }
        }
    }
    cuenta.cerrar("ObjDef_RelocAnims", !todas.is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// Ángulos, matrices y poses.

/// Las llamadas de `nombre` en todas las corridas, con la corrida; `f` da las diferencias o el motivo para dejar
/// la llamada fuera de la cuenta.
fn por_llamada(nombre: &str, f: impl Fn(&str, &Llamada) -> Result<Vec<String>, &'static str>) {
    por_llamada_como(nombre, nombre, f);
}

/// [`por_llamada`] con otro nombre en la cuenta (`etiqueta`), para otra prueba de los vectores de `nombre`.
fn por_llamada_como(
    nombre: &str,
    etiqueta: &str,
    f: impl Fn(&str, &Llamada) -> Result<Vec<String>, &'static str>,
) {
    let todas = vectores(nombre);
    let mut cuenta = Cuenta::default();
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            match f(corrida, l) {
                Ok(d) if d.is_empty() => cuenta.hechas += 1,
                Ok(d) => cuenta.fallos.push(format!(
                    "{corrida} llamada {} (paso {}): {}",
                    l.n,
                    l.paso,
                    d.join("; ")
                )),
                Err(m) => cuenta.saltar(m),
            }
        }
    }
    cuenta.cerrar(etiqueta, !todas.is_empty());
}

/// Un campo numérico de la llamada, antes (`despues` falso) o después.
fn campo(l: &Llamada, k: &str, despues: bool) -> Option<i64> {
    let v = if despues {
        l.despues.get(k).or_else(|| l.antes.get(k))
    } else {
        l.antes.get(k)
    };
    v.and_then(Valor::numero)
}

/// El texto de un campo (las listas `x,y,z,w` y las palabras en hexadecimal).
fn texto(l: &Llamada, k: &str, despues: bool) -> Option<String> {
    let v = if despues {
        l.despues.get(k).or_else(|| l.antes.get(k))
    } else {
        l.antes.get(k)
    };
    match v? {
        Valor::Puntero(t) | Valor::Funcion(t) => Some(t.clone()),
        Valor::Numero(n) => Some(n.to_string()),
    }
}

/// Un cuaternión `*{k}=x,y,z,w`.
fn quat(l: &Llamada, k: &str, despues: bool) -> Option<assets::bsd::Quat> {
    let t = texto(l, k, despues)?;
    let c: Vec<i16> = t
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, w] = c[..] else { return None };
    Some(assets::bsd::Quat { x, y, z, w })
}

/// `n` cuaterniones `*{pre}[i]`.
fn quats(l: &Llamada, pre: &str, n: usize, despues: bool) -> Option<Vec<assets::bsd::Quat>> {
    (0..n)
        .map(|i| quat(l, &format!("{pre}[{i}]"), despues))
        .collect()
}

/// Los bytes de `*{arg}[0..32]` (lo apuntado por un puntero sin tipo) después de la llamada.
fn bytes(l: &Llamada, arg: &str) -> Option<Vec<u8>> {
    l.bytes_despues.get(arg).cloned()
}

/// `Obj_AngleTo` es `enemigo::angulo_a`: el ángulo en planta hacia el otro objeto respecto a su guiñada.
#[test]
fn obj_angle_to() {
    use sim::fijo::{Fx, Vec3Fx};
    por_llamada("Obj_AngleTo", |corrida, l| {
        nivel(corrida); // `ratan2` de la tabla del disco.
        let v = |o: &str| -> Option<Vec3Fx> {
            let c = |k: &str| campo(l, &format!("{o}.pos.{k}"), false).map(|x| Fx(x as i32));
            Some(Vec3Fx::new(c("x")?, c("y")?, c("z")?))
        };
        let (Some(a), Some(b), Some(ry)) = (v("obj"), v("target"), campo(l, "obj.rot.y", false))
        else {
            return Err("sin posiciones");
        };
        let r = sim::enemigo::angulo_a(a, ry as i32, b);
        let nat = l.vuelve.as_ref().and_then(Valor::numero);
        Ok(if nat == Some(i64::from(r as i16)) {
            Vec::new()
        } else {
            vec![format!("vuelve: port {r}, nativo {nat:?}")]
        })
    });
}

/// `Matrix_FromPosRotScale`: el giro de la simulación (`sim::gte::rot_yxz`) con la escala 1 de casi todos los
/// objetos, que el C aplica con `ScaleMatrix` (×0x1000 >> 12, igual), y la traslación; con otra escala, la del
/// dibujo (`render::escena::obj_matrix`, en coma flotante) a menos de una unidad de 4.12 por elemento.
#[test]
fn matrix_from_pos_rot_scale() {
    por_llamada("Matrix_FromPosRotScale", |corrida, l| {
        nivel(corrida);
        let v = |o: &str| -> Option<[i32; 3]> {
            let c = |k: &str| campo(l, &format!("{o}.{k}"), false).map(|x| x as i32);
            Some([c("x")?, c("y")?, c("z")?])
        };
        let (Some(pos), Some(rot), Some(scl)) = (v("pos"), v("rot"), v("scl")) else {
            return Err("sin argumentos");
        };
        let Some(b) = bytes(l, "m") else {
            return Err("sin la matriz");
        };
        let h = |i: usize| i32::from(i16::from_le_bytes([b[2 * i], b[2 * i + 1]]));
        let w = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let nat: [[i32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| h(3 * r + c)));
        let t = [w(20), w(24), w(28)];
        let mut d = Vec::new();
        if t != pos.map(|x| x >> 16) {
            d.push(format!("t: nativo {t:?}, pos {pos:?}"));
        }
        if scl == [0x10000; 3] {
            let m = sim::gte::rot_yxz(rot.map(|x| x >> 16));
            if m != nat {
                d.push(format!("giro: port {m:?}, nativo {nat:?}"));
            }
        } else {
            let m = render::escena::obj_matrix(
                pos.map(|x| (x >> 16) as i16),
                rot.map(|x| (x >> 16) as i16),
                scl,
            );
            for (r, fila) in nat.iter().enumerate() {
                for (c, &x) in fila.iter().enumerate() {
                    let p = m.col(c)[r] * 4096.0;
                    if (p - x as f32).abs() > 1.5 {
                        d.push(format!("m[{r}][{c}]: port {p}, nativo {x}"));
                    }
                }
            }
        }
        Ok(d)
    });
}

/// `Pose_Unpack` es `assets::bsd::unpack_quats`.
#[test]
fn pose_unpack() {
    por_llamada("Pose_Unpack", |_, l| {
        let n = l
            .args
            .iter()
            .find(|a| a.nombre == "n")
            .and_then(|a| a.valor.numero())
            .ok_or("sin n")? as usize;
        let palabras: Vec<u32> = texto(l, "src.w", false)
            .ok_or("sin las palabras")?
            .split_whitespace()
            .map(|w| u32::from_str_radix(w, 16).unwrap())
            .collect();
        let nat = quats(l, "dst", n, true).ok_or("sin la salida")?;
        let port = assets::bsd::unpack_quats(&palabras, n);
        Ok(if port == nat {
            Vec::new()
        } else {
            vec![format!("port {port:?}, nativo {nat:?}")]
        })
    });
}

/// `inl_SlerpQuarter`, `inl_SlerpHalf` e `inl_Slerp3Quarters` son `assets::bsd::pose::slerp` con 1, 2 y 3
/// cuartos.
fn interpolacion(nombre: &str, cuartos: u8) {
    por_llamada(nombre, |corrida, l| {
        nivel(corrida); // `ratan2` y la raíz del disco.
        let n = l
            .args
            .iter()
            .find(|a| a.nombre == "count")
            .and_then(|a| a.valor.numero())
            .ok_or("sin count")? as usize
            & 0xFF;
        let (Some(a), Some(b), Some(nat)) = (
            quats(l, "pa", n, false),
            quats(l, "pb", n, false),
            quats(l, "pd", n, true),
        ) else {
            return Err("sin las listas");
        };
        let port: Vec<_> = a
            .iter()
            .zip(&b)
            .map(|(&a, &b)| assets::bsd::pose::slerp(a, b, cuartos))
            .collect();
        Ok(if port == nat {
            Vec::new()
        } else {
            vec![format!("port {port:?}, nativo {nat:?}")]
        })
    });
}

#[test]
fn inl_slerp_quarter() {
    interpolacion("inl_SlerpQuarter", 1);
}

#[test]
fn inl_slerp_half() {
    interpolacion("inl_SlerpHalf", 2);
}

#[test]
fn inl_slerp_3_quarters() {
    interpolacion("inl_Slerp3Quarters", 3);
}

/// El `ObjDef` del port con el `id` del nativo.
fn obj_def(niv: &Nivel, id: i64) -> Option<&assets::bsd::ObjDef> {
    niv.bsd
        .obj_defs
        .iter()
        .find(|d| i64::from(d.id) == id || i64::from(d.id as i32) == id)
}

/// `RenderObj_UnpackPose` es `app::postura` (con `assets::bsd::pose::frame_pose`): la pose del fotograma, la de la
/// clave o interpolada entre las dos.
#[test]
fn render_obj_unpack_pose() {
    por_llamada("RenderObj_UnpackPose", |corrida, l| {
        let niv = nivel(corrida);
        let a = |n: &str| {
            l.args
                .iter()
                .find(|a| a.nombre == n)
                .and_then(|a| a.valor.numero())
        };
        let (Some(anim), Some(frame)) = (a("anim"), a("frame")) else {
            return Err("sin argumentos");
        };
        let def = campo(l, "mdl.def.id", false)
            .and_then(|id| obj_def(&niv, id))
            .ok_or("sin el ObjDef")?;
        let port = app::postura(&niv.bsd, def, anim as usize, frame as usize)
            .ok_or("el port no tiene la pose")?;
        let nat = quats(l, "dst", port.q.len(), true).ok_or("sin la salida")?;
        let mut d = Vec::new();
        if port.q != nat {
            d.push(format!("port {:?}, nativo {nat:?}", port.q));
        }
        if quat(l, &format!("dst[{}]", port.q.len()), true).is_some() {
            d.push(format!(
                "el nativo da más de {} articulaciones",
                port.q.len()
            ));
        }
        Ok(d)
    });
}

/// `inl_PoseFrame` es `PoseAnim::frames` (`assets::bsd::skel`) por el número de la animación del modelo
/// (`ObjDef.anim`): el fotograma que lee `Obj_PoseSkeleton`.
#[test]
fn inl_pose_frame() {
    por_llamada("inl_PoseFrame", |corrida, l| {
        let niv = nivel(corrida);
        let a = |n: &str| {
            l.args
                .iter()
                .find(|a| a.nombre == n)
                .and_then(|a| a.valor.numero())
        };
        let (Some(anim), Some(frame)) = (a("anim"), a("frame")) else {
            return Err("sin argumentos");
        };
        let def = campo(l, "mdl.def.id", false)
            .and_then(|id| obj_def(&niv, id))
            .ok_or("sin el ObjDef")?;
        let pa = def
            .anim
            .as_ref()
            .and_then(|v| v.get(anim as usize).copied().flatten())
            .and_then(|i| niv.bsd.anims.get(i))
            .ok_or("el port no tiene la animación")?;
        let f = pa
            .frames(&niv.bsd.anim_keys)
            .get(frame as usize)
            .ok_or("el port no tiene el fotograma")?;
        let v = |k: &str| campo(l, &format!("vuelve.{k}"), false);
        let mut d = Vec::new();
        let mut c = |k: &str, port: i64| {
            if v(k) != Some(port) {
                d.push(format!("{k}: port {port}, nativo {:?}", v(k)));
            }
        };
        c("blend", i64::from(f.blend));
        c("numJoints", i64::from(f.num_joints));
        for (i, r) in f.rot.iter().enumerate() {
            c(&format!("rot[{i}]"), i64::from(*r));
        }
        let nula = matches!(l.antes.get("vuelve.quats"), Some(Valor::Numero(0)))
            || texto(l, "vuelve.quats", false).as_deref() == Some("0");
        if nula != f.quats.is_none() {
            d.push(format!(
                "quats: port {}, nativo nula {nula}",
                f.quats.is_some()
            ));
        }
        Ok(d)
    });
}

/// `Obj_PoseSkeleton` es `app::postura` y `app::mezcla` (`personajes::Pose::paso`): sin mezcla, la pose del
/// fotograma; con ella, `4 − blend` cuartos desde la pose guardada (`prevPose`, `prevRootPos`) hacia la del
/// fotograma de entrada (`blendFrame`).
#[test]
fn obj_pose_skeleton() {
    por_llamada("Obj_PoseSkeleton", |corrida, l| {
        let niv = nivel(corrida);
        let g = |k: &str| campo(l, &format!("mdl.{k}"), false);
        let (Some(anim), Some(frame), Some(alt), Some(blend), Some(shown)) = (
            g("sel[0].anim"),
            g("sel[0].frame"),
            g("sel[0].blendFrame"),
            g("blend"),
            g("sel[0].shownAnim"),
        ) else {
            return Err("sin el RenderObj");
        };
        if anim < 0 {
            return Err("sin animación");
        }
        if blend == 0 && anim == shown && Some(frame) == g("sel[0].shownFrame") {
            return Err("ya calculada");
        }
        let def = g("def.id")
            .and_then(|id| obj_def(&niv, id))
            .ok_or("sin el ObjDef")?;
        let pose_nula = texto(l, "mdl.pose", false).as_deref() == Some("0");
        let mut d = Vec::new();
        if blend > 0 && shown != -1 && !pose_nula {
            if g("blendFrameFix").is_some_and(|f| f >= 0) {
                return Err("blendFrameFix");
            }
            let t = app::postura(&niv.bsd, def, anim as usize, alt as usize)
                .ok_or("el port no tiene la pose")?;
            let n = t.q.len();
            let prev = app::Postura {
                q: quats(l, "mdl.prevPose", n, false).ok_or("sin prevPose")?,
                raiz: [
                    g("prevRootPos.vx"),
                    g("prevRootPos.vy"),
                    g("prevRootPos.vz"),
                ]
                .map(|x| x.unwrap_or(0) as i16),
            };
            let port = app::mezcla(&prev, &t, (4 - blend.min(4)) as i8);
            // Con 0 cuartos la pose es `prevPose`; con 1–3, `poseBuf`.
            let lista = if blend >= 4 {
                "mdl.prevPose"
            } else {
                "mdl.poseBuf"
            };
            let nat = quats(l, lista, n, true).ok_or("sin la salida")?;
            if port.q != nat {
                d.push(format!("pose: port {:?}, nativo {nat:?}", port.q));
            }
            let raiz = ["vx", "vy", "vz"]
                .map(|k| campo(l, &format!("mdl.rootPos.{k}"), true).unwrap_or(0) as i16);
            if port.raiz != raiz {
                d.push(format!("rootPos: port {:?}, nativo {raiz:?}", port.raiz));
            }
        } else {
            let t = app::postura(&niv.bsd, def, anim as usize, frame as usize)
                .ok_or("el port no tiene la pose")?;
            let nat = quats(l, "mdl.poseBuf", t.q.len(), true).ok_or("sin la salida")?;
            if t.q != nat {
                d.push(format!("pose: port {:?}, nativo {nat:?}", t.q));
            }
        }
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// IA.

/// `Ai_ResetSize` es `enemigo::Cuerpo::tamano`: los radios y lo de la IA que toca, antes y después.
#[test]
fn ai_reset_size() {
    por_llamada("Ai_ResetSize", |_, l| {
        let g = |k: &str, d: bool| campo(l, &format!("obj.{k}"), d).map(|x| x as i32);
        let Some(_) = g("ai.radius", false) else {
            return Err("sin el AiBlock");
        };
        let lee = |d: bool| -> Option<sim::enemigo::Cuerpo> {
            let mut c = sim::enemigo::Cuerpo {
                radio: g("radius", d)?,
                radio_limites: g("boundRadius", d)?,
                radio_pared: g("wallRadius", d)?,
                escala_vel: g("velScale", d)?,
                ..Default::default()
            };
            c.ia.radio = g("ai.radius", d)?;
            c.ia.radio_limites = g("ai.boundRadius", d)?;
            c.ia.radio_pared = g("ai.wallRadius", d)?;
            c.ia.lado_pared = g("ai.wallSide", d)?;
            c.ia.lenta = g("ai.slowDist", d)?;
            c.ia.reves_pared = g("ai.wallReverse", d)?;
            c.ia.sonda = [g("ai.wallProbe[0]", d)?, g("ai.wallProbe[1]", d)?];
            c.ia.sonda_base = [g("ai.wallProbeBase[0]", d)?, g("ai.wallProbeBase[1]", d)?];
            Some(c)
        };
        let (Some(mut port), Some(nat)) = (lee(false), lee(true)) else {
            return Err("faltan campos");
        };
        port.tamano();
        Ok(if port == nat {
            Vec::new()
        } else {
            vec![format!("port {:?}, nativo {:?}", port.ia, nat.ia)]
        })
    });
}

/// `Ai_ClearMoveFlags` es `modos &= !ai::MUEVEN` (`enemigo::conducta`): los modos que mueven, 0x5C03.
#[test]
fn ai_clear_move_flags() {
    por_llamada("Ai_ClearMoveFlags", |_, l| {
        let (Some(a), Some(d)) = (campo(l, "ai.modes", false), campo(l, "ai.modes", true)) else {
            return Err("sin modos");
        };
        let port = (a as i32) & !sim::enemigo::ai::MUEVEN;
        Ok(if i64::from(port) == d {
            Vec::new()
        } else {
            vec![format!("modes: port {port}, nativo {d}")]
        })
    });
}

// ---------------------------------------------------------------------------------------------------------
// Articulaciones y piel.

/// Un `SVECTOR` `*{k}=x,y,z` o sus campos `{k}.vx`…
fn svec(l: &Llamada, k: &str, despues: bool) -> Option<[i16; 3]> {
    if let Some(t) = texto(l, k, despues)
        && t.contains(',')
    {
        let c: Vec<i16> = t
            .split(',')
            .map(|x| x.trim().parse().ok())
            .collect::<Option<_>>()?;
        return c.get(..3).map(|c| [c[0], c[1], c[2]]);
    }
    let c = |e: &str| campo(l, &format!("{k}.{e}"), despues).map(|x| x as i16);
    Some([c("vx")?, c("vy")?, c("vz")?])
}

/// `RenderObj_SkinVerts` es `assets::bsd::pose::skin` (desde `app::personajes::vestir`): dónde queda cada
/// articulación (`jointPos`) con la pose (`pose`) y la raíz (`rootPos`) del nativo, los huesos del modelo y los
/// vértices de la malla de la animación (la suya o la del modelo que la presta).
#[test]
fn render_obj_skin_verts() {
    por_llamada("RenderObj_SkinVerts", |corrida, l| {
        let niv = nivel(corrida);
        let g = |k: &str| campo(l, &format!("mdl.{k}"), false);
        let def = g("def.id")
            .and_then(|id| obj_def(&niv, id))
            .ok_or("sin el ObjDef")?;
        let n = campo(l, "pose.numJoints", false).ok_or("sin el fotograma")? as usize;
        let pose = quats(l, "mdl.pose", n, false).ok_or("sin la pose")?;
        let raiz = svec(l, "mdl.rootPos", false).ok_or("sin la raíz")?;
        // La malla de la animación en curso: con `altModel`, la del modelo que la presta (`AnimCmd_Frame`).
        let anim = g("sel[0].anim").unwrap_or(-1);
        let alt = usize::try_from(anim)
            .ok()
            .and_then(|a| def.anim.as_ref()?.get(a).copied().flatten())
            .and_then(|i| niv.bsd.anims.get(i))
            .map_or(0, |a| a.alt_model);
        let src = match alt {
            0 => def,
            k => def
                .alt_models
                .get(usize::from(k) - 1)
                .and_then(|&id| niv.bsd.obj_def(id as u32))
                .ok_or("sin el modelo que presta la malla")?,
        };
        let set = src
            .skin_verts
            .and_then(|i| niv.bsd.skin_vert_sets.get(i))
            .ok_or("sin vértices")?;
        let s = assets::bsd::pose::skin(
            &niv.bsd.bones,
            def.bones.ok_or("sin huesos")?,
            &pose,
            raiz,
            set,
        );
        let mut d = Vec::new();
        let mut hechas = 0;
        for (i, j) in s.joints.iter().enumerate() {
            let Some(p) = j else { continue };
            let nat = svec(l, &format!("mdl.jointPos[{i}]"), true);
            if nat != Some(*p) {
                d.push(format!("jointPos[{i}]: port {p:?}, nativo {nat:?}"));
            }
            hechas += 1;
        }
        if hechas == 0 {
            return Err("ninguna articulación");
        }
        Ok(d)
    });
}

/// `RenderObj_JointToWorld` desde `Obj_UpdateBounds` (la articulación 0, sin punto) es `enemigo::centro_de`: la
/// articulación del nativo (`jointPos[idx]`) girada con la guiñada del objeto y en su posición. El C gira con la
/// matriz del objeto (`Obj.m`), que acaba de rehacer `Obj_UpdateMatrix`; las demás llamadas (`Ai_CanSee`,
/// `Weapon_GetBarrelPoints`, `Flash_Draw`) se cuentan aparte.
#[test]
fn render_obj_joint_to_world() {
    use sim::fijo::{Fx, Vec3Fx};
    por_llamada("RenderObj_JointToWorld", |_, l| {
        // `Obj_UpdateBounds` llega por `Obj_JointPos(obj, obj->boundJoint, &obj->bound, 0, 0)` (obj_collide.c:1252);
        // `Flash_Draw` pasa un desplazamiento y `Weapon_GetBarrelPoints` es del jugador.
        if l.desde.as_deref() != Some("Obj_JointPos") {
            return Err("otra llamada");
        }
        let arg = |k: &str| {
            l.args
                .iter()
                .find(|a| a.nombre == k)
                .map(|a| a.valor.clone())
        };
        let nulo = |k: &str| arg(k).and_then(|v| ptr(&v)).is_none_or(|p| p.nulo());
        if !nulo("v") || !nulo("mt") {
            return Err("otra llamada");
        }
        let idx = arg("idx").and_then(|v| v.numero()).ok_or("sin idx")?;
        if Some(idx) != campo(l, "obj.boundJoint", false) || idx != 0 {
            return Err("otra articulación");
        }
        if campo(l, "obj.type", false) == Some(1) {
            return Err("el jugador");
        }
        let j = svec(l, &format!("mdl.jointPos[{idx}]"), false).ok_or("sin la articulación")?;
        let o = |k: &str| campo(l, &format!("obj.{k}"), false).map(|x| x as i32);
        let c = sim::enemigo::Cuerpo {
            pos: Vec3Fx::new(
                Fx(o("pos.x").ok_or("sin pos")?),
                Fx(o("pos.y").ok_or("sin pos")?),
                Fx(o("pos.z").ok_or("sin pos")?),
            ),
            rot: [
                o("rot.x").unwrap_or(0),
                o("rot.y").unwrap_or(0),
                o("rot.z").unwrap_or(0),
            ],
            junta0: Some(j),
            ..Default::default()
        };
        let port = sim::enemigo::centro_de(&c, 0);
        let b = l
            .bytes_despues
            .get("out")
            .or_else(|| l.bytes.get("out"))
            .ok_or("sin la salida")?;
        let h = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
        let nat = [h(0), h(1), h(2)];
        Ok(if port == nat {
            Vec::new()
        } else {
            vec![format!(
                "port {port:?}, nativo {nat:?} (escala {:?})",
                o("scale.x")
            )]
        })
    });
}

// ---------------------------------------------------------------------------------------------------------
// El intérprete entero: un paso de los canales, los disparadores y una orden cualquiera.

/// `Obj_UpdateAnim` es [`Animador::avanzar`]: los dos canales un paso, sin las órdenes del mundo (las llamadas en
/// que alguna corre, o que leen una variable de sistema, se cuentan aparte).
#[test]
fn obj_update_anim() {
    por_objeto("Obj_UpdateAnim", |c| {
        if c.m.programas.is_empty() {
            return Err("modelo sin programas");
        }
        let mut a = animador(&c.antes, c.m);
        let mut s = SinMundo::default();
        let (s0, s1) = semilla(c.l).unwrap_or((0, 0));
        let mut r = Rand::new(s0);
        a.avanzar(c.m, &mut s, &mut r);
        if s.sistema.get() || s.mundo {
            return Err("lee o escribe el mundo");
        }
        let mut d = diferencias(&a, &animador(&c.despues, c.m), c.m);
        if semilla(c.l).is_some() && r.estado() != s1 {
            d.push(format!(
                "semilla de rand: port {:08X}, nativo {s1:08X}",
                r.estado()
            ));
        }
        Ok(d)
    });
}

/// `Obj_CheckAnimTriggers` es [`Animador::disparadores`]: los contadores de toques e invulnerabilidad y el primer
/// disparador que se cumple de cada canal. Sin mando: el del jugador lo miran solo los disparadores con botones,
/// que se cuentan aparte si hay alguno encendido.
#[test]
fn obj_check_anim_triggers() {
    por_objeto("Obj_CheckAnimTriggers", |c| {
        if c.m.programas.is_empty() {
            return Err("modelo sin programas");
        }
        let mut a = animador(&c.antes, c.m);
        let botones = a
            .canales
            .iter()
            .flat_map(|k| &k.disparadores)
            .any(|d| d.flags & 0x3 != 0);
        if botones {
            return Err("con disparadores de botones");
        }
        let mut s = SinMundo::default();
        let (s0, s1) = semilla(c.l).unwrap_or((0, 0));
        let mut r = Rand::new(s0);
        let hecho = a.disparadores(c.m, &mut s, &mut r);
        if s.sistema.get() || s.mundo {
            return Err("lee o escribe el mundo");
        }
        let mut d = diferencias(&a, &animador(&c.despues, c.m), c.m);
        if c.vuelve() != Some(i64::from(hecho)) {
            d.push(format!("vuelve: port {hecho}, nativo {:?}", c.vuelve()));
        }
        if semilla(c.l).is_some() && r.estado() != s1 {
            d.push(format!(
                "semilla de rand: port {:08X}, nativo {s1:08X}",
                r.estado()
            ));
        }
        Ok(d)
    });
}

/// `Anim_Exec` es [`Animador::orden`] por el número de la orden (la tabla `g_AnimCmds`): cualquier orden del
/// programa o de un disparador, con las palabras que tiene el port en ese sitio, y la orden siguiente que deja en
/// `*pc` y `g_AnimYield` (lo que devuelve).
#[test]
fn anim_exec() {
    por_objeto("Anim_Exec", |c| {
        let j = c.arg("chanIdx") as usize;
        let pc = c.l.bytes.get("pc").ok_or("sin pc")?;
        let w = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let op = Ptr("ram".into(), i64::from(w(pc)));
        let mut a = animador(&c.antes, c.m);
        let palabras: Vec<u32> = if c.antes.p(&format!("chan[{j}].pos")) == op {
            let k = &a.canales[j];
            let prog = k
                .llamadas
                .last()
                .map(|l| l.programa)
                .or(k.programa)
                .ok_or("sin programa")?;
            let o =
                &c.m.programas
                    .get(usize::from(prog))
                    .ok_or("sin programa")?
                    .ordenes;
            o.get(k.pos as usize..)
                .ok_or("fuera del programa")?
                .to_vec()
        } else {
            let t = c.antes.p(&format!("chan[{j}].trig"));
            let n = op.palabras_desde(&t).ok_or("orden desconocida")?;
            // `&trig[i].opArg`: 0x28 bytes dentro del disparador de 0x3C.
            let (i, r) = ((n * 4) / 0x3C, (n * 4) % 0x3C);
            if r != 0x28 {
                return Err("orden desconocida");
            }
            a.canales[j]
                .disparadores
                .get(i as usize)
                .ok_or("orden desconocida")?
                .orden
                .clone()
        };
        if palabras.is_empty() {
            return Err("sin palabras");
        }
        let mut s = SinMundo::default();
        let (s0, s1) = semilla(c.l).unwrap_or((0, 0));
        let mut r = Rand::new(s0);
        let (sig, parar) = a.orden(c.m, j, &palabras, &mut s, &mut r);
        if s.sistema.get() || s.mundo {
            return Err("lee o escribe el mundo");
        }
        let mut d = diferencias(&a, &animador(&c.despues, c.m), c.m);
        let tras = c.l.bytes_despues.get("pc").unwrap_or(pc);
        let vuelve = Ptr("ram".into(), i64::from(w(tras)));
        let siguiente = match sig {
            Sig::Avanza(n) => Some(Ptr(op.0.clone(), op.1 + 4 * (1 + i64::from(n)))),
            Sig::Ir(u32::MAX) => Some(Ptr("ram".into(), 0)),
            Sig::Ir(p) => c.despues.base(j).map(|b| Ptr(b.0, b.1 + 4 * i64::from(p))),
            Sig::Queda => Some(op.clone()),
        };
        if siguiente.as_ref() != Some(&vuelve) {
            d.push(format!(
                "siguiente: port {siguiente:?} ({sig:?}), nativo {vuelve:?}"
            ));
        }
        if c.vuelve() != Some(i64::from(parar)) {
            d.push(format!(
                "g_AnimYield: port {parar}, nativo {:?}",
                c.vuelve()
            ));
        }
        if semilla(c.l).is_some() && r.estado() != s1 {
            d.push(format!(
                "semilla de rand: port {:08X}, nativo {s1:08X}",
                r.estado()
            ));
        }
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// Los soldados en la traza del nativo (`replay oraculo`).

/// La comparación del port con el nativo en la grabación `nombre` de `grabaciones/oraculo` (como `replay oraculo`),
/// si hay `OPENPATTERSON_DISC`.
fn frente_al_nativo(nombre: &str) -> Option<oraculo::comparar::Informe> {
    let Some(imagen) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let g = sim::Grabacion::from_bytes(
        &std::fs::read(carpeta.join(format!("{nombre}.opgrab"))).unwrap(),
    )
    .unwrap();
    let nativo = std::fs::read_to_string(carpeta.join(format!("{nombre}.nativo"))).unwrap();
    let mut disco = disc::open_path(std::path::Path::new(&imagen)).unwrap();
    let port = oraculo::correr::port(&mut disco, &g).unwrap();
    Some(oraculo::comparar::comparar(&nativo, &port).unwrap())
}

/// El primer paso en que difiere algún campo de `prefijo` (`obj(1402).rot.y`), si difiere.
fn primer_paso(inf: &oraculo::comparar::Informe, prefijo: &str) -> Option<(u32, String)> {
    inf.por_campo
        .iter()
        .filter(|(k, _)| k.starts_with(prefijo))
        .map(|(_, (d, _))| (d.paso, d.to_string()))
        .min()
}

// ---------------------------------------------------------------------------------------------------------
// Las órdenes que ningún programa del disco usa.

/// El nombre de cada orden de animación (`g_AnimCmds`, por los comentarios «Orden N» de anim_cmd.c).
const ORDENES: [&str; 74] = [
    "AnimCmd_Frame",
    "AnimCmd_SetMasks",
    "AnimCmd_PlaySound",
    "AnimCmd_SetAccel",
    "AnimCmd_SetSpeed",
    "AnimCmd_AddSpeed",
    "AnimCmd_Move",
    "AnimCmd_Goto",
    "AnimCmd_SetAnim",
    "AnimCmd_Nop9",
    "AnimCmd_TurnBack",
    "AnimCmd_Nop11",
    "AnimCmd_SetPartKinds",
    "AnimCmd_SetTrigger",
    "orden 14",
    "AnimCmd_Nop15",
    "AnimCmd_SetFlags",
    "AnimCmd_ClearFlags",
    "AnimCmd_LeaveGround",
    "AnimCmd_SetVar",
    "AnimCmd_SetAnimChance",
    "AnimCmd_Spawn",
    "AnimCmd_Wait",
    "AnimCmd_Delete",
    "AnimCmd_SetLightColor",
    "AnimCmd_SetLightDir",
    "AnimCmd_SetAmbient",
    "AnimCmd_ApplyLights",
    "AnimCmd_SetSemiTrans",
    "AnimCmd_ForceAnim",
    "AnimCmd_RandomVar",
    "AnimCmd_SetOnObj",
    "PadClearPrevious",
    "AnimCmd_RandomVarRare",
    "AnimCmd_SetSpin",
    "AnimCmd_AddSpin",
    "AnimCmd_SetRot",
    "AnimCmd_AddRot",
    "AnimCmd_GotoB",
    "AnimCmd_If",
    "AnimCmd_XorVar",
    "AnimCmd_OrVar",
    "AnimCmd_AndVar",
    "AnimCmd_Nop43",
    "AnimCmd_AddVar",
    "AnimCmd_SubVar",
    "AnimCmd_Query",
    "AnimCmd_SetBehaviour",
    "AnimCmd_MulVar",
    "AnimCmd_Null49",
    "AnimCmd_FindNearest",
    "AnimCmd_FindScenePoint",
    "AnimCmd_GetScenePoint",
    "AnimCmd_SetScenePoint",
    "AnimCmd_SnapToScenePoint",
    "AnimCmd_GetQuadrant",
    "AnimCmd_Call",
    "AnimCmd_Return",
    "AnimCmd_AimScenePoint",
    "AnimCmd_SetAnim1",
    "AnimCmd_StopAnim1",
    "AnimCmd_GetAnim1",
    "AnimCmd_ProbeMove",
    "AnimCmd_RequestTo",
    "AnimCmd_StateTo",
    "AnimCmd_SetAlpha",
    "AnimCmd_SetTriggerAlt",
    "AnimCmd_SendMsgSelf",
    "AnimCmd_SnapToGoal",
    "AnimCmd_HasAnim",
    "AnimCmd_FaceObj",
    "AnimCmd_ClearTriggers",
    "AnimCmd_SendMsg",
    "AnimCmd_Alarm",
];

/// Las órdenes que no usa ningún programa ni disparador inicial de ningún `ObjDef` del disco (los 24 niveles de la
/// campaña y los 7 de la partida a dos): nunca corren. Como las órdenes no tienen todas el mismo largo, se cuenta por
/// lo alto: una orden que no aparece en el byte alto de **ninguna** palabra de ningún programa ni de la orden de
/// ningún disparador del modelo (`def.triggers`) no la usa nadie (una palabra con ese byte alto puede ser también un
/// argumento: las demás no se pueden descartar así).
#[test]
fn ordenes_sin_uso() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let mut vistas = [0u64; 256];
    let mut niveles = game::campana::niveles();
    niveles.extend((1..=7).map(|i| format!("12_{i}")));
    for id in &niveles {
        let n = nivel(id);
        for m in n.modelos.values() {
            let a = Animador::new(m, 64);
            let palabras = m
                .programas
                .iter()
                .flat_map(|p| p.ordenes.iter())
                .chain(a.disparadores_modelo.iter().flat_map(|d| d.orden.iter()));
            for w in palabras {
                vistas[(w >> 24) as usize] += 1;
            }
        }
    }
    let sin_uso: Vec<&str> = (0..74)
        .filter(|&k| vistas[k] == 0)
        .map(|k| ORDENES[k])
        .collect();
    eprintln!("órdenes sin uso en {} niveles: {sin_uso:?}", niveles.len());
    assert_eq!(niveles.len(), 31);
    assert_eq!(sin_uso, SIN_USO);
}

/// Las órdenes que no usa ningún programa del disco ([`ordenes_sin_uso`]).
const SIN_USO: &[&str] = &[
    "AnimCmd_AddSpeed",
    "AnimCmd_Move",
    "AnimCmd_Nop9",
    "AnimCmd_TurnBack",
    "AnimCmd_Nop11",
    "AnimCmd_SetAnimChance",
    "AnimCmd_Spawn",
    "AnimCmd_SetLightColor",
    "AnimCmd_SetLightDir",
    "AnimCmd_SetAmbient",
    "AnimCmd_ApplyLights",
    "AnimCmd_RandomVarRare",
    "AnimCmd_AddSpin",
    "AnimCmd_SetRot",
    "AnimCmd_XorVar",
    "AnimCmd_Nop43",
    "AnimCmd_MulVar",
    "AnimCmd_Null49",
    "AnimCmd_FindNearest",
    "AnimCmd_StateTo",
    "AnimCmd_HasAnim",
    "AnimCmd_SendMsg",
];

/// `Entity_SpawnPosed` rehace la matriz del objeto (`Obj_UpdateMatrix`, objects.c:2012) antes de que
/// `Obj_PlaceAtEntity` le dé el giro de su entidad (spawn.c:62-74): en su primer paso la matriz es la identidad, y
/// `Ai_FollowPath`/`Ai_Chase` la usan como su cara (anim.c:700, `obj->m.m[0][2]`, `m[2][2]`). En `nivel_1_1` el soldado
/// del paso 33 (rot.y 0x800, de cara a −z) giraba hacia el otro lado en el paso 34 con la cara de su giro.
#[test]
fn soldado_con_la_matriz_de_antes_de_colocarlo() {
    let Some(inf) = frente_al_nativo("nivel_1_1") else {
        return;
    };
    let p = primer_paso(&inf, "obj(1402).rot.y");
    eprintln!("nivel_1_1: obj(1402).rot.y {p:?}");
    assert!(
        p.as_ref().is_none_or(|(n, _)| *n >= 168),
        "nivel_1_1: {p:?}"
    );
}

/// `Obj_ApplyAnimMotion` gira el avance del fotograma con la matriz del objeto (`gte_SetRotMatrix(&obj->m)`,
/// anim.c:44), la del final del paso anterior, no con su giro de ahora. En `nivel_3_2` el soldado de la ruta 11
/// avanzaba en el paso 1 hacia su giro (0x800) y no hacia la matriz (la identidad): pos.z distinta desde el paso 1.
#[test]
fn soldado_avanza_con_la_matriz_del_paso_anterior() {
    let Some(inf) = frente_al_nativo("nivel_3_2") else {
        return;
    };
    let p = primer_paso(&inf, "obj(1402).pos.z");
    eprintln!("nivel_3_2: obj(1402).pos.z {p:?}");
    assert!(p.as_ref().is_none_or(|(n, _)| *n >= 3), "nivel_3_2: {p:?}");
}

/// `Entity_SpawnPosed` da el primer paso del programa (`Obj_SetAnim` y `Obj_UpdateAnim`, objects.c:2015-2016) antes de
/// `Obj_PlaceAtEntity`: el programa ve el objeto en el origen. En `nivel_3_2` el soldado toma la ruta 11 en ese paso
/// (`AnimCmd_SetBehaviour` con `AI_PATH`) y `Path_NearestPoint` le da el punto 7, el más cercano al origen; desde su
/// sitio era el 0 (y el 1 tras el primer avance), así que en el paso 1 giraba hacia el otro lado.
#[test]
fn soldado_da_su_primer_paso_en_el_origen() {
    let Some(inf) = frente_al_nativo("nivel_3_2") else {
        return;
    };
    let p = primer_paso(&inf, "obj(1402).rot.y");
    eprintln!("nivel_3_2: obj(1402).rot.y {p:?}");
    assert!(p.as_ref().is_none_or(|(n, _)| *n >= 3), "nivel_3_2: {p:?}");
}

/// Cómo nace cada personaje (`sim::enemigo::al_nacer`, la que usan `Enemigo::new` y `Enemigo::arrancar`) frente a
/// las llamadas a `Obj_SetAnim` desde `Entity_SpawnPosed` (objects.c:2015), justo antes del primer paso de su
/// programa: la posición, el giro y la matriz (`obj->m`) con que lo da. El soldado (0x1402) no está colocado y su
/// matriz es la identidad; el perro (0x1405) ya está en su sitio con la matriz de su entidad (`Dog_Create`,
/// dog.c:131-132). Los vectores no dicen de qué entidad es: vale una de su clase en el nivel que dé lo mismo.
#[test]
fn personaje_al_nacer() {
    use sim::escenario::ClaseActor;
    por_llamada_como("Obj_SetAnim", "personaje_al_nacer", |corrida, l| {
        if l.desde.as_deref() != Some("Entity_SpawnPosed") {
            return Err("no es desde Entity_SpawnPosed");
        }
        let clase = match campo(l, "obj.type", false) {
            Some(0x1402) => ClaseActor::Soldado,
            Some(0x1405) => ClaseActor::Perro,
            _ => return Err("no es un soldado ni un perro"),
        };
        let niv = nivel(corrida);
        let c = |k: &str| campo(l, &format!("obj.{k}"), false).expect(k) as i32;
        let pos = [c("pos.x"), c("pos.y"), c("pos.z")];
        let rot = [c("rot.x"), c("rot.y"), c("rot.z")];
        let m: [[i32; 3]; 3] =
            std::array::from_fn(|i| std::array::from_fn(|j| c(&format!("m.m[{i}][{j}]"))));
        let mut vistos = Vec::new();
        for d in niv.esc.soldados.iter().filter(|d| d.clase == clase) {
            let n = sim::enemigo::al_nacer(
                clase,
                sim::fijo::Vec3Fx::de_unidades(d.pos),
                d.rot.map(|r| i32::from(r) << 16),
            );
            let p = [n.pos.x.0, n.pos.y.0, n.pos.z.0];
            let mp = sim::gte::rot_yxz(n.rot_matriz.map(|r| r >> 16));
            if p == pos && n.rot == rot && mp == m {
                return Ok(vec![]);
            }
            vistos.push(format!("pos {p:?} rot {:?} m {mp:?}", n.rot));
        }
        Ok(vec![format!(
            "{clase:?}: nativo pos {pos:?} rot {rot:?} m {m:?}; port {}",
            vistos
                .first()
                .map_or("sin entidades de su clase", String::as_str)
        )])
    });
}

// ---------------------------------------------------------------------------------------------------------
// Las órdenes que leen o cambian el mundo, con el entorno del juego.

/// El giro en y de una matriz del nativo (`obj->m`) que solo gira en y, si lo es: el `rot` (16.16) que da esa
/// matriz con [`sim::gte::rot_yxz`].
fn giro_de_la_matriz(m: &[[i32; 3]; 3]) -> Option<[i32; 3]> {
    (0..4096)
        .find(|&y| sim::gte::rot_yxz([0, y, 0]) == *m)
        .map(|y| [0, y << 16, 0])
}

/// Los `Msg_Send` desde `AnimCmd_SendMsgSelf` de cada corrida: por paso y objeto, los mensajes en su orden.
type Mensajes = HashMap<String, HashMap<(u32, String), Vec<i64>>>;

fn mensajes_del_nativo() -> &'static Mensajes {
    static M: OnceLock<Mensajes> = OnceLock::new();
    M.get_or_init(|| {
        let mut out: Mensajes = HashMap::new();
        for (corrida, v) in vectores("Msg_Send") {
            let t = out.entry(corrida).or_default();
            for l in v
                .llamadas
                .iter()
                .filter(|l| l.desde.as_deref() == Some("AnimCmd_SendMsgSelf"))
            {
                let a = |k: &str| l.args.iter().find(|a| a.nombre == k).map(|a| &a.valor);
                let (Some(id), Some(obj)) = (a("id").and_then(Valor::numero), a("obj")) else {
                    continue;
                };
                t.entry((l.paso, format!("{obj:?}"))).or_default().push(id);
            }
        }
        out
    })
}

/// El `Handle` del jugador en la vista de las pruebas: el del nativo en las grabaciones (`obj[00030002]`).
const JUGADOR: sim::entidad::Handle = sim::entidad::Handle {
    indice: 2,
    generacion: 3,
};

/// El puntero al `Obj` del jugador en cada corrida, el que guardan los programas en sus variables: lo que escribe
/// `AnimCmd_Query` con `QRY_OBJ` (8) del tipo jugador (1) con instancia, que es `Obj_FindByType(1, …)`
/// (anim_cmd.c:1017-1019, :1042).
fn punteros_del_jugador() -> &'static HashMap<String, i64> {
    static P: OnceLock<HashMap<String, i64>> = OnceLock::new();
    P.get_or_init(|| {
        let mut out = HashMap::new();
        for (corrida, v) in vectores("AnimCmd_Query") {
            for l in &v.llamadas {
                let w = |k: &str| l.antes.get(&format!("op.{k}")).and_then(Valor::numero);
                let (Some(h), Some(dst), Some(t)) = (w("h.flags"), w("arg[0]"), w("arg[1]")) else {
                    continue;
                };
                let mascara = l
                    .args
                    .iter()
                    .find(|a| a.tipo == "s32")
                    .and_then(|a| a.valor.numero())
                    .unwrap_or(0);
                // `QRY_OBJ`, el tipo, la instancia y el destino dados tal cual (sin variables).
                if h & 0xFF != 8 || (h >> 8) & 0xFF == 0xFF || t != 1 || mascara & 0xF != 0 {
                    continue;
                }
                if let Some(p) = l
                    .despues
                    .get(&format!("obj.vars[{dst}]"))
                    .and_then(Valor::numero)
                    .filter(|&p| p != 0)
                {
                    out.insert(corrida.clone(), p);
                    break;
                }
            }
        }
        out
    })
}

/// Las llamadas a `Ai_CanSee` desde `AnimCmd_Query` de cada corrida, por paso y objeto, en su orden: lo que recibió
/// del blanco (posición, `height`, `flags2`), el alcance y lo que dio.
type Vistas = HashMap<String, HashMap<(u32, String), Vec<([i32; 3], i32, i64, i32, bool)>>>;

fn vistas_del_nativo() -> &'static Vistas {
    static V: OnceLock<Vistas> = OnceLock::new();
    V.get_or_init(|| {
        let mut out: Vistas = HashMap::new();
        for (corrida, v) in vectores("Ai_CanSee") {
            let t = out.entry(corrida).or_default();
            for l in v
                .llamadas
                .iter()
                .filter(|l| l.desde.as_deref() == Some("AnimCmd_Query"))
            {
                let a = |k: &str| l.args.iter().find(|a| a.nombre == k).map(|a| &a.valor);
                let (Some(obj), Some(alcance)) = (a("obj"), a("range").and_then(Valor::numero))
                else {
                    continue;
                };
                let b = Est::de(l, "target", false);
                let (Some(x), Some(y), Some(z), Some(alto), Some(f2)) = (
                    b.get("pos.x"),
                    b.get("pos.y"),
                    b.get("pos.z"),
                    b.get("height"),
                    b.get("flags2"),
                ) else {
                    continue;
                };
                let ve = l.vuelve.as_ref().and_then(Valor::numero) == Some(1);
                t.entry((l.paso, format!("{obj:?}"))).or_default().push((
                    [x as i32, y as i32, z as i32],
                    alto as i32,
                    f2,
                    alcance as i32,
                    ve,
                ));
            }
        }
        out
    })
}

/// Cambia en las variables de `a` el puntero del nativo `p` por la referencia del port al mismo objeto.
fn con_referencia(a: &mut Animador, p: i64, h: sim::entidad::Handle) {
    let r = sim::enemigo::referencia(h);
    for v in a.vars.iter_mut().filter(|v| i64::from(**v) == p) {
        *v = r;
    }
}

/// Compara una orden que lee o cambia el mundo (`AnimCmd_GetQuadrant`, `AnimCmd_FindScenePoint`,
/// `AnimCmd_SendMsgSelf`, `AnimCmd_Query`) con el entorno con que la corre el juego (`sim::enemigo::orden_del_personaje`): el cuerpo
/// del objeto del nativo (su `pos`, su `rot` y el giro de su `obj->m`) y, como blanco, el jugador en su posición al
/// acabar el paso anterior en la traza del nativo (piensa después de los personajes: `ObjList_InsertAfterCamera`).
/// Mira el `Animador` después, la orden siguiente, `g_AnimYield` y, en `AnimCmd_SendMsgSelf`, el mensaje frente al
/// `Msg_Send` del nativo.
///
/// Un puntero al jugador en una variable del nativo pasa a ser su referencia en el port ([`con_referencia`]): así
/// se comparan también las órdenes que reciben el objeto por una variable, que en el C lo usan tal cual, vivo o
/// muerto. En `AnimCmd_Query`, las consultas de vista (`QRY_SEES`, `QRY_SEES_NEAR`) toman el blanco que recibió
/// `Ai_CanSee` en el nativo (su posición, su altura y si va agachado), y una que da otra cosa solo cuenta como de la
/// divergencia declarada del ojo si, con el ojo del C sacado de los datos del nativo, da lo mismo.
fn orden_con_el_mundo(nombre: &str) {
    use sim::enemigo::{Cuerpo, Mensaje, Otro, Quien, Salida, Vista};
    use sim::fijo::{Fx, Vec3Fx};
    let todas = vectores(nombre);
    let mut cuenta = Cuenta::default();
    let mut con_el_muerto = 0;
    let mut sin_jugador: BTreeMap<String, usize> = BTreeMap::new();
    for (corrida, v) in &todas {
        let niv = nivel(corrida);
        let jugador = jugador_del_nativo(corrida);
        let puntero = punteros_del_jugador().get(corrida).copied();
        let mut vistos: HashMap<(u32, String), usize> = HashMap::new();
        let mut miradas: HashMap<(u32, String), usize> = HashMap::new();
        for l in &v.llamadas {
            let donde = format!("{corrida} llamada {} (paso {})", l.n, l.paso);
            let Some(arg_op) = l.args.iter().find(|a| a.tipo == "p.AnimOp") else {
                cuenta.saltar("sin la orden");
                continue;
            };
            let Some(op) = ptr(&arg_op.valor) else {
                cuenta.saltar("sin la orden");
                continue;
            };
            let Some(arg_obj) = l.args.iter().find(|a| a.tipo == "p.Obj") else {
                cuenta.saltar("sin el objeto");
                continue;
            };
            let mascara = l
                .args
                .iter()
                .find(|a| a.tipo == "s32")
                .and_then(|a| a.valor.numero())
                .unwrap_or(0) as u32;
            let obj = arg_obj.nombre.as_str();
            let antes = Est::de(l, obj, false);
            let despues = Est::de(l, obj, true);
            let Some(m) = modelo(&niv, &antes) else {
                cuenta.saltar("modelo sin programas en el port");
                continue;
            };
            let Some(j) = canal_de(&antes, &op) else {
                cuenta.saltar("canal desconocido");
                continue;
            };
            let n = &arg_op.nombre;
            let palabras: Vec<u32> = std::iter::once(format!("{n}.h.flags"))
                .chain((0..7).map(|i| format!("{n}.arg[{i}]")))
                .map(|k| l.antes.get(&k).and_then(Valor::numero).unwrap_or(0) as u32)
                .collect();
            let mut a = animador(&antes, m);
            let mut nat = animador(&despues, m);
            let arg = |a: &Animador, i: u32, w: usize| {
                i64::from(a.arg(i, mascara, palabras[w] as i32, &SinMundo::default()))
            };
            // Un objeto dado por puntero (no 0): solo se puede llevar al port el del jugador.
            let es_otro_objeto = |v: i64| v != 0 && Some(v) != puntero;
            if nombre == "AnimCmd_GetQuadrant"
                && arg(&a, 1, 1) == -1
                && es_otro_objeto(arg(&a, 3, 3))
            {
                cuenta.saltar("el otro objeto sale de una variable y no es el jugador");
                continue;
            }
            let qry = palabras[0] as i64 & 0xFF;
            let mut vista_nativa = None;
            if nombre == "AnimCmd_Query" {
                let sujeto = arg(&a, 4, 3);
                let tipo = arg(&a, 2, 2);
                if es_otro_objeto(sujeto) || (qry == 10 && es_otro_objeto(tipo)) {
                    cuenta.saltar(
                        "el sujeto es otro objeto por puntero, que no viene en los vectores",
                    );
                    continue;
                }
                if sujeto == 0 && tipo != 1 && tipo != -1 {
                    cuenta
                        .saltar("el sujeto es otro objeto por tipo, que no viene en los vectores");
                    continue;
                }
                match qry {
                    // `QRY_HEARS` no mira el sujeto: los sonidos con posición (`g_Voices`) no vienen en los vectores.
                    17 => {
                        cuenta.saltar("QRY_HEARS: mira los sonidos, no el sujeto");
                        continue;
                    }
                    // `QRY_IN_SIGHTS` mira la mira del jugador (su `m` y su cabeceo), que no viene en la traza.
                    15 => {
                        cuenta.saltar("QRY_IN_SIGHTS: mira la mira del jugador");
                        continue;
                    }
                    // `QRY_SELF` da el puntero de su propio `Obj`, que no tiene equivalente en el port.
                    13 => {
                        cuenta.saltar("QRY_SELF: el puntero de su propio Obj");
                        continue;
                    }
                    // La altura, lo que tapa y la inmunidad del jugador no vienen en la traza.
                    3..=6 if sujeto != 0 || tipo == 1 => {
                        cuenta.saltar("un dato del jugador que no viene en la traza");
                        continue;
                    }
                    11 | 16 | 18 => {
                        let clave = (l.paso, format!("{:?}", arg_obj.valor));
                        let k = miradas.entry(clave.clone()).or_default();
                        let Some(v) = vistas_del_nativo()
                            .get(corrida)
                            .and_then(|t| t.get(&clave))
                            .and_then(|v| v.get(*k))
                        else {
                            cuenta.saltar("sin su Ai_CanSee en los vectores");
                            continue;
                        };
                        *k += 1;
                        vista_nativa = Some(*v);
                    }
                    _ => {}
                }
            }
            if let Some(p) = puntero {
                con_referencia(&mut a, p, JUGADOR);
                con_referencia(&mut nat, p, JUGADOR);
            }
            if nombre == "AnimCmd_FindScenePoint"
                && a.arg(3, mascara, palabras[3] as i32, &SinMundo::default()) != -1
            {
                // Con un punto que saltar mira quién ocupa los puntos (`hUser`), que no viene en los vectores.
                cuenta.saltar("mira los puntos ocupados");
                continue;
            }
            let clase = match antes.get("type") {
                Some(0x1402) => sim::escenario::ClaseActor::Soldado,
                Some(0x1405) => sim::escenario::ClaseActor::Perro,
                _ => {
                    cuenta.saltar("no es un soldado ni un perro");
                    continue;
                }
            };
            let mat: [[i32; 3]; 3] = std::array::from_fn(|i| {
                std::array::from_fn(|k| antes.n(&format!("m.m[{i}][{k}]")) as i32)
            });
            let Some(rot_matriz) = giro_de_la_matriz(&mat) else {
                cuenta.saltar("matriz con giro fuera de y");
                continue;
            };
            let Some(pj) = jugador.get(&(l.paso - 1)) else {
                *sin_jugador.entry(corrida.clone()).or_default() += 1;
                cuenta.saltar("sin el jugador en la traza");
                continue;
            };
            let p = |k: &str| Fx(antes.n(k) as i32);
            let mut c = Cuerpo {
                pos: Vec3Fx::new(p("pos.x"), p("pos.y"), p("pos.z")),
                rot: [
                    antes.n("rot.x") as i32,
                    antes.n("rot.y") as i32,
                    antes.n("rot.z") as i32,
                ],
                rot_matriz,
                vida: antes.n("health") as i32,
                ..Default::default()
            };
            c.ia.alcance_vista = antes.get("ai.sightRange").unwrap_or(0) as i32;
            c.ia.alcance_oido = antes.get("ai.detectRange").unwrap_or(0) as i32;
            c.ia.fov = antes.get("ai.fovHalf").unwrap_or(0) as i32;
            // Lo que recibió `Ai_CanSee` en el nativo: el blanco y, por el alcance, si el jugador iba agachado
            // (`PL_CROUCHED`: tres cuartos del alcance).
            let (pos_j, alto_j, flags2_j, agachado_j) = match vista_nativa {
                Some((pos, alto, f2, alcance, _)) => {
                    let base = if qry == 11 {
                        c.ia.alcance_oido
                    } else {
                        c.ia.alcance_vista
                    };
                    (pos, alto, f2 as u32, qry != 18 && alcance != base)
                }
                None => ([pj[0], pj[1], pj[2]], 0, 0, false),
            };
            let h = antes.n("handle") as u32;
            let quien = Quien {
                yo: sim::entidad::Handle {
                    indice: h as u16,
                    generacion: (h >> 16) as u16,
                },
                // Su entidad no viene en los vectores; estas órdenes no la miran.
                def: 0,
                modelo: antes.n("def.id") as u32,
                clase,
                instancia: antes.n("instance") as i32,
            };
            let vista = Vista {
                otros: vec![Otro {
                    h: JUGADOR,
                    tipo: sim::enemigo::tipo::JUGADOR,
                    instancia: 0,
                    pos: Vec3Fx::new(Fx(pos_j[0]), Fx(pos_j[1]), Fx(pos_j[2])),
                    centro: [0; 3],
                    rot_y: 0,
                    alto: alto_j,
                    vida: pj[3],
                    // Muerto, con `OBJ_DEAD` (obj_collide.c:136, :203), como el `vivo` del juego.
                    vivo: pj[3] > 0,
                    roto: false,
                    sin_toques: 0,
                    invulnerable: 0,
                    agachado: agachado_j,
                    flags2: flags2_j,
                    banco: 0,
                    jugador: Some(0),
                    cabeceo: 0,
                    arma: 0,
                    anim_arma: 0,
                    bits: 0,
                }],
                ..Default::default()
            };
            let a0 = a.clone();
            let mut sal = Salida::default();
            let (s0, _) = semilla(l).unwrap_or((0, 0));
            let mut r = Rand::new(s0);
            let Some((sig, parar)) = sim::enemigo::orden_del_personaje(
                &niv.esc,
                quien,
                &mut c,
                &vista,
                Some(0),
                &mut sal,
                &mut a,
                j,
                &palabras,
                &mut r,
            ) else {
                cuenta.saltar("sin el modelo en el escenario");
                continue;
            };
            let mut f = diferencias(&a, &nat, m);
            if let Some((pos, alto, f2, alcance, ve)) = vista_nativa
                && !f.is_empty()
            {
                // La vista del port difiere de la del nativo: vale solo si es el ojo de la pose dibujada. El port
                // tiene que haber escrito lo que da su `puede_ver` con ese blanco (si no, no lo miró)...
                let blanco = Vec3Fx::new(Fx(pos[0]), Fx(pos[1]), Fx(pos[2]));
                let dst = a0.arg(1, mascara, palabras[1] as i32, &SinMundo::default());
                let suyo = niv
                    .esc
                    .actores
                    .iter()
                    .find(|x| x.id == quien.modelo)
                    .map(|actor| {
                        sim::enemigo::puede_ver(
                            &niv.esc,
                            &c,
                            sim::enemigo::foto_de(actor, &a0),
                            blanco,
                            alto,
                            f2 & 0x800 != 0,
                            alcance,
                        )
                    });
                let escrito = usize::try_from(dst)
                    .ok()
                    .and_then(|i| a.vars.get(i))
                    .copied();
                // ... y, con el ojo del C sacado de los datos del nativo, dar lo mismo que el nativo.
                let con_el_ojo = ojo_del_nativo(l, &antes).map(|o| {
                    sim::enemigo::desde_el_ojo(
                        &niv.esc,
                        &o,
                        c.ia.fov,
                        blanco,
                        alto,
                        f2 & 0x800 != 0,
                        alcance,
                    )
                });
                if suyo.is_some_and(|v| escrito == Some(i32::from(v))) && con_el_ojo == Some(ve) {
                    cuenta.saltar("el ojo de la pose dibujada (divergencia declarada)");
                    continue;
                }
            }
            let Some(vuelve) = l.vuelve.as_ref().and_then(ptr) else {
                cuenta.saltar("sin vuelta");
                continue;
            };
            let siguiente = match sig {
                Sig::Avanza(n) => Some(Ptr(op.0.clone(), op.1 + 4 * (1 + i64::from(n)))),
                Sig::Ir(u32::MAX) => Some(Ptr("ram".into(), 0)),
                Sig::Ir(p) => despues.base(j).map(|b| Ptr(b.0, b.1 + 4 * i64::from(p))),
                Sig::Queda => Some(op.clone()),
            };
            if siguiente.as_ref() != Some(&vuelve) {
                f.push(format!(
                    "siguiente: port {siguiente:?} ({sig:?}), nativo {vuelve:?}"
                ));
            }
            if parar != acaba(l) {
                f.push(format!("g_AnimYield: port {parar}, nativo {}", acaba(l)));
            }
            if nombre == "AnimCmd_SendMsgSelf" {
                let clave = (l.paso, format!("{:?}", arg_obj.valor));
                let k = vistos.entry(clave.clone()).or_default();
                let Some(id) = mensajes_del_nativo()
                    .get(corrida)
                    .and_then(|t| t.get(&clave))
                    .and_then(|v| v.get(*k))
                else {
                    cuenta.saltar("sin su Msg_Send en los vectores");
                    continue;
                };
                *k += 1;
                let esperado = vec![Mensaje::Mandar {
                    msg: *id as i32,
                    de: quien.yo,
                }];
                if sal.mensajes != esperado {
                    f.push(format!(
                        "mensajes: port {:?}, nativo {esperado:?}",
                        sal.mensajes
                    ));
                }
            } else if !sal.mensajes.is_empty() {
                f.push(format!("mensajes: port {:?}, nativo ninguno", sal.mensajes));
            }
            if f.is_empty() {
                cuenta.hechas += 1;
                con_el_muerto += usize::from(pj[3] <= 0);
            } else {
                cuenta.fallos.push(format!("{donde}: {}", f.join("; ")));
            }
        }
    }
    eprintln!(
        "{nombre}: {con_el_muerto} iguales con el jugador muerto; sin el jugador en la traza, por corrida: {sin_jugador:?}"
    );
    cuenta.cerrar(nombre, !todas.is_empty());
}

#[test]
fn anim_cmd_get_quadrant() {
    orden_con_el_mundo("AnimCmd_GetQuadrant");
}

#[test]
fn anim_cmd_find_scene_point() {
    orden_con_el_mundo("AnimCmd_FindScenePoint");
}

#[test]
fn anim_cmd_send_msg_self() {
    orden_con_el_mundo("AnimCmd_SendMsgSelf");
}

/// `AnimCmd_Query` sobre el jugador, vivo o muerto: por puntero (la variable 31) lo ve aunque esté muerto, y por
/// tipo no (`Obj_FindByType`).
#[test]
fn anim_cmd_query() {
    orden_con_el_mundo("AnimCmd_Query");
}

// ---------------------------------------------------------------------------------------------------------
// Los puntos de la escena.

/// La posición del jugador y su vida (`health`) por paso.
type Jugador = Arc<HashMap<u32, [i32; 4]>>;

/// La posición y la vida del jugador al acabar cada paso en la traza del nativo de la grabación de una corrida
/// (`grabaciones/oraculo/nivel_<corrida>.nativo`, la misma entrada que corrió el nativo de los vectores).
fn jugador_del_nativo(corrida: &str) -> Jugador {
    static TRAZAS: OnceLock<Mutex<HashMap<String, Jugador>>> = OnceLock::new();
    let m = TRAZAS.get_or_init(Default::default);
    if let Some(t) = m.lock().unwrap().get(corrida) {
        return t.clone();
    }
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    // `1_1` es `nivel_1_1`; las otras (`arma_fija_9_4`) van con su nombre.
    let archivo = if corrida.starts_with(|c: char| c.is_ascii_digit()) {
        format!("nivel_{corrida}.nativo")
    } else {
        format!("{corrida}.nativo")
    };
    let texto = std::fs::read_to_string(carpeta.join(archivo)).unwrap_or_default();
    let mut t = HashMap::new();
    for (paso, e) in oraculo::traza::estados(&texto).unwrap_or_default() {
        let c = |k: &str| e.numero(&format!("jugador.obj.pos.{k}")).map(|x| x as i32);
        let vida = e.numero("jugador.obj.health").map(|x| x as i32);
        if let (Some(x), Some(y), Some(z), Some(v)) = (c("x"), c("y"), c("z"), vida) {
            t.insert(paso, [x, y, z, v]);
        }
    }
    let t = Arc::new(t);
    m.lock().unwrap().insert(corrida.to_string(), t.clone());
    t
}

/// `Ai_FindScenePoint` es [`sim::enemigo::buscar_punto`] con los puntos del nivel, la posición del objeto antes de
/// la llamada y la del jugador al acabar el paso anterior: el jugador va detrás de los soldados en `g_pObjectList`
/// (`ObjList_InsertAfterCamera` pone a cada objeto nuevo justo detrás de la cámara), así que cuando piensa un soldado
/// el jugador aún no se ha movido en ese paso. Los puntos ocupados (`hUser`) no están en los vectores: las llamadas
/// que los miran (`skip` distinto de −1) se cuentan aparte.
#[test]
fn ai_find_scene_point() {
    use sim::fijo::{Fx, Vec3Fx};
    por_llamada("Ai_FindScenePoint", |corrida, l| {
        let arg = |k: &str| {
            l.args
                .iter()
                .find(|a| a.nombre == k)
                .and_then(|a| a.valor.numero())
                .map(|x| x as i32)
        };
        let (maxd, salta, mascara) = (
            arg("maxd").ok_or("sin maxd")?,
            arg("skip").ok_or("sin skip")?,
            arg("mask").ok_or("sin mask")?,
        );
        if salta != -1 {
            return Err("mira los puntos ocupados");
        }
        let o = |k: &str| campo(l, &format!("obj.{k}"), false).map(|x| Fx(x as i32));
        let pos = Vec3Fx::new(
            o("pos.x").ok_or("sin pos")?,
            o("pos.y").ok_or("sin pos")?,
            o("pos.z").ok_or("sin pos")?,
        );
        let j = *jugador_del_nativo(corrida)
            .get(&(l.paso - 1))
            .ok_or("sin el jugador en la traza")?;
        let jugador = Vec3Fx::new(Fx(j[0]), Fx(j[1]), Fx(j[2]));
        let niv = nivel(corrida);
        let port =
            sim::enemigo::buscar_punto(&niv.esc.puntos, pos, jugador, maxd, salta, mascara, |_| {
                false
            });
        let nat = l
            .vuelve
            .as_ref()
            .and_then(Valor::numero)
            .ok_or("sin vuelta")?;
        Ok(if i64::from(port) == nat {
            Vec::new()
        } else {
            vec![format!("vuelve: port {port}, nativo {nat}")]
        })
    });
}

/// `Ai_CanSee` es [`sim::enemigo::puede_ver`] con lo que le da el juego: el cuerpo (posición y giro del objeto,
/// mitad del campo de visión), la foto del fotograma de pose en curso del `Animador` del objeto y el blanco
/// (posición, altura y si va agachado), con el escenario del nivel. Los vectores son todos de soldados que miran al
/// jugador.
///
/// El ojo del C sale de `RenderObj_JointToWorld` con la matriz del objeto (`obj->m`, la que deja `Obj_UpdateMatrix`
/// al final del paso anterior) y las articulaciones de la última pose dibujada (`render.jointPos` y `render.pose`, que
/// solo pone `Obj_PoseSkeleton` al dibujar: todas a 0 si el objeto aún no se ha dibujado), y el port lo pone con la
/// pose sin mezclar del fotograma en curso en la simulación (divergencia declarada en `docs/divergencias.md`). Una
/// llamada en que el port da otra cosa cuenta como de esa divergencia solo si, con el ojo del C sacado de los datos
/// del nativo, el resto del port ([`sim::enemigo::desde_el_ojo`]) da lo mismo que el nativo.
#[test]
fn ai_can_see() {
    use sim::fijo::{Fx, Vec3Fx};
    let todas = vectores("Ai_CanSee");
    let mut cuenta = Cuenta::default();
    let mut motivos: BTreeMap<&str, usize> = BTreeMap::new();
    for (corrida, v) in &todas {
        let niv = nivel(corrida);
        for l in &v.llamadas {
            let e = Est::de(l, "obj", false);
            let t = Est::de(l, "target", false);
            let Some(m) = modelo(&niv, &e) else {
                cuenta.saltar("modelo sin programas en el port");
                continue;
            };
            let Some(actor) = niv
                .esc
                .actores
                .iter()
                .find(|a| e.get("def.id").map(|x| x as u32) == Some(a.id))
            else {
                cuenta.saltar("sin el personaje en el port");
                continue;
            };
            let a = animador(&e, m);
            let arg = |k: &str| {
                l.args
                    .iter()
                    .find(|x| x.nombre == k)
                    .and_then(|x| x.valor.numero())
                    .unwrap_or_else(|| panic!("falta el argumento {k}")) as i32
            };
            let mut c = sim::enemigo::Cuerpo {
                pos: Vec3Fx::new(
                    Fx(e.n("pos.x") as i32),
                    Fx(e.n("pos.y") as i32),
                    Fx(e.n("pos.z") as i32),
                ),
                rot: [
                    e.n("rot.x") as i32,
                    e.n("rot.y") as i32,
                    e.n("rot.z") as i32,
                ],
                ..Default::default()
            };
            c.ia.fov = e.n("ai.fovHalf") as i32;
            let blanco = Vec3Fx::new(
                Fx(t.n("pos.x") as i32),
                Fx(t.n("pos.y") as i32),
                Fx(t.n("pos.z") as i32),
            );
            let port = sim::enemigo::puede_ver(
                &niv.esc,
                &c,
                sim::enemigo::foto_de(actor, &a),
                blanco,
                t.n("height") as i32,
                t.n("flags2") & 0x800 != 0,
                arg("range"),
            );
            let nat = l.vuelve.as_ref().and_then(Valor::numero) == Some(1);
            if port == nat {
                cuenta.hechas += 1;
                continue;
            }
            let Some(ojo) = ojo_del_nativo(l, &e) else {
                cuenta.saltar("sin el ojo del nativo");
                continue;
            };
            let con_el_ojo = sim::enemigo::desde_el_ojo(
                &niv.esc,
                &ojo,
                c.ia.fov,
                blanco,
                t.n("height") as i32,
                t.n("flags2") & 0x800 != 0,
                arg("range"),
            );
            if con_el_ojo != nat {
                cuenta.fallos.push(format!(
                    "{corrida} llamada {} (paso {}): port {port}, nativo {nat}, y con el ojo del nativo {con_el_ojo}",
                    l.n, l.paso
                ));
                continue;
            }
            let sin_pose = (0..3).all(|i| {
                texto(l, &format!("obj.render.jointPos[{i}]"), false).as_deref() == Some("0,0,0")
            });
            let mt = [e.n("m.t[0]"), e.n("m.t[1]"), e.n("m.t[2]")];
            let pos = [e.n("pos.x") >> 16, e.n("pos.y") >> 16, e.n("pos.z") >> 16];
            let motivo = if sin_pose {
                "sin pose dibujada"
            } else if mt != pos {
                "matriz del paso anterior"
            } else {
                "pose dibujada (mezclada)"
            };
            *motivos.entry(motivo).or_default() += 1;
            eprintln!(
                "  {corrida} llamada {} (paso {}): port {port}, nativo {nat}; igual con el ojo del nativo ({motivo})",
                l.n, l.paso
            );
            cuenta.saltar("el ojo de la pose dibujada (divergencia declarada)");
        }
    }
    eprintln!("Ai_CanSee: llamadas del ojo dibujado por motivo {motivos:?}");
    cuenta.cerrar("Ai_CanSee", !todas.is_empty());
}

/// El ojo de `Ai_CanSee` en el C con los datos del nativo: `RenderObj_JointToWorld` de la articulación `eyeJoint`
/// sola y con el punto `{-100, 0, 15}` (girado por su cuaternión de `pose`, `prevPose` o `poseBuf`, el primero no
/// nulo), los dos con `obj->m`; mira hacia `ratan2` de la diferencia.
fn ojo_del_nativo(l: &Llamada, e: &Est) -> Option<sim::enemigo::Ojo> {
    let idx = e.get("ai.eyeJoint")?;
    let jp = svec(l, &format!("obj.render.jointPos[{idx}]"), false)?.map(i64::from);
    let q = ["pose", "prevPose", "poseBuf"].iter().find_map(|k| {
        if e.0
            .get(&format!("render.{k}"))
            .and_then(ptr)
            .is_none_or(|p| p.nulo())
        {
            return None;
        }
        quat(l, &format!("obj.render.{k}[{idx}]"), false)
    })?;
    let mut m = [[0i64; 3]; 3];
    for (i, f) in m.iter_mut().enumerate() {
        for (j, x) in f.iter_mut().enumerate() {
            *x = e.get(&format!("m.m[{i}][{j}]"))?;
        }
    }
    let t = [e.get("m.t[0]")?, e.get("m.t[1]")?, e.get("m.t[2]")?];
    // `gte_rt` con `sf`: (TR·4096 + R·v) >> 12, guardado en 16 bits (`gte_stsv_mac`).
    let rt = |r: &[[i64; 3]; 3], tr: [i64; 3], v: [i64; 3]| -> [i64; 3] {
        std::array::from_fn(|i| {
            i64::from((((tr[i] << 12) + (0..3).map(|j| r[i][j] * v[j]).sum::<i64>()) >> 12) as i16)
        })
    };
    let qm = assets::bsd::pose::quat_matrix(q).map(|f| f.map(i64::from));
    let ojo = rt(&m, t, jp);
    let delante = rt(&m, t, rt(&qm, jp, [-100, 0, 15]));
    Some(sim::enemigo::Ojo {
        pos: ojo.map(|x| x as i32),
        frente: sim::trig::ratan2((delante[0] - ojo[0]) as i32, (delante[2] - ojo[2]) as i32),
    })
}

// ---------------------------------------------------------------------------------------------------------
// Los acoples.

/// `Attachment_VertWorldPos` desde `Weapon_GetBarrelPoints` (la boca y la cola del arma de un soldado) es
/// [`sim::enemigo::vertice_en_el_mundo`] con el acople del nativo (banderas, articulación, posición, giro y matriz)
/// y el vértice del cañón del arma (`ArmaEnemigo::cana`, los vértices `barrelRear` y `barrelTip` de su modelo). Los
/// vectores no dicen de qué modelo es el acople: vale el arma del nivel cuyo vértice de ese índice da la salida del
/// nativo, y la llamada falla si ninguna la da. Las de `Flash_Draw` colocan el fogonazo al dibujar (el port lo
/// dibuja en `app`) y se cuentan aparte.
#[test]
fn attachment_vert_world_pos() {
    por_llamada("Attachment_VertWorldPos", |corrida, l| {
        if l.desde.as_deref() != Some("Weapon_GetBarrelPoints") {
            return Err("el fogonazo (Flash_Draw)");
        }
        let n = |k: &str| campo(l, &format!("part.{k}"), false).ok_or("falta un campo del acople");
        let point = l
            .args
            .iter()
            .find(|a| a.nombre == "point")
            .and_then(|a| a.valor.numero())
            .ok_or("sin point")? as i32;
        let mut a = sim::acople::Acople::new(1);
        a.flags = n("flags")? as u8;
        a.junta = n("joint")? as i32;
        a.pos = [n("pos.x")? as i32, n("pos.y")? as i32, n("pos.z")? as i32];
        a.rot = [n("rot.x")? as i32, n("rot.y")? as i32, n("rot.z")? as i32];
        for (i, f) in a.m.iter_mut().enumerate() {
            for (j, x) in f.iter_mut().enumerate() {
                *x = n(&format!("mtx.m[{i}][{j}]"))? as i32;
            }
        }
        let b = l.bytes_despues.get("out").ok_or("sin la salida")?;
        let h = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
        let nat = [h(0), h(1), h(2)];
        let niv = nivel(corrida);
        let mut vistos = Vec::new();
        for w in &niv.esc.armas_enemigo {
            let Some([atras, boca]) = w.cana else {
                continue;
            };
            for (idx, v) in [(w.atras, atras), (w.boca, boca)] {
                if idx != point {
                    continue;
                }
                let port = sim::enemigo::vertice_en_el_mundo(&a, v).map(|x| x as i16);
                if port == nat {
                    return Ok(Vec::new());
                }
                vistos.push(port);
            }
        }
        Ok(vec![format!(
            "nativo {nat:?}; el port, con los vértices {point} de las armas: {vistos:?}"
        )])
    });
}

/// `Obj_JointPos` desde `Obj_UpdateBounds` (`obj_collide.c:1252`: la articulación `boundJoint`, sin desplazamiento
/// ni matriz) es [`sim::enemigo::centro_de`] con la articulación de la última pose dibujada del nativo, como en
/// [`render_obj_joint_to_world`]. Las de `Weapon_GetBarrelPoints` (el cohete) y `Ai_CanSee` colocan con la pose de la
/// simulación (divergencia declarada; el ojo lo mira [`ai_can_see`]) y se cuentan aparte.
#[test]
fn obj_joint_pos() {
    use sim::fijo::{Fx, Vec3Fx};
    por_llamada("Obj_JointPos", |_, l| {
        if l.desde.as_deref() != Some("Obj_UpdateBounds") {
            return Err("con la pose de la simulación (divergencia declarada)");
        }
        let arg = |k: &str| {
            l.args
                .iter()
                .find(|a| a.nombre == k)
                .map(|a| a.valor.clone())
        };
        let nulo = |k: &str| arg(k).and_then(|v| ptr(&v)).is_none_or(|p| p.nulo());
        if !nulo("offset") || !nulo("mt") {
            return Err("con desplazamiento o matriz");
        }
        let idx = arg("joint").and_then(|v| v.numero()).ok_or("sin joint")?;
        if Some(idx) != campo(l, "obj.boundJoint", false) || idx != 0 {
            return Err("otra articulación");
        }
        if campo(l, "obj.type", false) == Some(1) {
            return Err("el jugador");
        }
        let j =
            svec(l, &format!("obj.render.jointPos[{idx}]"), false).ok_or("sin la articulación")?;
        let o = |k: &str| campo(l, &format!("obj.{k}"), false).map(|x| x as i32);
        let c = sim::enemigo::Cuerpo {
            pos: Vec3Fx::new(
                Fx(o("pos.x").ok_or("sin pos")?),
                Fx(o("pos.y").ok_or("sin pos")?),
                Fx(o("pos.z").ok_or("sin pos")?),
            ),
            rot: [
                o("rot.x").unwrap_or(0),
                o("rot.y").unwrap_or(0),
                o("rot.z").unwrap_or(0),
            ],
            junta0: Some(j),
            ..Default::default()
        };
        let port = sim::enemigo::centro_de(&c, 0);
        let b = l
            .bytes_despues
            .get("out")
            .or_else(|| l.bytes.get("out"))
            .ok_or("sin la salida")?;
        let h = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
        let nat = [h(0), h(1), h(2)];
        Ok(if port == nat {
            Vec::new()
        } else {
            vec![format!("port {port:?}, nativo {nat:?}")]
        })
    });
}
