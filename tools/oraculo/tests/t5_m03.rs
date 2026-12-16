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
use std::sync::{Arc, Mutex, OnceLock};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::fijo::{Fx, Vec3Fx};

// ---------------------------------------------------------------------------------------------------------
// Vectores, disco y niveles.

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`), por nombre de la carpeta (la grabación).
fn vectores(nombre: &str) -> Vec<(String, Vectores)> {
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

/// `inl_Jitter` (la dispersión de los tiros de `Enemy_Fire`) es `Rand::con_signo` de la dispersión de la IA
/// (`u16` leído como `s16`), sumada en unidades al ángulo (`Tiro::desviar`).
#[test]
fn inl_jitter() {
    por_llamada("inl_Jitter", |_, l| {
        let x = arg(l, "x").ok_or("sin argumento")? as i32;
        let s = arg(l, "s").ok_or("sin argumento")? as i16;
        let (antes, despues) = semilla(l).ok_or("sin semilla")?;
        let mut rand = sim::rand::Rand::new(antes);
        let v = x.wrapping_add(rand.con_signo(i32::from(s)) << 16);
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

/// `HealthPickup_Init` es `recogible::SALUD`: la salud de la cantimplora, el botiquín y el grande.
#[test]
fn health_pickup_init() {
    por_llamada("HealthPickup_Init", |_, l| {
        let k = campo(l, "pickup.kind", false).ok_or("sin clase")?;
        let nat = campo(l, "pickup.amount", true);
        let port = usize::try_from(k)
            .ok()
            .and_then(|k| sim::recogible::SALUD.get(k))
            .copied()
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
/// (`g_AttachmentDefs`) tienen escala 1 en su `ObjDef`; en los vectores de `Attachment_Place` y de
/// `Attachment_Fall` del nativo, `obj->scale` y `att->scale` son siempre 1. No compara con el nativo: cuenta el
/// alcance de la divergencia (lo que cambie `QRY_SCALE` queda en ella).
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
