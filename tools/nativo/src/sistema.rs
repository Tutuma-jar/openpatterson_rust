//! Sistema: VSync determinista, callbacks, contadores, secciones críticas, la pila de MIPS (SetSp), los mandos
//! (libpad, leídos de un archivo de entrada) y el control de la ejecución (pasos, volcado y salida).
//!
//! Modelo del VSync (declarado): no hay reloj. Cada llamada a `VSync(-1)` (leer el contador) o `VSync(0)` (esperar)
//! hace pasar un VSync; `VSync(n)` con n > 1, n. En cada VSync, por este orden: llegan las lecturas de CD pendientes,
//! los mandos se ponen con la entrada del paso, avanza la SPU (y sus callbacks) y se llama al callback de VSync del
//! juego. Con eso Frame_Sync ve pasar exactamente dos VSync por fotograma (el juego va a 30 Hz): un paso de lógica
//! (un `g_TickCount`) cada dos VSync, sin fotogramas saltados.

#![allow(clippy::too_many_arguments)]

use crate::mem;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static VSYNCS: AtomicU32 = AtomicU32::new(0);
static CB_VSYNC: AtomicU32 = AtomicU32::new(0);
static PAD1: AtomicU32 = AtomicU32::new(0);
static PAD2: AtomicU32 = AtomicU32::new(0);
static PAD_ACTIVO: AtomicBool = AtomicBool::new(false);
static EN_VSYNC: AtomicBool = AtomicBool::new(false);

/// La pila de MIPS del asm transliterado (registro $sp). SetSp la mueve; la del x86 no se toca.
#[unsafe(no_mangle)]
pub static mut nat_mips_sp: u32 = 0x801F_FFF0;

pub struct Control {
    /// Se para al llegar `g_TickCount` a este paso.
    pub pasos: u32,
    /// Tope de VSync por si la lógica no avanza (carga atascada).
    pub max_vsync: u32,
    /// Los mandos por paso o por fotograma (formato de g_PadButtons; `entrada.rs`).
    pub entrada: crate::entrada::Entrada,
    pub volcado: Option<BufWriter<File>>,
    pub ultimo_tick: i32,
    pub inicio_visto: bool,
    pub lineas: Vec<String>,
}

pub static CONTROL: Mutex<Option<Control>> = Mutex::new(None);

unsafe extern "C" {
    fn nat_tick() -> i32;
    fn nat_volcado(out: *mut u8) -> i32;
    fn nat_salida_jugador(xyz: *mut i32) -> i32;
}

pub fn vsyncs() -> u32 {
    VSYNCS.load(Ordering::SeqCst)
}

fn linea_volcado() -> String {
    let mut b = [0u8; 2048];
    let n = unsafe { nat_volcado(b.as_mut_ptr()) } as usize;
    String::from_utf8_lossy(&b[..n]).into_owned()
}

fn escribe(c: &mut Control, l: String) {
    if let Some(w) = c.volcado.as_mut() {
        let _ = writeln!(w, "{l}");
    }
    c.lineas.push(l);
}

/// Acaba el programa: última línea del volcado, resumen y código de salida.
pub fn terminar(motivo: &str, codigo: i32) -> ! {
    let final_ = linea_volcado();
    let mut g = CONTROL.lock().unwrap();
    if let Some(c) = g.as_mut() {
        escribe(c, format!("fin {motivo} vsync={} {final_}", vsyncs()));
        if let Some(w) = c.volcado.as_mut() {
            let _ = w.flush();
        }
    }
    drop(g);
    crate::traza::cerrar();
    crate::llamadas::cerrar();
    crate::presentacion::cerrar();
    crate::ubsan::cerrar();
    crate::mem::cerrar_bajas();
    crate::visor::cerrar();
    let (ordenes, voces) = crate::spu::cuentas();
    let gpu = crate::gpu::GPU.lock().unwrap();
    let (ot, prim) = gpu
        .as_ref()
        .map_or((0, 0), |g| (g.draw_otags, g.primitivas));
    drop(gpu);
    let resumen = format!(
        "nativo: {motivo}; vsync={} {final_}; DrawOTag={ot} primitivas={prim}; spu órdenes={ordenes} voces={voces}; \
         CD lecturas={} sectores={}; lecturas bajas={}",
        vsyncs(),
        crate::cd::LECTURAS.load(Ordering::SeqCst),
        crate::cd::SECTORES.load(Ordering::SeqCst),
        mem::LECTURAS_BAJAS.load(Ordering::SeqCst),
    );
    crate::registro::apunta(&resumen);
    crate::registro::vaciar();
    println!("{resumen}");
    let _ = std::io::stdout().flush();
    std::process::exit(codigo);
}

