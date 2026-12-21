//! Tanda T5 (M03): los enemigos (`enemy.c`, `enemy_attach.c`, `enemy_pool.c`, `dog.c`, `blood.c`), su vista y
//! sus caminos (`ai_sight.c`), los recogibles (`pickup.c`) y el V2 (`v2.c`) del port frente a los vectores del
//! nativo del decomp (`tools/nativo --vectores`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t5`, una
//! subcarpeta por grabación con los `<función>.txt`; su `LEEME.md` dice cómo se hacen). Sin la variable o sin el
//! disco (`OPENPATTERSON_DISC`, de donde salen la tabla de `ratan2` y los niveles), las pruebas se saltan con un
//! aviso.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::fijo::{Fx, Vec3Fx};

// ---------------------------------------------------------------------------------------------------------
// Vectores, disco y niveles.

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`): el nombre de la carpeta (la grabación) y la
/// carpeta del archivo. Se leen de una en una ([`leer`]): los de `--vectores-ctl` pasan de cientos de MB.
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

/// Los vectores de `nombre` de una corrida (de [`vectores`]).
fn leer(dir: &std::path::Path, nombre: &str) -> Vectores {
    Vectores::de_carpeta(dir, nombre).unwrap()
}

/// La tabla de `ratan2` del disco, una vez por proceso.
fn libgte() {
    static HECHO: OnceLock<()> = OnceLock::new();
    HECHO.get_or_init(|| {
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
        game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    });
}

/// Lo que se usa de un nivel.
struct Nivel {
    /// El escenario como lo monta el juego (`game::escenario::escenario`).
    esc: sim::escenario::Escenario,
}

/// El nivel de una corrida (`1_1`, `arma_fija_9_4`, `level2p_12_1`: los dos últimos números), cargado una vez por
/// proceso.
fn nivel(corrida: &str) -> Arc<Nivel> {
    static NIVELES: OnceLock<Mutex<HashMap<String, Arc<Nivel>>>> = OnceLock::new();
    let partes: Vec<&str> = corrida.split('_').collect();
    let id = partes[partes.len().saturating_sub(2)..].join("_");
    let m = NIVELES.get_or_init(Default::default);
    if let Some(n) = m.lock().unwrap().get(&id) {
        return n.clone();
    }
    libgte();
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    let n = game::nivel::cargar(&mut d, &id).expect("cargar el nivel");
    let esc = game::escenario::escenario(&n);
    let n = Arc::new(Nivel { esc });
    m.lock().unwrap().insert(id, n.clone());
    n
}

// ---------------------------------------------------------------------------------------------------------
// Lectura de las llamadas.

/// La cuenta de una prueba: comparadas, saltadas por motivo y fallos.
#[derive(Default)]
struct Cuenta {
    hechas: usize,
    /// De las comparadas, en cuántas no se miró el azar por el tono de un sonido ([`SIN_TONO`]).
    sin_tono: usize,
    saltadas: BTreeMap<&'static str, usize>,
    fallos: Vec<String>,
}

/// La marca de una llamada en la que el azar que gasta solo difiere por el tono de los sonidos que salen con voz
/// (`Sound_StartVoice`, sound.c:269: `rand() % k`), que en el port pone la aplicación con su generador: divergencia
/// declarada «El azar del tono y del volumen es cosmético». Todo lo demás de la llamada se compara; se cuentan
/// aparte.
const SIN_TONO: &str = "\u{1}sin el azar del tono";

/// El azar que gastó una llamada (de `rand`, el estado del port tras ella, al nativo, `despues`), salvo que solo
/// difiera por el de los `con_tono` sonidos con tono al azar: entonces lo marca ([`SIN_TONO`]).
fn azar_sin_tono(d: &mut Vec<String>, rand: &sim::rand::Rand, despues: u32, con_tono: usize) {
    let mut tras = rand.clone();
    let mut azar = Vec::new();
    for _ in 0..=con_tono {
        azar.push(tras.estado());
        tras.rand();
    }
    if azar[0] != despues && azar.contains(&despues) {
        d.push(SIN_TONO.into());
    } else {
        dif(d, "azar", rand.estado(), despues);
    }
}

impl Cuenta {
    fn saltar(&mut self, motivo: &'static str) {
        *self.saltadas.entry(motivo).or_default() += 1;
    }

    /// Suma la cuenta `otra` (la de la corrida siguiente) a esta.
    fn juntar(&mut self, otra: Cuenta) {
        self.hechas += otra.hechas;
        self.sin_tono += otra.sin_tono;
        for (m, k) in otra.saltadas {
            *self.saltadas.entry(m).or_default() += k;
        }
        self.fallos.extend(otra.fallos);
    }

    fn cerrar(self, nombre: &str, hay: bool) {
        eprintln!(
            "{nombre}: {} llamadas comparadas ({} sin el azar del tono); saltadas {:?}",
            self.hechas, self.sin_tono, self.saltadas
        );
        // `ORACULO_FALLOS`: cuántas diferencias se escriben (10 si no se da).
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

/// Las llamadas de `nombre` en todas las corridas, con la corrida; `f` da las diferencias o el motivo para dejar
/// la llamada fuera de la cuenta.
fn por_llamada(
    nombre: &str,
    f: impl Fn(&str, &Llamada) -> Result<Vec<String>, &'static str> + Sync,
) {
    por_llamada_como(nombre, nombre, f);
}

/// [`por_llamada`] con otro nombre en la cuenta (`etiqueta`), para otra prueba de los vectores de `nombre`.
fn por_llamada_como(
    nombre: &str,
    etiqueta: &str,
    f: impl Fn(&str, &Llamada) -> Result<Vec<String>, &'static str> + Sync,
) {
    let todas = vectores(nombre);
    let contar = |cuenta: &mut Cuenta, corrida: &str, l: &Llamada| match f(corrida, l) {
        Ok(mut d) if d.iter().any(|x| x == SIN_TONO) => {
            d.retain(|x| x != SIN_TONO);
            if d.is_empty() {
                cuenta.hechas += 1;
                cuenta.sin_tono += 1;
            } else {
                cuenta.fallos.push(format!(
                    "{corrida} llamada {} (paso {}, sin el azar del tono): {}",
                    l.n,
                    l.paso,
                    d.join("; ")
                ));
            }
        }
        Ok(d) if d.is_empty() => cuenta.hechas += 1,
        Ok(d) => cuenta.fallos.push(format!(
            "{corrida} llamada {} (paso {}): {}",
            l.n,
            l.paso,
            d.join("; ")
        )),
        Err(m) => cuenta.saltar(m),
    };
    // Las corridas se reparten entre unos pocos hilos, y cada una se lee por flujo
    // ([`Vectores::recorrer`]): las funciones grandes (cientos de MB por nivel) no dejan a los
    // demás hilos parados al final ni llenan la memoria. Las cuentas se juntan en el orden de las
    // corridas, y salen igual que corriéndolas de una en una.
    let siguiente = AtomicUsize::new(0);
    let cuentas: Mutex<Vec<Option<Cuenta>>> = Mutex::new(todas.iter().map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..HILOS_POR_PRUEBA.min(todas.len()) {
            s.spawn(|| {
                loop {
                    let i = siguiente.fetch_add(1, Ordering::Relaxed);
                    let Some((corrida, dir)) = todas.get(i) else {
                        break;
                    };
                    let mut c = Cuenta::default();
                    Vectores::recorrer(dir, nombre, |l| contar(&mut c, corrida, l)).unwrap();
                    cuentas.lock().unwrap()[i] = Some(c);
                }
            });
        }
    });
    let mut cuenta = Cuenta::default();
    for c in cuentas.into_inner().unwrap() {
        cuenta.juntar(c.unwrap());
    }
    cuenta.cerrar(etiqueta, !todas.is_empty());
}

/// Cuántos hilos reparten las corridas de una prueba de [`por_llamada`].
const HILOS_POR_PRUEBA: usize = 3;

/// Un campo numérico de la llamada, antes (`despues` falso) o después.
fn campo(l: &Llamada, k: &str, despues: bool) -> Option<i64> {
    let v = if despues {
        l.despues.get(k).or_else(|| l.antes.get(k))
    } else {
        l.antes.get(k)
    };
    v.and_then(Valor::numero)
}

/// Un argumento numérico.
fn arg(l: &Llamada, k: &str) -> Option<i64> {
    l.arg(k)?.valor.numero()
}

/// Lo que devuelve, si es un número.
fn vuelve(l: &Llamada) -> Option<i64> {
    l.vuelve.as_ref().and_then(Valor::numero)
}

/// Los bytes de `*{arg}[0..32]` (lo apuntado por un puntero sin tipo) antes o después de la llamada.
fn bytes<'a>(l: &'a Llamada, arg: &str, despues: bool) -> Option<&'a [u8]> {
    let m = if despues { &l.bytes_despues } else { &l.bytes };
    m.get(arg).map(Vec::as_slice)
}

/// El `s16` número `i` de unos bytes.
fn s16(b: &[u8], i: usize) -> Option<i16> {
    Some(i16::from_le_bytes([*b.get(2 * i)?, *b.get(2 * i + 1)?]))
}

/// El `s32` número `i` de unos bytes.
fn s32(b: &[u8], i: usize) -> Option<i32> {
    let c = b.get(4 * i..4 * i + 4)?;
    Some(i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

/// Un `SVECTOR` apuntado por el argumento sin tipo `arg`.
fn svec_arg(l: &Llamada, arg: &str) -> Option<[i16; 3]> {
    let b = bytes(l, arg, false)?;
    Some([s16(b, 0)?, s16(b, 1)?, s16(b, 2)?])
}

/// Un `Vec3` (`{k}.x`, `.y`, `.z`).
fn vec3(l: &Llamada, k: &str, despues: bool) -> Option<[i32; 3]> {
    let c = |e: &str| campo(l, &format!("{k}.{e}"), despues).map(|x| x as i32);
    Some([c("x")?, c("y")?, c("z")?])
}

/// Un `Vec3` de posición (16.16).
fn pos(l: &Llamada, k: &str, despues: bool) -> Option<Vec3Fx> {
    let [x, y, z] = vec3(l, k, despues)?;
    Some(Vec3Fx::new(Fx(x), Fx(y), Fx(z)))
}

/// Un `MATRIX` (`{k}.m[i][j]`).
fn matriz(l: &Llamada, k: &str, despues: bool) -> Option<[[i32; 3]; 3]> {
    let mut m = [[0; 3]; 3];
    for (i, f) in m.iter_mut().enumerate() {
        for (j, x) in f.iter_mut().enumerate() {
            *x = campo(l, &format!("{k}.m[{i}][{j}]"), despues)? as i32;
        }
    }
    Some(m)
}

/// Los ángulos (16.16) cuya matriz `rot_yxz` (`Obj_UpdateMatrix` con escala 1) es `m`: primero los de `rot`, luego
/// los de `rot` con otra guiñada.
fn angulos_de(m: &[[i32; 3]; 3], rot: [i32; 3]) -> Option<[i32; 3]> {
    let r = rot.map(|a| a >> 16);
    if sim::gte::rot_yxz(r) == *m {
        return Some(rot);
    }
    (0..4096).find_map(|y| {
        let a = [r[0], y, r[2]];
        (sim::gte::rot_yxz(a) == *m).then(|| a.map(|x| x << 16))
    })
}

/// El cuerpo de un personaje del port con lo del `Obj` del nativo que miran las funciones de su vista: la
/// posición, el giro y el de su matriz (`obj->m`).
fn cuerpo(l: &Llamada, o: &str) -> Result<sim::enemigo::Cuerpo, &'static str> {
    let p = pos(l, &format!("{o}.pos"), false).ok_or("sin posición")?;
    let rot = vec3(l, &format!("{o}.rot"), false).ok_or("sin giro")?;
    let m = matriz(l, &format!("{o}.m"), false).ok_or("sin matriz")?;
    let rot_matriz = angulos_de(&m, rot).ok_or("matriz que no es de un giro")?;
    Ok(sim::enemigo::Cuerpo {
        pos: p,
        rot,
        rot_matriz,
        ..Default::default()
    })
}

/// Las diferencias de dos valores con nombre.
fn dif<T: PartialEq + std::fmt::Debug>(d: &mut Vec<String>, k: &str, port: T, nat: T) {
    if port != nat {
        d.push(format!("{k}: port {port:?}, nativo {nat:?}"));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Ángulos, distancias y cuadrantes (`ai_sight.c`, `Obj_DistXZ`).

/// `Angle_Wrap` es `enemigo::envolver` (lo que usan `Ai_CanSee` y `AnimCmd_GetScenePoint` del port).
#[test]
fn angle_wrap() {
    por_llamada("Angle_Wrap", |_, l| {
        let a = arg(l, "a").ok_or("sin argumento")?;
        let mut d = Vec::new();
        dif(
            &mut d,
            "vuelve",
            Some(i64::from(sim::enemigo::envolver(a as i32))),
            vuelve(l),
        );
        Ok(d)
    });
}

/// `Abs` solo la llama `Vec_ApproxLen`, que es `enemigo::aprox`: el valor absoluto de cada componente que hace
/// `aprox` es el de un vector con esa sola componente.
#[test]
fn abs() {
    por_llamada("Abs", |_, l| {
        let x = arg(l, "x").ok_or("sin argumento")?;
        if l.desde.as_deref() != Some("Vec_ApproxLen") {
            return Err("desde otra función");
        }
        let mut d = Vec::new();
        dif(
            &mut d,
            "vuelve",
            Some(i64::from(sim::enemigo::aprox([x as i32, 0, 0]))),
            vuelve(l),
        );
        Ok(d)
    });
}

/// `Vec_ApproxLen` es `enemigo::aprox`.
#[test]
fn vec_approx_len() {
    por_llamada("Vec_ApproxLen", |_, l| {
        let v = svec_arg(l, "vec").ok_or("sin vector")?;
        let mut d = Vec::new();
        dif(
            &mut d,
            "vuelve",
            Some(i64::from(sim::enemigo::aprox(v.map(i32::from)))),
            vuelve(l),
        );
        Ok(d)
    });
}

/// `Obj_DistXZ` con la función del port de cada sitio que la llama: la escalera (`Ladder_Update`,
/// `inl_LadderCheck`) es `jugador::distancia_xz`; la explosión cerca del jugador (`Player_OnDamage`),
/// `proyectil::distancia_a_explosion`; los demás (`Enemy_SetAttachments`, `Projectile_OnCollide`,
/// `Grenade_HandleRequests`), `enemigo::distancia_xz`.
#[test]
fn obj_dist_xz() {
    por_llamada("Obj_DistXZ", |_, l| {
        let (Some(a), Some(b)) = (pos(l, "obj.pos", false), pos(l, "other.pos", false)) else {
            return Err("sin posiciones");
        };
        let port = match l.desde.as_deref() {
            Some("Ladder_Update" | "inl_LadderCheck") => sim::jugador::distancia_xz(a, b),
            Some("Player_OnDamage") => sim::proyectil::distancia_a_explosion(a, b),
            _ => sim::enemigo::distancia_xz(a, b),
        };
        let mut d = Vec::new();
        dif(&mut d, "vuelve", Some(i64::from(port)), vuelve(l));
        Ok(d)
    });
}

/// `Obj_QuadrantOf` es `enemigo::cuadrante`: el cuadrante y el ángulo (`outYaw`) del punto `vec` respecto al
/// frente de la matriz del objeto (`obj->m`).
#[test]
fn obj_quadrant_of() {
    por_llamada("Obj_QuadrantOf", |_, l| {
        libgte();
        let c = cuerpo(l, "obj")?;
        let v = svec_arg(l, "vec").ok_or("sin vector")?;
        let yaw = bytes(l, "outYaw", true)
            .and_then(|b| s32(b, 0))
            .ok_or("sin outYaw")?;
        let (q, g) = sim::enemigo::cuadrante(&c, v.map(i32::from));
        let mut d = Vec::new();
        dif(&mut d, "vuelve", Some(i64::from(q)), vuelve(l));
        dif(&mut d, "outYaw", g, yaw);
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// El azar de los enemigos (`RAND_SIGNED`, `inl_Jitter`).

/// La semilla de `rand` antes y después de la llamada (`mem … (ram:800CA2A4)`); sin la línea, no cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    let m = l.mem.iter().find(|m| m.nombre.contains("ram:800CA2A4"))?;
    Some((m.antes.numero()? as u32, m.despues.numero()? as u32))
}

/// `inl_RandSigned` (el giro al azar de `Attachment_Launch`) es `Rand::con_signo`.
#[test]
fn inl_rand_signed() {
    por_llamada("inl_RandSigned", |_, l| {
        let r = arg(l, "r").ok_or("sin argumento")? as i32;
        let Some((antes, despues)) = semilla(l) else {
            return Err("sin semilla (no gasta)");
        };
        let mut rand = sim::rand::Rand::new(antes);
        let v = rand.con_signo(r);
        let mut d = Vec::new();
        dif(&mut d, "vuelve", Some(i64::from(v)), vuelve(l));
        dif(&mut d, "semilla", rand.estado(), despues);
        Ok(d)
    });
}

/// `inl_Jitter` (la dispersión de los tiros de `Enemy_Fire`) es `enemigo::con_temblor`, la que usa el disparo del
/// soldado (`Tiro::temblar`).
#[test]
fn inl_jitter() {
    por_llamada("inl_Jitter", |_, l| {
        let x = arg(l, "x").ok_or("sin argumento")? as i32;
        let s = arg(l, "s").ok_or("sin argumento")? as i32;
        let (antes, despues) = semilla(l).ok_or("sin semilla")?;
        let mut rand = sim::rand::Rand::new(antes);
        let v = sim::enemigo::con_temblor(x, s, &mut rand);
        let mut d = Vec::new();
        dif(&mut d, "vuelve", Some(i64::from(v)), vuelve(l));
        dif(&mut d, "semilla", rand.estado(), despues);
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// Tablas: armas de los enemigos y clases de recogibles.

/// `inl_EnemyWeapon` es `Escenario::armas_enemigo` (de `game::escenario::armas_enemigo`): cada campo que usa
/// `Enemy_Fire`.
#[test]
fn inl_enemy_weapon() {
    por_llamada("inl_EnemyWeapon", |corrida, l| {
        let w = arg(l, "w").ok_or("sin argumento")? as usize;
        let niv = nivel(corrida);
        let Some(a) = niv.esc.armas_enemigo.get(w) else {
            return Ok(vec![format!("el port no tiene el arma {w}")]);
        };
        let c = |k: &str| campo(l, &format!("vuelve.{k}"), true).map(|x| x as i32);
        let mut d = Vec::new();
        dif(&mut d, "model", Some(a.modelo as i32), c("model"));
        dif(
            &mut d,
            "kind",
            Some(a.cohete),
            c("kind").map(|k| k == 0x1773),
        );
        dif(&mut d, "barrelRear", Some(a.atras), c("barrelRear"));
        dif(&mut d, "barrelTip", Some(a.boca), c("barrelTip"));
        dif(&mut d, "shotWait", Some(a.espera), c("shotWait"));
        dif(&mut d, "shotWaitRnd", Some(a.espera_azar), c("shotWaitRnd"));
        dif(&mut d, "burst", Some(a.rafaga), c("burst"));
        dif(&mut d, "burstRnd", Some(a.rafaga_azar), c("burstRnd"));
        dif(&mut d, "pause", Some(a.pausa), c("pause"));
        dif(&mut d, "pauseRnd", Some(a.pausa_azar), c("pauseRnd"));
        dif(&mut d, "snd", Some(a.sonido), c("snd"));
        dif(&mut d, "sndBank", Some(a.banco), c("sndBank"));
        Ok(d)
    });
}

/// `Pickup_FindKind` es `Escenario::clase_recogible`, y el modelo el de esa clase (`ClaseRecogible::modelo`); sin
/// clase, no toca nada.
#[test]
fn pickup_find_kind() {
    por_llamada("Pickup_FindKind", |corrida, l| {
        let hash = arg(l, "hash").ok_or("sin argumento")? as i32;
        let (Some(i0), Some(i1), Some(m0), Some(m1)) = (
            bytes(l, "outIdx", false),
            bytes(l, "outIdx", true),
            bytes(l, "outModel", false),
            bytes(l, "outModel", true),
        ) else {
            return Err("sin salidas");
        };
        let niv = nivel(corrida);
        let k = niv.esc.clase_recogible(hash as u32);
        let mut d = Vec::new();
        match k {
            Some(k) => {
                let modelo = niv.esc.recogibles[usize::from(k)]
                    .modelo
                    .map_or(0, |m| m as i32);
                dif(&mut d, "outIdx", Some(i32::from(k)), s32(i1, 0));
                dif(&mut d, "outModel", Some(modelo), s32(m1, 0));
            }
            None => {
                dif(&mut d, "outIdx (sin tocar)", s32(i0, 0), s32(i1, 0));
                dif(&mut d, "outModel (sin tocar)", s32(m0, 0), s32(m1, 0));
            }
        }
        Ok(d)
    });
}

/// `HealthPickup_Init` es `recogible::salud_de_la_clase`, la que usa el escenario al leer las clases de recogible: la
/// salud de la cantimplora, el botiquín y el grande.
#[test]
fn health_pickup_init() {
    por_llamada("HealthPickup_Init", |_, l| {
        let k = campo(l, "pickup.kind", false).ok_or("sin clase")?;
        let nat = campo(l, "pickup.amount", true);
        // Sin salud para la clase, el C no toca la cantidad: queda la de antes.
        let port = u8::try_from(k)
            .ok()
            .and_then(sim::recogible::salud_de_la_clase)
            .map(i64::from)
            .or(campo(l, "pickup.amount", false));
        let mut d = Vec::new();
        dif(&mut d, "amount", port, nat);
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// Acoples (`enemy_attach.c`).

/// Un acople del port con los campos del `Attachment` `a` del nativo.
fn acople(l: &Llamada, a: &str, despues: bool) -> Option<sim::acople::Acople> {
    let c = |k: &str| campo(l, &format!("{a}.{k}"), despues).map(|x| x as i32);
    let off = |k: &str| c(&format!("offset.{k}")).map(|x| x as i16);
    Some(sim::acople::Acople {
        flags: c("flags")? as u8,
        modelo: 0,
        junta: c("joint")?,
        offset: [off("vx")?, off("vy")?, off("vz")?],
        vida: c("life")?,
        botes: c("bounces")?,
        max_botes: c("maxBounces")?,
        roce: c("friction")?,
        gravedad: c("gravity")?,
        vel: vec3(l, &format!("{a}.vel"), despues)?,
        pos: vec3(l, &format!("{a}.pos"), despues)?,
        previa: vec3(l, &format!("{a}.prevPos"), despues)?,
        giro: vec3(l, &format!("{a}.spin"), despues)?,
        rot: vec3(l, &format!("{a}.rot"), despues)?,
        m: matriz(l, &format!("{a}.mtx"), despues).unwrap_or_default(),
    })
}

/// Las diferencias entre el acople del port y el del nativo después de la llamada (sin el modelo, que el
/// `Attachment` lleva en su `RenderObj`).
fn dif_acople(d: &mut Vec<String>, port: &sim::acople::Acople, nat: &sim::acople::Acople) {
    dif(d, "flags", port.flags, nat.flags);
    dif(d, "joint", port.junta, nat.junta);
    dif(d, "life", port.vida, nat.vida);
    dif(d, "bounces", port.botes, nat.botes);
    dif(d, "maxBounces", port.max_botes, nat.max_botes);
    dif(d, "friction", port.roce, nat.roce);
    dif(d, "gravity", port.gravedad, nat.gravedad);
    dif(d, "vel", port.vel, nat.vel);
    dif(d, "pos", port.pos, nat.pos);
    dif(d, "prevPos", port.previa, nat.previa);
    dif(d, "spin", port.giro, nat.giro);
    dif(d, "rot", port.rot, nat.rot);
    dif(d, "mtx", port.m, nat.m);
}

/// `Matrix_ToAngles` es `Acople::angulos_de_la_matriz`.
#[test]
fn matrix_to_angles() {
    por_llamada("Matrix_ToAngles", |_, l| {
        libgte();
        let a = acople(l, "att", false).ok_or("sin acople")?;
        let nat = vec3(l, "ang", true).ok_or("sin ángulos")?;
        let mut d = Vec::new();
        dif(&mut d, "ang", a.angulos_de_la_matriz(), nat);
        Ok(d)
    });
}

/// El jugador `obj` como lo ve un soldado del port (`enemigo::Otro`), con su giro y su cabeceo.
fn otro_jugador(l: &Llamada, o: &str) -> Option<sim::enemigo::Otro> {
    let rot = vec3(l, &format!("{o}.rot"), false)?;
    Some(sim::enemigo::Otro {
        h: sim::entidad::Handle {
            indice: 0,
            generacion: 0,
        },
        tipo: sim::enemigo::tipo::JUGADOR,
        instancia: 0,
        pos: pos(l, &format!("{o}.pos"), false)?,
        centro: [0; 3],
        rot_y: rot[1],
        alto: 0,
        vida: 0,
        vivo: true,
        roto: false,
        sin_toques: 0,
        invulnerable: 0,
        agachado: false,
        flags2: 0,
        banco: 0,
        jugador: Some(0),
        cabeceo: rot[0],
        arma: 0,
        anim_arma: -1,
        bits: 0,
    })
}

/// `Attachment_Launch` es `Acople::lanzar` con la definición de la suelta (`Suelta`) que dan los argumentos y el
/// frente del jugador que lo hace saltar (`enemigo::frente`, el `g_pPlayerObj` que recibe).
#[test]
fn attachment_launch() {
    por_llamada("Attachment_Launch", |_, l| {
        libgte();
        let mut a = acople(l, "att", false).ok_or("sin acople")?;
        let nat = acople(l, "att", true).ok_or("sin acople")?;
        let g = |k: &str| arg(l, k).map(|x| x as i32);
        let s = sim::escenario::Suelta {
            rapidez: g("speed").ok_or("sin argumentos")?,
            vel_y: g("velY").ok_or("sin argumentos")?,
            vida: g("life").ok_or("sin argumentos")?,
            roce: g("friction").ok_or("sin argumentos")?,
            gravedad: g("gravity").ok_or("sin argumentos")?,
            botes: g("maxBounces").ok_or("sin argumentos")?,
            giro: g("spinRange").ok_or("sin argumentos")?,
            ..Default::default()
        };
        let flags = g("flags").ok_or("sin argumentos")?;
        let j = otro_jugador(l, "obj").ok_or("sin jugador")?;
        let vista = sim::enemigo::Vista {
            otros: vec![j],
            ..Default::default()
        };
        let frente = sim::enemigo::frente(&vista, Some(0));
        let (antes, despues) = semilla(l).unwrap_or((0, 0));
        let mut rand = sim::rand::Rand::new(antes);
        a.lanzar(&s, frente, flags, &mut rand);
        let mut d = Vec::new();
        // El frente es la columna z de la matriz del jugador (`m[0][2]`, `m[2][2]`), con su cabeceo: con la
        // rapidez 10 de estas llamadas la velocidad lo redondea, así que se compara también el frente.
        let m = |k: &str| campo(l, &format!("obj.m.m[{k}][2]"), false);
        dif(&mut d, "frente x", Some(i64::from(frente[0])), m("0"));
        dif(&mut d, "frente z", Some(i64::from(frente[1])), m("2"));
        dif_acople(&mut d, &a, &nat);
        if semilla(l).is_some() {
            dif(&mut d, "semilla", rand.estado(), despues);
        } else {
            dif(&mut d, "semilla (sin gastar)", rand.estado(), 0);
        }
        Ok(d)
    });
}

/// `Attachment_Fall` es `Acople::caer` con el suelo del nivel (`Coll_WorldFloorAt`) y el `floor` que recibe (la
/// altura de su dueño).
#[test]
fn attachment_fall() {
    por_llamada("Attachment_Fall", |corrida, l| {
        let niv = nivel(corrida);
        let mut a = acople(l, "att", false).ok_or("sin acople")?;
        let nat = acople(l, "att", true).ok_or("sin acople")?;
        let suelo = arg(l, "floor").ok_or("sin suelo")? as i32;
        let bota = a.caer(&niv.esc, suelo);
        let mut d = Vec::new();
        dif(&mut d, "vuelve", Some(i64::from(bota)), vuelve(l));
        dif_acople(&mut d, &a, &nat);
        Ok(d)
    });
}

/// `Bullet_PullBack` es `enemigo::retroceso` (lo que hace `retroceder` con la bala del soldado), con el rumbo de la
/// bala (`rot.y`, `rot.x`) del que el port saca su dirección (`proyectil::direccion`, la columna z de su matriz en
/// el C). `prevPos` no se compara: el C no lo toca y el port lo deja en la bala retrasada, pero los dos lo
/// rehacen al empezar el primer paso de la bala, antes de leerlo.
#[test]
fn bullet_pull_back() {
    por_llamada("Bullet_PullBack", |_, l| {
        libgte();
        let p = pos(l, "bullet.pos", false).ok_or("sin bala")?;
        let rot = vec3(l, "bullet.rot", false).ok_or("sin giro")?;
        let s = pos(l, "shooter.pos", false).ok_or("sin tirador")?;
        let nat = pos(l, "bullet.pos", true).ok_or("sin bala")?;
        // La dirección del port es la de la matriz de la bala.
        let m = matriz(l, "bullet.m", false).ok_or("sin matriz")?;
        let dir = sim::proyectil::direccion(rot[1] >> 16, rot[0] >> 16);
        let mut d = Vec::new();
        dif(&mut d, "dir (matriz)", dir, [m[0][2], m[1][2], m[2][2]]);
        dif(
            &mut d,
            "pos",
            sim::enemigo::retroceso(p, rot[1] >> 16, rot[0] >> 16, s),
            nat,
        );
        Ok(d)
    });
}

/// Un cuaternión `*{k}=x,y,z,w`.
fn quat(l: &Llamada, k: &str) -> Option<assets::bsd::Quat> {
    let t = match l.antes.get(k)? {
        Valor::Puntero(t) | Valor::Funcion(t) => t.clone(),
        Valor::Numero(n) => n.to_string(),
    };
    let c: Vec<i16> = t
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, w] = c[..] else { return None };
    Some(assets::bsd::Quat { x, y, z, w })
}

/// Un `SVECTOR` `*{k}=x,y,z`.
fn svec_lista(l: &Llamada, k: &str) -> Option<[i16; 3]> {
    let Valor::Puntero(t) = l.antes.get(k)? else {
        return None;
    };
    let c: Vec<i16> = t
        .split(',')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    c.get(..3).map(|c| [c[0], c[1], c[2]])
}

/// `Acople::colocar` con el giro y la posición del soldado (lo que le da `colocar_acoples`) y la articulación `idx`
/// del fotograma (`Foto`) con la pose y las posiciones de las articulaciones que tiene el `RenderObj` `mdl` del nativo
/// (`mdl->pose[idx]`, `mdl->jointPos[idx]`): la pose sin mezclar de la simulación es otra cosa (divergencia
/// declarada) y aquí no entra.
fn colocar(l: &Llamada, mdl: &str) -> Result<Vec<String>, &'static str> {
    libgte();
    let idx = arg(l, "idx").ok_or("sin articulación")? as i32;
    let mut a = acople(l, "att", false).ok_or("sin acople")?;
    let nat = acople(l, "att", true).ok_or("sin acople")?;
    if campo(l, &format!("{mdl}.bones"), false) == Some(0) {
        return Err("sin esqueleto");
    }
    let rot = vec3(l, "obj.rot", false).ok_or("sin giro")?;
    let p = pos(l, "obj.pos", false).ok_or("sin posición")?;
    let mut d = Vec::new();
    // Sin pose (`mdl->pose` nulo) solo copia el giro.
    if campo(l, &format!("{mdl}.pose"), false) == Some(0) {
        a.colocar(rot, p, None);
        dif_acople(&mut d, &a, &nat);
        return Ok(d);
    }
    let q = quat(l, &format!("{mdl}.pose[{idx}]")).ok_or("sin pose")?;
    let jp = svec_lista(l, &format!("{mdl}.jointPos[{idx}]")).ok_or("sin articulación")?;
    let k = sim::escenario::JUNTAS
        .iter()
        .position(|&j| i32::from(j) == idx)
        .ok_or("articulación que el port no guarda")?;
    let mut f = sim::escenario::Foto::default();
    f.juntas[k] = sim::escenario::Junta {
        pos: jp,
        m: assets::bsd::pose::quat_matrix(q).map(|r| r.map(|x| x as i16)),
    };
    a.colocar(rot, p, Some(&f));
    dif_acople(&mut d, &a, &nat);
    Ok(d)
}

/// `Attachment_Place` desde `Enemy_PlaceAttachment` es `Acople::colocar` ([`colocar`]). La de `Player_Draw`
/// (LEVEL2P: el arma del cuerpo del jugador) es dibujo de la aplicación y no cuenta aquí.
#[test]
fn attachment_place() {
    por_llamada("Attachment_Place", |_, l| {
        if l.desde.as_deref() != Some("Enemy_PlaceAttachment") {
            return Err("desde Player_Draw (LEVEL2P)");
        }
        colocar(l, "mdl")
    });
}

/// `Enemy_PlaceAttachment` (desde `Enemy_Draw`) es `colocar_acoples`: `Acople::colocar` de cada acople puesto
/// ([`colocar`], con el `RenderObj` del soldado).
#[test]
fn enemy_place_attachment() {
    por_llamada("Enemy_PlaceAttachment", |_, l| colocar(l, "obj.render"));
}

/// La escala que el port no lleva (`Sin escala de objetos`, docs/divergencias.md) no toca a los personajes ni a
/// sus acoples: en todos los niveles del disco, los modelos de los soldados y los perros (`EntityDefEnemy`), los de
/// sus armas y cabezas (`Enemy_InitAttachments` copia la escala del soldado, `att->scale`) y los de lo que sueltan
/// (`g_AttachmentDefs`) tienen escala 1 en su `ObjDef`. Mira solo los modelos del disco, no los vectores: no compara
/// con el nativo, cuenta el alcance de la divergencia (lo que cambie `QRY_SCALE` queda en ella).
#[test]
fn escala_de_los_personajes() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none()
        || std::env::var_os("ORACULO_VECTORES").is_none()
    {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC u ORACULO_VECTORES");
        return;
    }
    libgte();
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    let mut vistos = 0;
    let mut fallos = Vec::new();
    for id in game::nivel::ids(&d) {
        let Ok(n) = game::nivel::cargar(&mut d, &id) else {
            continue;
        };
        let esc = game::escenario::escenario(&n);
        let mut modelos: Vec<u32> = Vec::new();
        for s in &esc.soldados {
            modelos.push(s.modelo);
            modelos.extend([s.modelo_arma].into_iter().filter(|&m| m != 0));
            modelos.extend(s.cabeza);
        }
        modelos.extend(esc.sueltas.iter().map(|s| s.modelo).filter(|&m| m != 0));
        modelos.extend(
            esc.armas_enemigo
                .iter()
                .map(|w| w.modelo)
                .filter(|&m| m != 0),
        );
        for m in modelos {
            let Some(def) = n.bsd.obj_defs.iter().find(|d| d.id == m) else {
                continue;
            };
            vistos += 1;
            if def.scale != [0x1_0000; 3] {
                fallos.push(format!("{id}: modelo {m:08X} con escala {:?}", def.scale));
            }
        }
    }
    eprintln!("escala_de_los_personajes: {vistos} modelos mirados");
    fallos.sort();
    fallos.dedup();
    assert!(fallos.is_empty(), "{fallos:?}");
    assert!(vistos > 0);
}

// ---------------------------------------------------------------------------------------------------------
// Polvo de los impactos (`blood.c`).

/// La primera nube (`puff[0]`) del nativo como `enemigo::Nube` (posición en unidades, gris del rojo).
fn nube(l: &Llamada, despues: bool) -> Option<sim::enemigo::Nube> {
    let c = |k: &str| campo(l, &format!("puff.{k}"), despues).map(|x| x as i32);
    let usada = c("flags")? & 1 != 0;
    let p = vec3(l, "puff.pos", despues)?;
    Some(sim::enemigo::Nube {
        vida: if usada { c("life")? as u8 } else { 0 },
        angulo: c("angle")?,
        giro: c("spin")?,
        pos: p.map(|x| x >> 16),
        gris: c("r")? as u8,
    })
}

/// `DustPuff_Add` es `Cuerpo::nube`: el hueco, la posición, la vida y el gris. El giro y su ritmo, que el C saca
/// del `rand` común, salen en el port del generador cosmético (divergencia declarada: «Dos generadores
/// aleatorios»), así que no se comparan. Solo se ve la primera nube del soldado: si está ocupada, la llamada no
/// cuenta.
#[test]
fn dust_puff_add() {
    por_llamada("DustPuff_Add", |_, l| {
        let antes = nube(l, false).ok_or("sin nube")?;
        if antes.vida != 0 {
            return Err("primera nube ocupada");
        }
        let nat = nube(l, true).ok_or("sin nube")?;
        let p = vec3(l, "pos", false).ok_or("sin posición")?;
        if p.iter().any(|x| x & 0xFFFF != 0) {
            return Err("posición con fracción");
        }
        let mut c = sim::enemigo::Cuerpo::default();
        c.polvo[0] = antes;
        c.nube(p.map(|x| x >> 16));
        let n = c.polvo[0];
        let mut d = Vec::new();
        dif(&mut d, "life", n.vida, nat.vida);
        dif(&mut d, "pos", n.pos, nat.pos);
        dif(&mut d, "r", n.gris, nat.gris);
        dif(
            &mut d,
            "scale",
            Some(0x2_0000),
            campo(l, "puff.scale", true).map(|x| x as i32),
        );
        Ok(d)
    });
}

/// `DustPuffs_Update` es `Cuerpo::paso_polvo` (la primera nube, la única que da el vector): vida, subida, giro y
/// gris.
#[test]
fn dust_puffs_update() {
    por_llamada("DustPuffs_Update", |_, l| {
        let antes = nube(l, false).ok_or("sin nube")?;
        let nat = nube(l, true).ok_or("sin nube")?;
        let mut c = sim::enemigo::Cuerpo::default();
        c.polvo[0] = antes;
        c.paso_polvo();
        let n = c.polvo[0];
        let mut d = Vec::new();
        dif(&mut d, "life", n.vida, nat.vida);
        if nat.vida != 0 {
            dif(&mut d, "pos", n.pos, nat.pos);
            dif(&mut d, "angle", n.angulo as i16, nat.angulo as i16);
            dif(&mut d, "r", n.gris, nat.gris);
        }
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// El entorno de un personaje (`enemigo::EntornoDelPersonaje`).

/// El personaje `o` del nativo (su modelo, `def.id`; su tipo, soldado o perro) como `enemigo::Quien`.
fn quien(l: &Llamada, o: &str) -> Option<sim::enemigo::Quien> {
    let modelo = campo(l, &format!("{o}.def.id"), false)? as u32;
    let tipo = campo(l, &format!("{o}.type"), false)? as i32;
    Some(sim::enemigo::Quien {
        yo: sim::entidad::Handle {
            indice: 1,
            generacion: 0,
        },
        def: 0,
        modelo,
        clase: if tipo == sim::enemigo::tipo::PERRO {
            sim::escenario::ClaseActor::Perro
        } else {
            sim::escenario::ClaseActor::Soldado
        },
        instancia: campo(l, &format!("{o}.instance"), false).unwrap_or(0) as i32,
    })
}

/// Un `Animador` del modelo de `q` con las banderas del `Obj` `o` del nativo y sus variables (`vars[k]`).
fn animador(
    esc: &sim::escenario::Escenario,
    q: &sim::enemigo::Quien,
    l: &Llamada,
    o: &str,
) -> Option<sim::anim::Animador> {
    let actor = esc.actor(q.modelo)?;
    let mut a = sim::anim::Animador::new(&actor.anim, 0);
    a.flags = campo(l, &format!("{o}.flags"), false)? as u32;
    a.flags2 = campo(l, &format!("{o}.flags2"), false)? as u32;
    for k in 0..64 {
        if let Some(v) = campo(l, &format!("{o}.vars[{k}]"), false) {
            a.poner_var(k, v as i32);
        }
    }
    Some(a)
}

/// `Obj_ProbeMove` es `EntornoDelPersonaje::probar`: el paso libre a `dist` en los ejes de su matriz, a media altura
/// (o entera), contra el mundo y, con `OBJ2_STOPS_AT_EDGE`, el desnivel.
#[test]
fn obj_probe_move() {
    por_llamada("Obj_ProbeMove", |corrida, l| {
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let mut c = cuerpo(l, "obj")?;
        c.alto = campo(l, "obj.height", false).ok_or("sin altura")? as i32;
        let a = animador(&niv.esc, &q, l, "obj").ok_or("modelo que el port no tiene")?;
        let vista = sim::enemigo::Vista::default();
        let mut sal = sim::enemigo::Salida::default();
        let e = sim::enemigo::EntornoDelPersonaje::new(&niv.esc, q, &mut c, &vista, None, &mut sal)
            .ok_or("modelo que el port no tiene")?;
        let dirs = arg(l, "dirs").ok_or("sin argumentos")? as i32;
        let dist = arg(l, "dist").ok_or("sin argumentos")? as i32;
        let mut d = Vec::new();
        dif(
            &mut d,
            "vuelve",
            Some(i64::from(e.probar(&a, dirs, dist))),
            vuelve(l),
        );
        Ok(d)
    });
}

/// `Ai_SetScenePoint` es `EntornoDelPersonaje::fijar_punto` (con los puntos de la escena del nivel del port): si
/// hay aproximación, su punto, el destino y el punto que guarda.
#[test]
fn ai_set_scene_point() {
    por_llamada("Ai_SetScenePoint", |corrida, l| {
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let mut c = cuerpo(l, "obj")?;
        let idx = arg(l, "idx").ok_or("sin argumentos")? as i32;
        let vista = sim::enemigo::Vista::default();
        let mut sal = sim::enemigo::Salida::default();
        let mut e =
            sim::enemigo::EntornoDelPersonaje::new(&niv.esc, q, &mut c, &vista, None, &mut sal)
                .ok_or("modelo que el port no tiene")?;
        let r = e.fijar_punto(idx, false);
        let n = |k: &str| campo(l, &format!("ai.{k}"), true).map(|x| x as i32);
        let mut d = Vec::new();
        dif(&mut d, "vuelve", r.map(|r| i64::from(r.0)), vuelve(l));
        dif(
            &mut d,
            "approach",
            Some(i32::from(c.ia.aproximacion)),
            n("approach"),
        );
        dif(&mut d, "approachX", Some(c.ia.aprox[0]), n("approachX"));
        dif(&mut d, "approachZ", Some(c.ia.aprox[1]), n("approachZ"));
        dif(&mut d, "target.vx", Some(c.ia.destino[0]), n("target.vx"));
        dif(&mut d, "target.vy", Some(c.ia.destino[1]), n("target.vy"));
        dif(&mut d, "target.vz", Some(c.ia.destino[2]), n("target.vz"));
        dif(&mut d, "heldPoint", Some(c.ia.ocupado), n("heldPoint"));
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// El daño (`Enemy_OnDamage`, `Dog_OnDamage` con `Obj_DefaultOnDamage`).

/// La herida que hace el causante de la llamada (`other`), armada por el juego (`proyectil::herida_de_proyectil`,
/// `proyectil::herida_de_explosion`, las de `Mundo::danar_enemigo`) con lo que el nativo tiene de él: el daño, el
/// tipo del causante, de dónde viene, si solo quita salud (`de_actor`) y si golpea con una pieza los decide el juego.
/// Los vectores traen dos clases de causante (fuera del jugador, que va por [`golpe_del_jugador`]): una bala
/// (`TYPE_BULLET`, sin pieza) y una explosión (`TYPE_EXPLOSION`, con su pieza de daño). Del proyectil, la prueba solo
/// traduce lo que el nativo tiene: el tirador (un jugador si no lleva `OBJ_ACTOR`) y un arma del jugador que da su
/// tipo (el `shotWeapon` no está en los vectores); el tipo que sale lo compara [`enemy_on_damage_como`].
fn herida(l: &Llamada, hit: usize, part: i64) -> Result<sim::enemigo::Herida, &'static str> {
    use sim::proyectil::{Clase, Explosion, Tirador, herida_de_explosion, herida_de_proyectil};
    let tipo = campo(l, "other.type", false).ok_or("sin causante")? as i32;
    let h = |k: &str| campo(l, &format!("obj.parts[{hit}].pos.{k}"), false).map(|v| v as i32);
    let centro = [
        h("vx").ok_or("sin pieza golpeada")?,
        h("vy").ok_or("sin pieza golpeada")?,
        h("vz").ok_or("sin pieza golpeada")?,
    ];
    let clase = campo(l, &format!("obj.parts[{hit}].kind"), false).unwrap_or(0) as i32;
    if tipo == sim::enemigo::tipo::EXPLOSION && part >= 0 {
        let s = |k: &str| campo(l, &format!("other.parts[{part}].{k}"), false).map(|v| v as i32);
        let ex = Explosion {
            pos: pos(l, "other.pos", false).ok_or("sin causante")?,
            radio: s("radius").unwrap_or(0),
            dispersion: 0,
            radio_pieza: s("radius").unwrap_or(0),
            a_jugadores: true,
            dano: s("damage").ok_or("sin pieza del causante")?,
            fuego: 1,
            edad: 0,
            nacio: 0,
            arma: None,
            contado: false,
            autor: None,
        };
        return Ok(herida_de_explosion(&ex, hit, clase, centro, [0; 2]));
    }
    if part >= 0 {
        return Err("causante con pieza que no es una explosión");
    }
    let flags = campo(l, "other.flags", false).ok_or("sin causante")? as u32;
    let actor = flags & 4 != 0;
    let (clase_p, arma) = match tipo {
        t if t == sim::enemigo::tipo::BALA => (Clase::Bala, sim::armas::tipo::PISTOLA),
        t if t == sim::enemigo::tipo::PERDIGON => (Clase::Perdigon, sim::armas::tipo::ESCOPETA),
        t if t == sim::enemigo::tipo::BALA_ENEMIGA => (Clase::Bala, sim::armas::tipo::PISTOLA),
        _ => return Err("causante que no es una bala ni una explosión"),
    };
    let tirador = if actor {
        Tirador::Enemigo(sim::entidad::Handle {
            indice: 0,
            generacion: 0,
        })
    } else {
        Tirador::Jugador(0)
    };
    let posicion = pos(l, "other.pos", false).ok_or("sin causante")?;
    let p = sim::proyectil::Proyectil {
        clase: clase_p,
        tirador,
        arma,
        pos: posicion,
        previo: pos(l, "other.prevPos", false).ok_or("sin causante")?,
        vel: Vec3Fx::default(),
        vida: 0,
        dano: campo(l, "other.damage", false).ok_or("sin causante")? as i32,
        sin_choque: 0,
        espoleta: 0,
        gravedad: 0,
        rodando: false,
        choco: false,
        humo: None,
        salida: None,
        contado: false,
        rebota: false,
        granada: Default::default(),
        quieto: false,
    };
    Ok(herida_de_proyectil(&p, hit, clase, centro, [0; 2]))
}

/// `Enemy_OnDamage` y `Dog_OnDamage` son `Enemigo::danar`: el golpe de frente, por detrás, por arriba o por abajo
/// (`obj->state`), la salud, la muerte (`OBJ_DEAD`), las variables del programa (salud en %, quién y dónde) y el azar
/// del casco. Los golpes de los jugadores con su pieza (culatazo) y los de un proyectil a su tirador los arma el port en
/// `Mundo::tocado_por_jugador` y `Mundo::danar_enemigo`, fuera de `danar`: van aparte.
fn enemy_on_damage_como(nombre: &str) {
    por_llamada(nombre, |corrida, l| {
        let hit = arg(l, "hit").ok_or("sin pieza")?;
        let part = arg(l, "part").ok_or("sin pieza del causante")?;
        if vuelve(l) == Some(0) {
            return Err("su propio disparo (vuelve antes, en Mundo::danar_enemigo)");
        }
        let jugador = campo(l, "other.type", false) == Some(1);
        if hit < 0 {
            return Err("sin pieza golpeada");
        }
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let mut anim = animador(&niv.esc, &q, l, "obj").ok_or("sin programa")?;
        anim.estado = campo(l, "obj.state", false).ok_or("sin estado")? as u32;
        anim.invulnerable = campo(l, "obj.invulnFrames", false).unwrap_or(0) as i32;
        let mut c = cuerpo(l, "obj")?;
        c.vida = campo(l, "obj.health", false).ok_or("sin salud")? as i32;
        c.vida_max = campo(l, "obj.maxHealth", false).ok_or("sin salud")? as i32;
        let n = campo(l, "obj.numParts", false).unwrap_or(0) as usize;
        c.piezas = (0..n)
            .map(|i| {
                let k =
                    |f: &str| campo(l, &format!("obj.parts[{i}].{f}"), false).unwrap_or(0) as i32;
                [k("kind"), k("radius"), k("damage")]
            })
            .collect();
        if let Some(a) = acoples(l, "obj", false) {
            c.acoples = a;
        }
        if jugador {
            return golpe_del_jugador(&niv, q, anim, c, l, hit as usize, part as usize);
        }
        let g = herida(l, hit as usize, part)?;
        if hit == 0
            && q.clase == sim::escenario::ClaseActor::Soldado
            && semilla(l).is_some()
            && c.acoples.is_empty()
        {
            return Err(
                "tiro en la cabeza que tira el azar del casco (los acoples no están en los vectores)",
            );
        }
        let mut e = sim::enemigo::Enemigo {
            entidad: q.yo,
            def: 0,
            modelo: q.modelo,
            clase: q.clase,
            instancia: q.instancia,
            ancho: sim::enemigo::ANCHO_PIEZAS,
            anim,
            c,
        };
        let mut rand = sim::rand::Rand::new(semilla(l).map_or(1, |s| s.0));
        let antes = e.c.acoples.clone();
        let mut sonidos = Vec::new();
        e.danar(&g, &niv.esc, &mut rand, &mut sonidos);
        let mut d = Vec::new();
        dif(
            &mut d,
            "tipo del causante",
            Some(i64::from(g.tipo)),
            campo(l, "other.type", false),
        );
        azar_y_acoples(&mut d, l, &rand, &sonidos, &antes, &e.c.acoples)?;
        let muerto = 0x2000_0000;
        dif(
            &mut d,
            "state",
            Some(i64::from(e.anim.estado)),
            campo(l, "obj.state", true),
        );
        dif(
            &mut d,
            "health",
            Some(i64::from(e.c.vida)),
            campo(l, "obj.health", true),
        );
        dif(
            &mut d,
            "OBJ_DEAD",
            e.anim.flags & muerto != 0,
            campo(l, "obj.flags", true).ok_or("sin banderas")? as u32 & muerto != 0,
        );
        for k in [0xC, 0xD, 0x18] {
            let nat = campo(l, &format!("obj.vars[{k}]"), true);
            dif(
                &mut d,
                &format!("vars[{k}]"),
                Some(i64::from(e.anim.var(k, &sim::anim::Sistema::default()))),
                nat,
            );
        }
        Ok(d)
    });
}

/// El golpe de la pieza `part` de un jugador en la pieza `hit` del soldado o el perro (`anim`, `c`): lo que hace
/// `Mundo::tocado_por_jugador` con `proyectil::tocado_con_pieza` y, si golpea con daño, `Enemigo::danar` con la herida
/// de `Mundo::danar_enemigo` (`proyectil::herida_con_pieza`). También la clase en que queda la pieza del jugador.
fn golpe_del_jugador(
    niv: &Nivel,
    q: sim::enemigo::Quien,
    anim: sim::anim::Animador,
    c: sim::enemigo::Cuerpo,
    l: &Llamada,
    hit: usize,
    part: usize,
) -> Result<Vec<String>, &'static str> {
    use sim::proyectil::{herida_con_pieza, pieza_del_jugador_golpea, tras_pieza_del_jugador};
    let s = |k: &str| campo(l, &format!("other.parts[{part}].{k}"), false).map(|v| v as i32);
    let h = |k: &str| campo(l, &format!("obj.parts[{hit}].pos.{k}"), false).map(|v| v as i32);
    let pa = [
        s("pos.vx").ok_or("-")?,
        s("pos.vy").ok_or("-")?,
        s("pos.vz").ok_or("-")?,
    ];
    let pb = [
        h("vx").ok_or("-")?,
        h("vy").ok_or("-")?,
        h("vz").ok_or("-")?,
    ];
    if hit == 0
        && q.clase != sim::escenario::ClaseActor::Perro
        && semilla(l).is_some()
        && c.acoples.is_empty()
    {
        return Err(
            "tiro en la cabeza que tira el azar del casco (los acoples no están en los vectores)",
        );
    }
    let mut e = sim::enemigo::Enemigo {
        entidad: q.yo,
        def: 0,
        modelo: q.modelo,
        clase: q.clase,
        instancia: q.instancia,
        ancho: sim::enemigo::ANCHO_PIEZAS,
        anim,
        c,
    };
    let antes = e.c.vida;
    // Las piezas del arma del jugador como las tiene el nativo; las que quedan las decide el juego.
    let pieza = |i: usize, despues: bool| {
        let k = |f: &str| campo(l, &format!("other.parts[{i}].{f}"), despues).map(|v| v as i32);
        Some(sim::armas::PiezaArma {
            clase: k("kind")?,
            radio: k("radius").unwrap_or(0),
            dano: k("damage")?,
            dano_base: k("baseDamage").unwrap_or(0),
        })
    };
    let n = campo(l, "other.numParts", false).ok_or("sin piezas del jugador")? as usize;
    let mut piezas: Vec<_> = (0..n)
        .map(|i| pieza(i, false))
        .collect::<Option<_>>()
        .ok_or("sin piezas del jugador")?;
    let s = *piezas.get(part).ok_or("sin pieza del jugador")?;
    let mut rand = sim::rand::Rand::new(semilla(l).map_or(1, |s| s.0));
    let acoples_antes = e.c.acoples.clone();
    let mut sonidos = Vec::new();
    // Lo de `Mundo::tocado_por_jugador`, sin el truco del daño (no está en los vectores).
    if let Some(dano) = pieza_del_jugador_golpea(&mut e, &mut piezas, s, false, hit, pa, pb) {
        if dano != 0 {
            let g = herida_con_pieza(hit, dano, pa, pb, [0; 2]);
            e.danar(&g, &niv.esc, &mut rand, &mut sonidos);
        }
    }
    if let Some(s) = tras_pieza_del_jugador(&mut e, &mut piezas, s, part, hit, antes) {
        sonidos.push(s);
    }
    let mut d = Vec::new();
    let muerto = 0x2000_0000;
    dif(
        &mut d,
        "state",
        Some(i64::from(e.anim.estado)),
        campo(l, "obj.state", true),
    );
    dif(
        &mut d,
        "health",
        Some(i64::from(e.c.vida)),
        campo(l, "obj.health", true),
    );
    dif(
        &mut d,
        "OBJ_DEAD",
        e.anim.flags & muerto != 0,
        campo(l, "obj.flags", true).ok_or("sin banderas")? as u32 & muerto != 0,
    );
    for k in [0xC, 0xD, 0x18] {
        let nat = campo(l, &format!("obj.vars[{k}]"), true);
        let port = e.anim.var(k, &sim::anim::Sistema::default());
        dif(&mut d, &format!("vars[{k}]"), Some(i64::from(port)), nat);
    }
    for (i, p) in piezas.iter().enumerate() {
        let nat = campo(l, &format!("other.parts[{i}].kind"), true);
        dif(
            &mut d,
            &format!("pieza {i} del jugador"),
            Some(i64::from(p.clase)),
            nat,
        );
    }
    azar_y_acoples(&mut d, l, &rand, &sonidos, &acoples_antes, &e.c.acoples)?;
    Ok(d)
}

/// El azar que gastó la llamada ([`azar_sin_tono`]) y, si los vectores traen el `ctl` (`--vectores-ctl`), cómo
/// quedan los acoples. Del que salta no se compara su velocidad: sale hacia el jugador, que no está en estos
/// vectores (`Attachment_Launch` tiene su prueba). La prueba le pone la del nativo y, como `Attachment_Fall` ya la
/// sumó a su posición en el mismo paso, también cambia en la posición la del port por la del nativo.
/// Una voz que arranca el nativo en la llamada (`Sound_Play`, sound.c:283-333), de las líneas `mem` de
/// `g_Voices[k]`; `None` en lo que no cambió respecto a lo que tenía la voz.
struct VozNativa {
    k: usize,
    banco: Option<i64>,
    muestra: Option<i64>,
    volumen: Option<i64>,
    tono: Option<i64>,
    tono_azar: Option<i64>,
}

/// Las voces que cambian de dueño, de muestra, de banco o de edad en la llamada: las que arranca.
fn voces_del_nativo(l: &Llamada) -> Vec<VozNativa> {
    let mut ks: Vec<usize> = l
        .mem
        .iter()
        .filter_map(|m| {
            let r = m.nombre.strip_prefix("g.g_Voices[")?;
            let (k, campo) = r.split_once("].")?;
            ["obj", "snd", "bank", "age"]
                .contains(&campo)
                .then(|| k.parse().ok())?
        })
        .collect();
    ks.sort_unstable();
    ks.dedup();
    ks.into_iter()
        .map(|k| {
            let c = |f: &str| {
                let n = format!("g.g_Voices[{k}].{f}");
                l.mem
                    .iter()
                    .find(|m| m.nombre == n)
                    .and_then(|m| m.despues.numero())
            };
            VozNativa {
                k,
                banco: c("bank"),
                muestra: c("snd"),
                volumen: c("baseVolume"),
                tono: c("pitch"),
                tono_azar: c("pitchRand"),
            }
        })
        .collect()
}

/// Cuántos cascos saltan con la velocidad en planta del nativo (la del frente del jugador).
static CASCO_EN_PLANTA: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cuántos sonidos del juego no tienen voz en el nativo porque no había ninguna libre.
static SIN_VOZ_LIBRE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cuántos campos de las voces del nativo no se pudieron comparar porque no salen en `mem` (la voz ya tenía ese valor).
static VOZ_SIN_DATO: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Los sonidos del juego frente a las voces que arranca el nativo, por su muestra: banco, volumen (`baseVolume`),
/// tono y su azar.
fn sonidos_y_voces(d: &mut Vec<String>, l: &Llamada, sonidos: &[sim::sonido::Sonido]) {
    let mut voces = voces_del_nativo(l);
    for s in sonidos {
        let i = voces
            .iter()
            .position(|v| v.muestra.is_none_or(|m| m == i64::from(s.muestra)));
        let Some(i) = i else {
            // Sin voz libre (`Sound_FindFreeVoice` da −1, sound.c:292), `Sound_Play` no arranca nada: depende de las
            // voces que suenan, que el juego no lleva. Solo vale si el nativo no arranca ninguna en la llamada.
            let sin_voz = voces_del_nativo(l).is_empty()
                && !l.mem.iter().any(|m| m.nombre == "g.g_KeyOnMask");
            if sin_voz {
                SIN_VOZ_LIBRE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            } else {
                d.push(format!("sonido {} sin voz en el nativo", s.muestra));
            }
            continue;
        };
        let v = voces.remove(i);
        let mut campo = |nombre: &str, port: i64, nat: Option<i64>| match nat {
            Some(n) => dif(d, &format!("voz {} ({nombre})", v.k), port, n),
            None => {
                VOZ_SIN_DATO.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        };
        campo("muestra", i64::from(s.muestra), v.muestra);
        campo("banco", i64::from(s.banco), v.banco);
        campo("volumen", i64::from(s.volumen), v.volumen);
        campo("tono", i64::from(s.tono), v.tono);
        campo("azar del tono", i64::from(s.tono_azar), v.tono_azar);
    }
    for v in voces {
        d.push(format!(
            "voz {} del nativo (muestra {:?}) sin sonido en el port",
            v.k, v.muestra
        ));
    }
}

fn azar_y_acoples(
    d: &mut Vec<String>,
    l: &Llamada,
    rand: &sim::rand::Rand,
    sonidos: &[sim::sonido::Sonido],
    antes: &[sim::acople::Acople],
    port: &[sim::acople::Acople],
) -> Result<(), &'static str> {
    let despues = semilla(l).map_or(1, |s| s.1);
    let con_tono = sonidos.iter().filter(|s| s.tono_azar != 0).count();
    azar_sin_tono(d, rand, despues, con_tono);
    sonidos_y_voces(d, l, sonidos);
    if let Some(nat) = acoples(l, "obj", true).filter(|_| !port.is_empty()) {
        for (i, (p, n)) in port.iter().zip(&nat).enumerate() {
            let mut p = *p;
            let salta = antes
                .get(i)
                .is_some_and(|a| a.flags & sim::acople::att::CAYENDO == 0)
                && p.flags & sim::acople::att::CAYENDO != 0;
            if salta {
                // El casco que salta sale hacia donde mira el jugador (`Attachment_Launch` con `g_pPlayerObj->m`,
                // enemy_attach.c:287-288), que no está en los vectores: solo en planta (x, z) se toma la del nativo; la
                // vertical (`velY`), el giro, la vida y lo demás se comparan.
                CASCO_EN_PLANTA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                for k in [0, 2] {
                    p.pos[k] = p.pos[k].wrapping_sub(p.vel[k]).wrapping_add(n.vel[k]);
                    p.vel[k] = n.vel[k];
                }
            }
            let mut d1 = Vec::new();
            dif_acople(&mut d1, &p, n);
            dif(&mut d1, "modelo", p.modelo, n.modelo);
            d.extend(d1.into_iter().map(|x| format!("acople {i}: {x}")));
        }
    }
    Ok(())
}

#[test]
fn enemy_on_damage() {
    enemy_on_damage_como("Enemy_OnDamage");
    eprintln!(
        "Enemy_OnDamage: {} campos de voz sin dato en mem; {} sonidos sin voz libre en el nativo; {} cascos con la \
         velocidad en planta del nativo",
        VOZ_SIN_DATO.swap(0, std::sync::atomic::Ordering::Relaxed),
        SIN_VOZ_LIBRE.swap(0, std::sync::atomic::Ordering::Relaxed),
        CASCO_EN_PLANTA.swap(0, std::sync::atomic::Ordering::Relaxed)
    );
}

#[test]
fn dog_on_damage() {
    enemy_on_damage_como("Dog_OnDamage");
    eprintln!(
        "Dog_OnDamage: {} campos de voz sin dato en mem; {} sonidos sin voz libre en el nativo; {} cascos con la \
         velocidad en planta del nativo",
        VOZ_SIN_DATO.swap(0, std::sync::atomic::Ordering::Relaxed),
        SIN_VOZ_LIBRE.swap(0, std::sync::atomic::Ordering::Relaxed),
        CASCO_EN_PLANTA.swap(0, std::sync::atomic::Ordering::Relaxed)
    );
}

// ---------------------------------------------------------------------------------------------------------
// Alcances, disparo y acoples en el paso del soldado (`Enemy_SetRangeVars`, `Enemy_Fire`, `Enemy_SetAttachments`,
// `Enemy_UpdateAttachments`).

/// Un jugador quieto en el origen, agachado o no, para la vista de un personaje.
fn jugador_en_vista(agachado: bool) -> sim::enemigo::Otro {
    sim::enemigo::Otro {
        h: sim::entidad::Handle {
            indice: 0,
            generacion: 0,
        },
        tipo: sim::enemigo::tipo::JUGADOR,
        instancia: 0,
        pos: Vec3Fx::default(),
        centro: [0; 3],
        rot_y: 0,
        alto: 0,
        vida: 0,
        vivo: true,
        roto: false,
        sin_toques: 0,
        invulnerable: 0,
        agachado,
        flags2: 0,
        banco: 0,
        jugador: Some(0),
        cabeceo: 0,
        arma: 0,
        anim_arma: -1,
        bits: 0,
    }
}

/// `Enemy_SetRangeVars` es `EntornoDelPersonaje::alcances`: el alcance cercano común sale del primer soldado de la
/// corrida (`g_EnemyNearRange`, un tercio de su `sightRange`) y vale para los demás; las variables 5, 6 y 7. Los
/// vectores no dicen si el jugador estaba agachado: la llamada se compara de pie, y si el nativo no da eso, agachado
/// (y se cuenta aparte). En las corridas con `jugador_agachado.txt` (`agachado_1_1`, T6: el jugador se agacha en el paso
/// 30 y no se levanta), el `PL_CROUCHED` del nativo al acabar el paso anterior (los soldados se mueven antes que el
/// jugador) dice cuál se compara.
#[test]
fn enemy_set_range_vars() {
    let todas = vectores("Enemy_SetRangeVars");
    let mut cuenta = Cuenta::default();
    let mut agachado = 0;
    for (corrida, dir) in &todas {
        let v = leer(dir, "Enemy_SetRangeVars");
        let niv = nivel(corrida);
        let mut cerca: Option<i32> = None;
        let postura: Option<BTreeMap<u32, bool>> =
            std::fs::read_to_string(dir.join("jugador_agachado.txt"))
                .ok()
                .map(|t| {
                    t.lines()
                        .filter(|l| !l.starts_with('#'))
                        .filter_map(|l| {
                            let (p, a) = l.split_once(' ')?;
                            Some((p.parse().ok()?, a == "1"))
                        })
                        .collect()
                });
        for l in &v.llamadas {
            let r = (|| -> Result<Vec<String>, &'static str> {
                let q = quien(l, "obj").ok_or("sin modelo")?;
                let mut c = cuerpo(l, "obj")?;
                c.ia.alcance_vista = campo(l, "obj.ai.sightRange", false).ok_or("sin IA")? as i32;
                let nat = [5, 6, 7].map(|k| campo(l, &format!("obj.vars[{k}]"), true));
                let mut vistas = [false, true].map(|a| {
                    let mut v = sim::enemigo::Vista::default();
                    v.otros.push(jugador_en_vista(a));
                    v.cerca = cerca;
                    v
                });
                let mut port = Vec::new();
                let mut nueva = None;
                for v in &mut vistas {
                    let mut sal = sim::enemigo::Salida::default();
                    let mut a = animador(&niv.esc, &q, l, "obj").ok_or("sin programa")?;
                    let mut c = c.clone();
                    let mut e = sim::enemigo::EntornoDelPersonaje::new(
                        &niv.esc,
                        q,
                        &mut c,
                        v,
                        Some(0),
                        &mut sal,
                    )
                    .ok_or("modelo que el port no tiene")?;
                    e.alcances(&mut a);
                    nueva = nueva.or(e.salida().cerca);
                    let s = sim::anim::Sistema::default();
                    port.push([5, 6, 7].map(|k| Some(i64::from(a.var(k, &s)))));
                }
                let mut d = Vec::new();
                if let Some(n) = nueva {
                    let m = l
                        .mem
                        .iter()
                        .find(|m| m.nombre.starts_with("g_EnemyNearRange"));
                    let nat = m.and_then(|m| m.despues.numero());
                    dif(&mut d, "g_EnemyNearRange", Some(i64::from(n)), nat);
                    cerca = Some(n);
                }
                if let Some(post) = &postura {
                    // La postura al acabar el último paso guardado antes de este.
                    let a = post.range(..l.paso).next_back().is_some_and(|(_, &a)| a);
                    if a {
                        agachado += 1;
                    }
                    dif(&mut d, "vars[5..8]", port[usize::from(a)], nat);
                } else if port[0] != nat && port[1] == nat {
                    agachado += 1;
                } else {
                    dif(&mut d, "vars[5..8]", port[0], nat);
                }
                Ok(d)
            })();
            match r {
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
    eprintln!("Enemy_SetRangeVars: {agachado} con el jugador agachado");
    cuenta.cerrar("Enemy_SetRangeVars", !todas.is_empty());
}

/// El estado de disparo del `EnemyCtl` del nativo (`--vectores-ctl`): `fireState`, `shotWait`, `burstLeft`,
/// `pauseLeft`.
fn fuego(l: &Llamada, o: &str, despues: bool) -> Option<sim::enemigo::Fuego> {
    let c = |k: &str| campo(l, &format!("{o}.ctl.{k}"), despues).map(|v| v as i32);
    Some(sim::enemigo::Fuego {
        estado: c("fireState")?,
        espera: c("shotWait")?,
        rafaga: c("burstLeft")?,
        pausa: c("pauseLeft")?,
    })
}

/// `Enemy_Fire` es `EntornoDelPersonaje::disparar`: la máquina del disparo (`fireState`, las esperas, la ráfaga y la
/// pausa), la petición de fin de ráfaga (`REQ_BURST_END`), el azar que gasta (la dispersión, la rapidez de la bala y las
/// esperas) y el fogonazo (`Flash_Trigger`). El sitio y la dirección de cada tiro salen de `Bullet_PullBack` e
/// `inl_Jitter`, que tienen su prueba; el jugador agachado, de su `PlayerCtl` (`tgt.ctl.flags`, `PL_CROUCHED`).
#[test]
fn enemy_fire() {
    por_llamada("Enemy_Fire", |corrida, l| {
        let idx = arg(l, "weaponIdx").ok_or("sin argumentos")? as i32;
        let antes = fuego(l, "obj", false).ok_or("sin ctl (vectores sin --vectores-ctl)")?;
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let mut c = cuerpo(l, "obj")?;
        c.ia.dispersion = campo(l, "obj.ai.aimSpread", false).ok_or("sin IA")? as i32;
        c.fuego = antes;
        // Los acoples del nativo: el cañón del arma sale de los vértices de su modelo (`Weapon_GetBarrelPoints`).
        c.acoples = acoples(l, "obj", false).ok_or("sin ctl (vectores sin --vectores-ctl)")?;
        let mut j = otro_jugador(l, "tgt").ok_or("sin blanco")?;
        j.alto = campo(l, "tgt.height", false).ok_or("sin blanco")? as i32;
        j.agachado = campo(l, "tgt.ctl.flags", false).ok_or("sin PlayerCtl")? & 2 != 0;
        let mut vista = sim::enemigo::Vista::default();
        vista.otros.push(j);
        let mut a = animador(&niv.esc, &q, l, "obj").ok_or("sin programa")?;
        a.peticion = campo(l, "obj.request", false).ok_or("sin petición")? as u32;
        let (semilla_antes, semilla_despues) = semilla(l).unwrap_or((1, 1));
        let mut rand = sim::rand::Rand::new(semilla_antes);
        let mut sal = sim::enemigo::Salida::default();
        let mut e =
            sim::enemigo::EntornoDelPersonaje::new(&niv.esc, q, &mut c, &vista, Some(0), &mut sal)
                .ok_or("modelo que el port no tiene")?;
        e.disparar(&mut a, idx, None, &mut rand);
        let tiros = e.salida().proyectiles.len();
        let con_tono = e
            .salida()
            .sonidos
            .iter()
            .filter(|s| s.tono_azar != 0)
            .count();
        let mut d = Vec::new();
        dif(&mut d, "fuego", Some(c.fuego), fuego(l, "obj", true));
        dif(
            &mut d,
            "request",
            Some(i64::from(a.peticion)),
            campo(l, "obj.request", true),
        );
        azar_sin_tono(&mut d, &rand, semilla_despues, con_tono);
        let flash = (
            campo(l, "obj.ctl.flash.frames", false),
            campo(l, "obj.ctl.flash.frames", true),
        );
        let nat = flash.1 == Some(1)
            && (flash.0 != Some(1) || l.despues.contains_key("obj.ctl.flash.frames"));
        dif(
            &mut d,
            "fogonazo",
            c.fogonazo,
            nat || (c.fogonazo && flash.1 == Some(1)),
        );
        dif(&mut d, "tiros", tiros, usize::from(c.fogonazo));
        // Cada tiro frente a la bala o el cohete que crea el nativo: de dónde sale (`prevPos`), dónde queda tras
        // `Bullet_PullBack` (`pos`) y su velocidad, que sale del rumbo y el cabeceo con la dispersión
        // (`rot.y`, `rot.x`, `inl_Jitter`) y la rapidez (`speed`).
        // Y el sonido de cada disparo frente a la voz que arranca el nativo.
        sonidos_y_voces(&mut d, l, &sal.sonidos);
        let nat = tiros_del_nativo(l);
        dif(&mut d, "tiros del nativo", tiros, nat.len());
        let mut sin_campo = false;
        for (k, (p, n)) in sal.proyectiles.iter().zip(&nat).enumerate() {
            match (n.rot_x, n.rot_y, n.rapidez) {
                (Some(x), Some(y), Some(r)) => {
                    let v = sim::proyectil::velocidad(
                        sim::proyectil::direccion(y >> 16, x >> 16),
                        r >> 16,
                    );
                    dif(
                        &mut d,
                        &format!("tiro {k}: velocidad (del rumbo y la rapidez del nativo)"),
                        p.vel,
                        v,
                    );
                }
                _ => sin_campo = true,
            }
            match n.pos {
                Some(pos) => dif(&mut d, &format!("tiro {k}: pos"), p.pos, pos),
                None => sin_campo = true,
            }
            match n.previo {
                Some(previo) => {
                    let salida = p.salida.map_or(p.previo, |s| s.0);
                    dif(&mut d, &format!("tiro {k}: boca (prevPos)"), salida, previo);
                }
                None => sin_campo = true,
            }
        }
        if sin_campo && d.is_empty() {
            // Lo que se pudo comparar cuadra; algún campo del tiro del nativo no sale en `mem` porque el hueco
            // reciclado ya tenía ese valor.
            return Err(
                "tiro del nativo con algún campo sin cambiar en mem (hueco reciclado con el mismo valor)",
            );
        }
        Ok(d)
    });
    eprintln!(
        "Enemy_Fire: {} campos de voz sin dato en mem; {} sonidos sin voz libre en el nativo",
        VOZ_SIN_DATO.swap(0, std::sync::atomic::Ordering::Relaxed),
        SIN_VOZ_LIBRE.swap(0, std::sync::atomic::Ordering::Relaxed)
    );
}

/// Un tiro que crea el nativo en `Enemy_Fire`, de las líneas `mem` del objeto nuevo; `None` en lo que no sale en
/// `mem` (no cambió respecto a lo que había en el hueco).
struct TiroNativo {
    rot_x: Option<i32>,
    rot_y: Option<i32>,
    rapidez: Option<i32>,
    pos: Option<Vec3Fx>,
    previo: Option<Vec3Fx>,
}

/// Los objetos que estrena el nativo en la llamada (su `handle` cambia en `mem`), en su orden.
fn tiros_del_nativo(l: &Llamada) -> Vec<TiroNativo> {
    l.mem
        .iter()
        .filter_map(|m| m.nombre.strip_suffix(".handle"))
        .filter(|o| o.starts_with("obj["))
        .map(|o| {
            let c = |k: &str| {
                let n = format!("{o}.{k}");
                l.mem
                    .iter()
                    .find(|m| m.nombre == n)
                    .and_then(|m| m.despues.numero())
                    .map(|x| x as i32)
            };
            let v = |k: &str| {
                Some(Vec3Fx::new(
                    Fx(c(&format!("{k}.x"))?),
                    Fx(c(&format!("{k}.y"))?),
                    Fx(c(&format!("{k}.z"))?),
                ))
            };
            TiroNativo {
                rot_x: c("rot.x"),
                rot_y: c("rot.y"),
                rapidez: c("speed"),
                pos: v("pos"),
                previo: v("prevPos"),
            }
        })
        .collect()
}

/// Los acoples del `EnemyCtl` del nativo (`ctl.parts`, `--vectores-ctl`) con su modelo (`render.def.id`).
fn acoples(l: &Llamada, o: &str, despues: bool) -> Option<Vec<sim::acople::Acople>> {
    let n = campo(l, &format!("{o}.ctl.parts.n"), despues)? as usize;
    (0..n)
        .map(|i| {
            let k = format!("{o}.ctl.parts.part[{i}]");
            let mut a = acople(l, &k, despues)?;
            a.modelo = campo(l, &format!("{k}.render.def.id"), despues).unwrap_or(0) as u32;
            Some(a)
        })
        .collect()
}

/// Las granadas que crea una llamada del nativo: los objetos que estrenan `handle` en sus `mem` (lo único que crea
/// `Enemy_SetAttachments` es la granada de `Grenade_Create`; en un hueco que ya fue una granada, `onDamage` no
/// cambia y no sale), con su rumbo (`rot.y`), su rapidez en planta (`speed`) y su velocidad vertical (`vel.y`), en
/// 16.16, de las granadas de la lista que el nativo vuelca al volver (`*granada[H].campo`). `None` si no las vuelca
/// (vectores de antes de esa fase).
fn granadas_del_nativo(l: &Llamada) -> Vec<Option<[i32; 3]>> {
    l.mem
        .iter()
        .filter_map(|m| m.nombre.strip_suffix(".handle"))
        .filter_map(|o| o.strip_prefix("obj[")?.strip_suffix(']'))
        .map(|h| {
            let c = |k: &str| campo(l, &format!("granada[{h}].{k}"), true).map(|x| x as i32);
            Some([c("rot.y")?, c("speed")?, c("vel.y")?])
        })
        .collect()
}

/// `Enemy_SetAttachments` es `EntornoDelPersonaje::ordenar_acoples`: la orden (`cmd`) a los acoples que eligen sus
/// bits bajos (articulación, ocultar, mostrar, soltar la granada, lanzarla o soltarlos), con lo que queda de cada uno
/// y el azar que gasta.
/// - Con el jugador en los vectores (`--vectores-jugador`, `*g_pPlayerObj.campo`: las corridas de 4_2, 4_3, 5_1, 5_3,
///   7_2, 9_2 y `arma_fija_9_4`, que tienen todas las granadas), lo que suelta sale hacia él con su velocidad, y de
///   cada granada se compara su velocidad con la que dan el rumbo, la rapidez y la `vel.y` de la del nativo
///   (`Grenade_Create` deja la rapidez en planta en `speed` y el rumbo en `rot.y`; con `ATTC_THROW`, la rapidez sale
///   de la distancia al jugador y `vel.y` es `0xFFE20000` o `0xFFDD0000`; con `ATTC_THROW_FWD`, el rumbo es el del
///   vector al jugador hecho unitario).
/// - Sin él, de lo que suelta no se compara la velocidad (`Attachment_Launch` tiene su prueba), y de las granadas
///   solo que salga una.
#[test]
fn enemy_set_attachments() {
    por_llamada("Enemy_SetAttachments", |corrida, l| {
        let cmd = arg(l, "cmd").ok_or("sin argumentos")? as i32;
        let joint = arg(l, "joint").ok_or("sin argumentos")? as i32;
        let mut c = cuerpo(l, "obj")?;
        c.acoples = acoples(l, "obj", false).ok_or("sin ctl (vectores sin --vectores-ctl)")?;
        let nat = acoples(l, "obj", true).ok_or("sin ctl")?;
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let (semilla_antes, semilla_despues) = semilla(l).unwrap_or((1, 1));
        let mut rand = sim::rand::Rand::new(semilla_antes);
        let mut vista = sim::enemigo::Vista::default();
        let jugador = otro_jugador(l, "g_pPlayerObj").map(|mut j| {
            j.alto = campo(l, "g_pPlayerObj.height", false).unwrap_or(0) as i32;
            j
        });
        let con_jugador = jugador.is_some();
        vista.otros.extend(jugador);
        let blanco = con_jugador.then_some(0);
        let mut sal = sim::enemigo::Salida::default();
        let antes = c.acoples.clone();
        let mut e =
            sim::enemigo::EntornoDelPersonaje::new(&niv.esc, q, &mut c, &vista, blanco, &mut sal)
                .ok_or("modelo que el port no tiene")?;
        e.ordenar_acoples(cmd, joint, None, None, &mut rand);
        let granadas = e.salida().proyectiles.len();
        let mut d = Vec::new();
        if con_jugador {
            let nat_g = granadas_del_nativo(l);
            for (k, (p, n)) in e.salida().proyectiles.iter().zip(&nat_g).enumerate() {
                let n = n.ok_or("granada sin volcar (vectores sin *granada[H])")?;
                let mut v =
                    sim::proyectil::velocidad(sim::proyectil::direccion(n[0] >> 16, 0), n[1] >> 16);
                v.y = Fx(n[2]);
                dif(
                    &mut d,
                    &format!(
                        "granada {k}: velocidad (del rumbo {} y la rapidez {})",
                        n[0] >> 16,
                        n[1] >> 16
                    ),
                    p.vel,
                    v,
                );
            }
            dif(&mut d, "granadas del nativo", granadas, nat_g.len());
        }
        for (i, (p, n)) in c.acoples.iter().zip(&nat).enumerate() {
            let mut d1 = Vec::new();
            let mut p = *p;
            if !con_jugador
                && p.flags & sim::acople::att::CAYENDO != 0
                && antes[i].flags & sim::acople::att::CAYENDO == 0
            {
                // Lanzado hacia el jugador, que no está en estos vectores.
                p.vel = n.vel;
            }
            dif_acople(&mut d1, &p, n);
            dif(&mut d1, "modelo", p.modelo, n.modelo);
            d.extend(d1.into_iter().map(|x| format!("acople {i}: {x}")));
        }
        dif(&mut d, "acoples", c.acoples.len(), nat.len());
        // Las granadas: cada acople que pasa a usado con la orden de soltar la granada (`ATTC_DROP_GRENADE`) o de
        // lanzarla (`ATTC_THROW`, `ATTC_THROW_FWD`).
        let nat_granadas = (0..nat.len())
            .filter(|&i| {
                cmd & 0x2300_0000 != 0
                    && antes[i].flags & sim::acople::att::USADO == 0
                    && nat[i].flags & sim::acople::att::USADO != 0
            })
            .count();
        dif(&mut d, "granadas", granadas, nat_granadas);
        dif(&mut d, "azar", rand.estado(), semilla_despues);
        Ok(d)
    });
}

/// `Enemy_UpdateAttachments` es `EntornoDelPersonaje::paso_acoples`: los que caen (`Attachment_Fall`, con el sonido al
/// botar y su parte al azar), el cambio de modelo al morir y los que se enderezan en el suelo. Lo que suelta al acabar
/// de enderezarse depende de la entidad del soldado (`dropKind`), que los vectores no dicen: esas llamadas van aparte.
#[test]
fn enemy_update_attachments() {
    por_llamada("Enemy_UpdateAttachments", |corrida, l| {
        let mut c = cuerpo(l, "obj")?;
        c.acoples = acoples(l, "obj", false).ok_or("sin ctl (vectores sin --vectores-ctl)")?;
        let nat = acoples(l, "obj", true).ok_or("sin ctl")?;
        let suelta = c.acoples.iter().zip(&nat).any(|(a, n)| {
            a.flags & sim::acople::att::EN_SUELO != 0
                && n.flags & sim::acople::att::EN_SUELO == 0
                && a.flags & sim::acople::att::SUELTA != 0
        });
        if suelta {
            return Err("acaba de enderezar una suelta (dropKind de su entidad)");
        }
        let niv = nivel(corrida);
        let q = quien(l, "obj").ok_or("sin modelo")?;
        let a = animador(&niv.esc, &q, l, "obj").ok_or("sin programa")?;
        let (semilla_antes, semilla_despues) = semilla(l).unwrap_or((1, 1));
        let mut rand = sim::rand::Rand::new(semilla_antes);
        let vista = sim::enemigo::Vista::default();
        let mut sal = sim::enemigo::Salida::default();
        let mut e =
            sim::enemigo::EntornoDelPersonaje::new(&niv.esc, q, &mut c, &vista, None, &mut sal)
                .ok_or("modelo que el port no tiene")?;
        e.paso_acoples(&a, &mut rand);
        let con_tono = e
            .salida()
            .sonidos
            .iter()
            .filter(|s| s.tono_azar != 0)
            .count();
        let mut d = Vec::new();
        for (i, (p, n)) in c.acoples.iter().zip(&nat).enumerate() {
            let mut d1 = Vec::new();
            dif_acople(&mut d1, p, n);
            dif(&mut d1, "modelo", p.modelo, n.modelo);
            d.extend(d1.into_iter().map(|x| format!("acople {i}: {x}")));
        }
        azar_sin_tono(&mut d, &rand, semilla_despues, con_tono);
        Ok(d)
    });
}

// ---------------------------------------------------------------------------------------------------------
// La voz de alerta (`g_AlertQueue`): los vectores de las corridas con `--vectores-pasos` (`vectores_t5/LEEME.md`)
// traen la cola antes y después y, de `Enemy_AlertOthers`, la lista de objetos en su orden.

/// Un `handle` del nativo como `Handle` del port (para comparar: hueco en los 16 bits bajos, generación arriba).
fn handle_nativo(h: i64) -> sim::entidad::Handle {
    sim::entidad::Handle {
        indice: (h & 0xFFFF) as u16,
        generacion: ((h >> 16) & 0xFFFF) as u16,
    }
}

/// Un objeto de la lista del nativo como lo ve un personaje del port: solo su `handle`, su tipo y sus bits de
/// variable (`varBits`), que es lo que mira `Enemy_AlertOthers`.
fn otro_de_la_lista(h: i64, tipo: i64, bits: i64) -> sim::enemigo::Otro {
    sim::enemigo::Otro {
        h: handle_nativo(h),
        tipo: tipo as i32,
        instancia: 0,
        pos: Vec3Fx::CERO,
        centro: [0; 3],
        rot_y: 0,
        alto: 0,
        vida: 0,
        vivo: true,
        roto: false,
        sin_toques: 0,
        invulnerable: 0,
        agachado: false,
        flags2: 0,
        banco: 0,
        jugador: None,
        cabeceo: 0,
        arma: 0,
        anim_arma: -1,
        bits: bits as u32,
    }
}

/// La cola del nativo antes (`despues` falso) o después: quién la da, los apuntados (`others[0..count]`) y dónde.
fn cola_del_nativo(l: &Llamada, despues: bool) -> Option<(i64, Vec<i64>, [i64; 3])> {
    let c = |k: &str| campo(l, &format!("g_AlertQueue.{k}"), despues);
    let n = c("count")?;
    let otros = (0..n.min(5))
        .map(|k| c(&format!("others[{k}]")))
        .collect::<Option<Vec<_>>>()?;
    Some((
        c("caller")?,
        otros,
        [c("pos.vx")?, c("pos.vy")?, c("pos.vz")?],
    ))
}

/// La cola del port como la del nativo.
fn cola_del_port(a: &sim::mundo::Alerta) -> (i64, Vec<i64>, [i64; 3]) {
    let h = |h: sim::entidad::Handle| i64::from(h.indice) | (i64::from(h.generacion) << 16);
    (
        a.quien.map_or(0, h),
        a.otros.iter().map(|&x| h(x)).collect(),
        a.pos.map(i64::from),
    )
}

/// `Enemy_AlertOthers` es `mundo::voz_de_alerta`: mientras le dan, la cola con su posición y hasta 5 soldados o perros
/// con el bit 9, en el orden de la lista. La [`sim::enemigo::Vista`] del port tiene a los personajes en el orden en
/// que se crearon, y la lista del nativo los tiene del más nuevo al más viejo (entran detrás de la cámara,
/// `ObjList_InsertAfterCamera`): se le dan al port al revés que en la lista. Las llamadas sin golpe no tocan la cola.
#[test]
fn enemy_alert_others() {
    por_llamada("Enemy_AlertOthers", |_, l| {
        if campo(l, "g_pObjectList[0].handle", false).is_none() {
            return Err("sin la lista ni la cola (vectores sin --vectores-pasos)");
        }
        let yo = handle_nativo(campo(l, "obj.handle", false).ok_or("sin objeto")?);
        let estado = campo(l, "obj.state", false).ok_or("sin estado")? as u32;
        let p = pos(l, "obj.pos", false).ok_or("sin posición")?;
        let mut otros = Vec::new();
        for i in 0.. {
            let c = |k: &str| campo(l, &format!("g_pObjectList[{i}].{k}"), false);
            let Some(h) = c("handle") else { break };
            otros.push(otro_de_la_lista(
                h,
                c("type").unwrap_or(0),
                c("varBits").unwrap_or(0),
            ));
        }
        otros.reverse();
        let antes = cola_del_nativo(l, false).ok_or("sin la cola")?;
        let nat = cola_del_nativo(l, true).ok_or("sin la cola")?;
        let port =
            sim::mundo::voz_de_alerta(yo, estado, p, &otros).map_or(antes, |a| cola_del_port(&a));
        let mut d = Vec::new();
        dif(&mut d, "quien da la voz", port.0, nat.0);
        dif(&mut d, "apuntados", &port.1, &nat.1);
        dif(&mut d, "posición", port.2, nat.2);
        Ok(d)
    });
}

/// Un personaje del nativo (`a` o `b` de `Enemy_AlertStep`) como `Cuerpo` del port con lo que mira `Ai_CanSee`: su
/// posición y su giro, su altura, la mitad de su campo de visión y su alcance de vista.
fn cuerpo_que_ve(l: &Llamada, o: &str) -> Result<sim::enemigo::Cuerpo, &'static str> {
    let mut c = cuerpo(l, o)?;
    c.alto = campo(l, &format!("{o}.height"), false).ok_or("sin altura")? as i32;
    c.ia.fov = campo(l, &format!("{o}.ai.fovHalf"), false).ok_or("sin ai")? as i32;
    c.ia.alcance_vista = campo(l, &format!("{o}.ai.sightRange"), false).ok_or("sin ai")? as i32;
    Ok(c)
}

/// El ojo del nativo del personaje `o` como lo pone `RenderObj_JointToWorld`: la articulación del ojo (`ai.eyeJoint`)
/// de la última pose dibujada (`render.jointPos`, `render.pose`) con la matriz del objeto (`m`), y el punto 100 por
/// delante (`{-100, 0, 15}` en los ejes de la articulación), como en la prueba `ai_can_see` de T4.
fn ojo_del_nativo(l: &Llamada, o: &str) -> Option<sim::enemigo::Ojo> {
    let idx = campo(l, &format!("{o}.ai.eyeJoint"), false)?;
    let jp = svec_lista(l, &format!("{o}.render.jointPos[{idx}]"))?.map(i64::from);
    let q = quat(l, &format!("{o}.render.pose[{idx}]"))?;
    let m = matriz(l, &format!("{o}.m"), false)?.map(|f| f.map(i64::from));
    let t = [0, 1, 2].map(|k| campo(l, &format!("{o}.m.t[{k}]"), false));
    let t = [t[0]?, t[1]?, t[2]?];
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

/// Las llamadas de `Enemy_AlertStep` en que el ojo de la pose dibujada cambia lo que ve el atendido (corrida y números
/// de llamada): el C mira desde la última pose dibujada (`render.jointPos`, `render.pose`, `RenderObj_JointToWorld`) y
/// el juego desde la del fotograma, la divergencia declarada «La simulación coloca con la pose sin mezclar». Solo en
/// estas se mira con el ojo del nativo, y también lo decide el juego (`mundo::atender_alerta_con`).
const ALERTA_POR_EL_OJO: [(&str, std::ops::RangeInclusive<u32>); 2] =
    [("5_3", 5..=12), ("9_2", 47..=47)];

/// `Enemy_AlertStep` es `mundo::atender_alerta`, lo que hace `Mundo::paso_alerta` con la cola: saca el último apuntado
/// (`others[count-1]`) y, si oye la voz (`enemigo::oye_la_voz`, el `Ai_CanSee` de `b` hacia `a` con el alcance de vista
/// de `a`), le pone `REQ_ALERTED`. Se compara la cola que deja y la petición que pone frente a las del nativo. En las
/// llamadas de [`ALERTA_POR_EL_OJO`], y solo en ellas, la petición sale distinta por el ojo; entonces se vuelve a
/// atender con el juego desde el ojo del nativo, que tiene que dar la del nativo, y se aparta. Tienen que ser
/// exactamente esas 9.
#[test]
fn enemy_alert_step() {
    let por_el_ojo = std::sync::atomic::AtomicI32::new(0);
    por_llamada("Enemy_AlertStep", |corrida, l| {
        let Some(antes) = cola_del_nativo(l, false) else {
            return Err("sin la cola (vectores sin --vectores-pasos)");
        };
        let nat = cola_del_nativo(l, true).ok_or("sin la cola")?;
        let mut alerta = sim::mundo::Alerta {
            quien: Some(handle_nativo(antes.0)),
            otros: antes.1.iter().map(|&h| handle_nativo(h)).collect(),
            pos: antes.2.map(|x| x as i32),
        };
        let mut d = Vec::new();
        // Los dos personajes de la llamada como los tiene el nativo: el que da la voz (`a`) y el último apuntado
        // (`b`), si no se han ido. A quién atiende y la petición que le pone los decide el juego
        // (`mundo::atender_alerta`, el de `Mundo::paso_alerta`): de cualquier otro, la prueba no tiene nada que darle.
        let niv = nivel(corrida);
        let personaje = |o: &str| -> Result<Option<sim::enemigo::Enemigo>, &'static str> {
            let Some(h) = campo(l, &format!("{o}.handle"), false) else {
                return Ok(None);
            };
            let q = quien(l, o).ok_or("sin modelo")?;
            let mut anim = animador(&niv.esc, &q, l, o).ok_or("modelo que el port no tiene")?;
            anim.peticion = campo(l, &format!("{o}.request"), false).ok_or("sin petición")? as u32;
            Ok(Some(sim::enemigo::Enemigo {
                entidad: handle_nativo(h),
                def: 0,
                modelo: q.modelo,
                clase: q.clase,
                instancia: q.instancia,
                ancho: sim::enemigo::ANCHO_PIEZAS,
                anim,
                c: cuerpo_que_ve(l, o)?,
            }))
        };
        let mut enemigos: Vec<_> = [personaje("a")?, personaje("b")?]
            .into_iter()
            .flatten()
            .collect();
        let (alerta_antes, enemigos_antes) = (alerta.clone(), enemigos.clone());
        let atendido = sim::mundo::atender_alerta(&niv.esc, &mut alerta, &mut enemigos);
        dif(&mut d, "apuntados", cola_del_port(&alerta).1, nat.1.clone());
        let Some((b, _)) = atendido else {
            // Sin nadie en la cola, o uno de los dos ya no está: no hay `Ai_CanSee` ni petición.
            dif(
                &mut d,
                "peticiones",
                0,
                l.mem
                    .iter()
                    .filter(|m| m.nombre.ends_with(".request"))
                    .count(),
            );
            return Ok(d);
        };
        let b_h = campo(l, "b.handle", false).map(handle_nativo);
        dif(&mut d, "atendido", Some(b), b_h);
        let peticion = |enemigos: &[sim::enemigo::Enemigo]| {
            enemigos
                .iter()
                .find(|e| Some(e.entidad) == b_h)
                .map(|e| i64::from(e.anim.peticion))
        };
        let req = campo(l, "b.request", false).ok_or("sin petición")?;
        let nombre = format!(
            "obj[{:08X}].request",
            campo(l, "b.handle", false).unwrap_or(0)
        );
        let nativo = l
            .mem
            .iter()
            .find(|m| m.nombre == nombre)
            .and_then(|m| m.despues.numero())
            .unwrap_or(req);
        let port = peticion(&enemigos);
        let del_ojo = ALERTA_POR_EL_OJO
            .iter()
            .any(|(c, r)| *c == corrida && r.contains(&l.n));
        if !del_ojo {
            dif(&mut d, "petición de b", port, Some(nativo));
            return Ok(d);
        }
        // Una de las 9 del ojo: tiene que salir distinta con el ojo del juego, y como la del nativo con el suyo.
        if port == Some(nativo) {
            d.push(format!(
                "petición de b: port {nativo} como el nativo, en una llamada de ALERTA_POR_EL_OJO"
            ));
            return Ok(d);
        }
        let ojo = ojo_del_nativo(l, "b").ok_or("sin el ojo del nativo")?;
        let (mut alerta, mut enemigos) = (alerta_antes, enemigos_antes);
        sim::mundo::atender_alerta_con(&niv.esc, &mut alerta, &mut enemigos, Some(&ojo));
        dif(
            &mut d,
            "petición de b (con el ojo del nativo)",
            peticion(&enemigos),
            Some(nativo),
        );
        if d.is_empty() {
            por_el_ojo.fetch_add(1, Ordering::Relaxed);
            return Err(
                "el ojo de la pose dibujada (divergencia declarada «La simulación coloca con la pose sin mezclar»)",
            );
        }
        Ok(d)
    });
    if !vectores("Enemy_AlertStep").is_empty() {
        assert_eq!(
            por_el_ojo.load(Ordering::Relaxed),
            9,
            "Enemy_AlertStep: se apartan por el ojo otras que las 9 de ALERTA_POR_EL_OJO"
        );
    }
}