/// Pasa un VSync.
fn tick() {
    let n = VSYNCS.fetch_add(1, Ordering::SeqCst) + 1;
    if EN_VSYNC.swap(true, Ordering::SeqCst) {
        // VSync dentro del callback de VSync: solo cuenta.
        return;
    }
    crate::cd::entregar();
    // Mandos: la entrada del paso que va a correr (dos VSync por paso).
    let (paso, pasos, max) = {
        let g = CONTROL.lock().unwrap();
        let c = g.as_ref();
        let t = unsafe { nat_tick() }.max(0) as usize;
        // La línea de la entrada: la del paso de lógica o, con `@fotogramas`, la del fotograma (VSync/2 desde el
        // arranque del programa, contando el que empieza ahora).
        let linea = match c {
            Some(c) if c.entrada.fotogramas => (n / 2) as usize,
            _ => t,
        };
        let paso = c
            .and_then(|c| c.entrada.pasos.get(linea).copied())
            .unwrap_or_default();
        if PAD_ACTIVO.load(Ordering::SeqCst) {
            escribe_pad(
                PAD1.load(Ordering::SeqCst),
                Some(crate::entrada::Mando {
                    botones: paso.botones,
                    ejes: paso.ejes,
                }),
            );
            let dos = c.is_some_and(|c| c.entrada.dos_mandos);
            escribe_pad(
                PAD2.load(Ordering::SeqCst),
                (dos && !paso.sin_mando2).then(|| paso.mando2.unwrap_or_default()),
            );
        }
        (
            t as u32,
            c.map_or(u32::MAX, |c| c.pasos),
            c.map_or(u32::MAX, |c| c.max_vsync),
        )
    };
    crate::spu::vsync();
    let cb = CB_VSYNC.load(Ordering::SeqCst);
    if cb != 0 {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(crate::tabla::a_nativo(cb) as usize) };
        unsafe { f() };
    }
    EN_VSYNC.store(false, Ordering::SeqCst);
    volcar();
    if paso >= pasos {
        terminar("pasos hechos", 0);
    }
    if n >= max {
        terminar("tope de VSync sin llegar a los pasos", 2);
    }
}

/// Una línea de volcado cada vez que cambia `g_TickCount`, y la de inicio al aparecer el jugador.
fn volcar() {
    let t = unsafe { nat_tick() };
    let mut g = CONTROL.lock().unwrap();
    let Some(c) = g.as_mut() else { return };
    if !c.inicio_visto {
        let mut xyz = [0i32; 3];
        if unsafe { nat_salida_jugador(xyz.as_mut_ptr()) } != 0 {
            c.inicio_visto = true;
            let l = format!(
                "inicio vsync={} salida={:08X},{:08X},{:08X} {}",
                vsyncs(),
                xyz[0] as u32,
                xyz[1] as u32,
                xyz[2] as u32,
                linea_volcado()
            );
            escribe(c, l);
        }
    }
    if t != c.ultimo_tick {
        c.ultimo_tick = t;
        let l = linea_volcado();
        escribe(c, l);
    }
}

fn escribe_pad(buf: u32, paso: Option<crate::entrada::Mando>) {
    if buf == 0 {
        return;
    }
    let b = buf as usize as *mut u8;
    unsafe {
        match paso {
            // Botones en lógica negativa, el byte 2 con los bits altos de g_PadButtons; con ejes, analógico (0x73).
            Some(p) => {
                *b = 0;
                *b.add(1) = if p.ejes.is_some() { 0x73 } else { 0x41 };
                *b.add(2) = !(p.botones >> 8) as u8;
                *b.add(3) = !(p.botones & 0xFF) as u8;
                if let Some(e) = p.ejes {
                    for (k, v) in e.iter().enumerate() {
                        *b.add(4 + k) = *v;
                    }
                }
            }
            None => {
                *b = 0xFF;
                *b.add(1) = 0;
            }
        }
    }
}

/// Con `--traza-tras-espera`, la traza se vuelca a la salida de `Frame_Sync` ([`nat_tras_espera`]) en vez de a la
/// entrada.
pub static TRAZA_TRAS_ESPERA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Salida de `Frame_Sync` (parches/n3_tras_espera.txt): tras los mensajes de guion y la cola de aparición que se
/// atienden mientras se espera al VSync.
#[unsafe(no_mangle)]
pub extern "C" fn nat_tras_espera() {
    if TRAZA_TRAS_ESPERA.load(Ordering::Relaxed) {
        crate::traza::fin_fotograma();
    }
}

/// Archivo de `--pausa`: una línea por llamada a `Pause_Update` (parches/t1_pausa.txt, formato en `FORMATO.md`).
pub static PAUSA: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// Los `Sound_Play` de la llamada a `Pause_Update` en curso (muestra, volumen y tono), o `None` fuera de ella.
static SONIDOS_PAUSA: std::sync::Mutex<Option<Vec<(i32, i32, i32)>>> = std::sync::Mutex::new(None);

/// Antes de llamar a `Pause_Update` (parches/t1_pausa.txt): empieza a juntar sus `Sound_Play`.
#[unsafe(no_mangle)]
pub extern "C" fn nat_pausa_empieza() {
    *SONIDOS_PAUSA.lock().unwrap() = Some(Vec::new());
}

/// Un `Sound_Play` (desde `nat_sonido`): si es de la llamada a `Pause_Update` en curso, se apunta.
pub fn sonido_en_pausa(muestra: i32, vol: i32, tono: i32) {
    if let Some(v) = SONIDOS_PAUSA.lock().unwrap().as_mut() {
        v.push((muestra, vol, tono));
    }
}

/// `Pause_Update` (parches/t1_pausa.txt): el fotograma, lo que la función lee de los mandos antes de la llamada,
/// cómo deja la pausa y los `Sound_Play` que hizo (`muestra:volumen:tono`, `-` sin ninguno). Sin `--pausa` no hace
/// nada.
#[unsafe(no_mangle)]
pub extern "C" fn nat_pausa(
    vuelve: i32,
    start: i32,
    lados: i32,
    cruz: i32,
    cruz_abajo: i32,
    analogico: i32,
    lateral: i32,
    giro: i32,
    pausa: i32,
    confirmar: i32,
    continuar: i32,
    no: i32,
    sostenida: i32,
    armada: i32,
    espera: i32,
    lateral_previo: i32,
    giro_previo: i32,
) {
    use std::io::Write as _;
    let sonidos = SONIDOS_PAUSA.lock().unwrap().take().unwrap_or_default();
    if let Some(f) = PAUSA.lock().unwrap().as_mut() {
        let sonidos = if sonidos.is_empty() {
            "-".to_string()
        } else {
            sonidos
                .iter()
                .map(|(m, v, t)| format!("{m}:{v}:{t}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let _ = writeln!(
            f,
            "{} {vuelve} | {start} {lados} {cruz} {cruz_abajo} {analogico} {lateral} {giro} | {pausa} {confirmar} {continuar} {no} {sostenida} {armada} {espera} {lateral_previo} {giro_previo} | {sonidos}",
            vsyncs() / 2
        );
    }
}

/// `ObjFromHandle` (`inl` = 0) o `inl_ObjFromHandle` (1) con un handle caducado cuyo hueco tiene ya otro objeto
/// (parches/t1_handles.txt): el original devuelve el objeto nuevo. Se apunta en el registro con el paso.
#[unsafe(no_mangle)]
pub extern "C" fn nat_handle_caducado(pedido: i32, actual: i32, inl: i32) {
    let t = unsafe { nat_tick() };
    crate::registro::apunta(&format!(
        "handle caducado: paso {t} {} {pedido:08X} da el objeto {actual:08X}",
        if inl != 0 {
            "inl_ObjFromHandle"
        } else {
            "ObjFromHandle"
        }
    ));
}

/// Fin de un fotograma de LEVEL (al entrar en Frame_Sync, parches/n2_fotograma.txt): traza y registro de llamadas.
#[unsafe(no_mangle)]
pub extern "C" fn nat_fin_fotograma() {
    let t = unsafe { nat_tick() };
    if !TRAZA_TRAS_ESPERA.load(Ordering::Relaxed) {
        crate::traza::fin_fotograma();
    }
    crate::llamadas::fin_fotograma(t);
    crate::presentacion::fin_fotograma(t);
}

#[unsafe(no_mangle)]
pub extern "C" fn VSync(modo: i32) -> i32 {
    match modo {
        m if m < 0 => {
            tick();
            vsyncs() as i32
        }
        0 => {
            tick();
            0
        }
        1 => 0,
        n => {
            for _ in 0..n {
                tick();
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn VSyncCallback(f: u32) -> u32 {
    CB_VSYNC.swap(f, Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn ResetCallback() -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn StopCallback() -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn InterruptCallback(_i: u32, _f: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn StartRCnt(_c: u32) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn StopRCnt(_c: u32) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn EnterCriticalSection() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn ExitCriticalSection() {}

#[unsafe(no_mangle)]
pub extern "C" fn DisableEvent(_e: u32) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn FlushCache() {}

#[unsafe(no_mangle)]
pub extern "C" fn _96_remove() {}

/// SetSp: cambia la pila de MIPS del asm transliterado y devuelve la anterior.
#[unsafe(no_mangle)]
pub extern "C" fn SetSp(sp: u32) -> u32 {
    unsafe {
        let p = &raw mut nat_mips_sp;
        let v = *p;
        *p = sp;
        v
    }
}

// --- libpad ---------------------------------------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn PadInitDirect(a: u32, b: u32) {
    PAD1.store(a, Ordering::SeqCst);
    PAD2.store(b, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn PadStartCom() {
    PAD_ACTIVO.store(true, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn PadStopCom() {
    PAD_ACTIVO.store(false, Ordering::SeqCst);
}

/// Estado de libpad: el mando 1 está estable (6); el 2, también si la entrada lo trae y si no, desconectado (0).
#[unsafe(no_mangle)]
pub extern "C" fn PadGetState(puerto: u32) -> u32 {
    let dos = CONTROL
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|c| c.entrada.dos_mandos);
    // El puerto va como en libpad: 0x00 y 0x10 son los dos conectores; los 4 bits bajos, la ranura del multitap
    // (no hay: solo la 0 responde).
    if puerto == 0 || (puerto == 0x10 && dos) {
        6
    } else {
        0
    }
}

/// Sin actuadores ni cambio de modo (el tipo lo decide la entrada de cada paso).
#[unsafe(no_mangle)]
pub extern "C" fn PadInfoMode(_p: u32, _t: u32, _o: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn PadSetMainMode(_p: u32, _o: u32, _l: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn PadSetAct(_p: u32, _d: u32, _l: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn PadSetActAlign(_p: u32, _d: u32) -> u32 {
    0
}
