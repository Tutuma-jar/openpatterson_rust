//! El progreso de la campaña (`GameOpts` y `progress.c` del decomp, `docs/motor/arranque.md`): qué
//! niveles están abiertos, su nota, la munición con que empieza cada uno, los totales de la partida,
//! las medallas y las opciones de sonido. Es lo que se guarda.

use serde::{Deserialize, Serialize};

use crate::partida::ResultadoNivel;

/// Armas de `g_Weapons`.
pub const ARMAS: usize = 13;

/// Una misión de `g_Missions` (`MisTbl_Init`): su registro de progreso y sus niveles. La de índice 6
/// (MSN8) no se juega.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MisionTabla {
    pub slot: usize,
    pub niveles: usize,
}

pub const MISIONES: [MisionTabla; 8] = [
    MisionTabla {
        slot: 0,
        niveles: 3,
    },
    MisionTabla {
        slot: 1,
        niveles: 4,
    },
    MisionTabla {
        slot: 2,
        niveles: 4,
    },
    MisionTabla {
        slot: 3,
        niveles: 3,
    },
    MisionTabla {
        slot: 4,
        niveles: 4,
    },
    MisionTabla {
        slot: 6,
        niveles: 3,
    },
    MisionTabla {
        slot: 7,
        niveles: 3,
    },
    MisionTabla {
        slot: 8,
        niveles: 3,
    },
];

/// Bajas que hacen falta para pasar de «normal» en cada nivel (`k_LevelKillsGoal`).
pub const BAJAS_META: [[u32; 4]; 8] = [
    [21, 49, 40, 9999],
    [5, 9, 35, 17],
    [29, 24, 37, 25],
    [68, 64, 51, 9999],
    [49, 40, 46, 43],
    [49, 32, 30, 51],
    [45, 53, 26, 9999],
    [45, 53, 26, 9999],
];

/// Medallas (`MEDAL_*`): el bit `1 << mi` es la de cada misión (salvo la 6).
pub const MEDALLA_DWI: u32 = 0x100;
pub const MEDALLA_BRONCE: u32 = 0x200;
pub const MEDALLA_PLATA: u32 = 0x400;
pub const MEDALLA_HONOR: u32 = 0x800;
/// Truco de invencible (`CHEAT_INVINCIBLE`).
pub const TRUCO_INVENCIBLE: u32 = 0x80;

/// Un nivel (`LevelRec`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistroNivel {
    /// Munición de cada arma con que empieza (−1: sin el arma).
    pub municion: [i16; ARMAS],
    /// −1, sin nota; 0, 1 o 2 (normal, bien, excelente).
    pub nota: i16,
    /// Salud con que empieza, 16.16.
    pub salud: i32,
    pub abierto: bool,
}

impl Default for RegistroNivel {
    fn default() -> Self {
        Self {
            municion: [-1; ARMAS],
            nota: -1,
            salud: 0,
            abierto: false,
        }
    }
}

/// Una misión (`MisRec`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RegistroMision {
    pub niveles: [RegistroNivel; 4],
    pub hecha: bool,
    /// Su último nivel se ganó jugando.
    pub jugada: bool,
}

/// Los totales de golpes por zona (`hitsHead`…`hitsArmB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Zonas {
    pub cabeza: u32,
    pub torso: u32,
    pub pieza8: u32,
    pub piernas_a: u32,
    pub brazos_a: u32,
    pub piernas_b: u32,
    pub brazos_b: u32,
}

impl Zonas {
    /// Las de un nivel, desde los golpes por pieza.
    pub fn de(z: &[u32]) -> Self {
        let p = |i: usize| z.get(i).copied().unwrap_or(0);
        Self {
            cabeza: p(0),
            // `g_LevelHitsTorso - g_LevelHitsPart8`: las piezas 3, 4 y 7.
            torso: p(3) + p(4) + p(7),
            pieza8: p(8),
            piernas_a: p(10) + p(12) + p(14) + p(16),
            brazos_a: p(6) + p(2),
            piernas_b: p(9) + p(11) + p(13) + p(15),
            brazos_b: p(5) + p(1),
        }
    }
}

/// El largo de `GameOpts.name` (`char name[0xB]`, shell.h:1435): diez letras y el 0.
pub const LARGO_NOMBRE: usize = 0xB;
/// El nombre de una partida sin nombre (`s_OptsSetDefaults_Fmt1`, SHELL.BIN 0x8003AAE4: «noname»), que ponen
/// `Opts_SetDefaults` (shell_main.c:367) y `Opts_NewGame` (:809).
pub const SIN_NOMBRE: &[u8] = b"noname";

/// La calibración de serie de un stick (`Calib_ResetRange`, calib_menu.c:297-310): el centro (128, 128) y las cuatro
/// esquinas desde (0, 0) en el sentido de las agujas del reloj.
pub const CALIBRACION: [u8; 10] = [0x80, 0x80, 0, 0, 0xFF, 0, 0xFF, 0xFF, 0, 0xFF];

/// Las opciones del mando de un jugador en `GameOpts` (shell.h:1472-1530).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandoJugador {
    /// `pNInvertY`: la vista del revés.
    pub invertir: bool,
    /// `pNAutoAim`: la ayuda al apuntar.
    pub ayuda: bool,
    /// `pNVibration`.
    pub vibracion: bool,
    /// `pNFastAim`: la mira rápida.
    pub rapida: bool,
    /// `pNZoomAim`: el zum al apuntar.
    pub zoom: bool,
    /// `pNConfig`: el esquema (0 a 4).
    pub config: u8,
    /// `pNPad1CenterX…` y `pNPad2CenterX…`: la calibración de los dos sticks (`g_CalibRange`).
    pub calibracion: [[u8; 10]; 2],
}

impl Default for MandoJugador {
    /// `Opts_SetDefaults` (shell_main.c:340-365).
    fn default() -> Self {
        Self {
            invertir: false,
            ayuda: true,
            vibracion: true,
            rapida: false,
            zoom: false,
            config: 1,
            calibracion: [CALIBRACION; 2],
        }
    }
}

impl MandoJugador {
    /// Las opciones de la partida (`PlayerApplyOptions`, player.c:296-380), con el mando digital o no.
    pub fn opciones(&self, digital: bool) -> sim::OpcionesMando {
        sim::OpcionesMando {
            esquema: sim::mando::efectivo(u32::from(self.config), digital),
            invertir: self.invertir,
            zoom: self.zoom,
            rapida: self.rapida,
            ayuda: self.ayuda,
        }
    }
}

/// `GameOpts`: lo que se guarda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progreso {
    /// `GameOpts.name`: el nombre del jugador, acabado en 0; lo que sigue al 0 queda de nombres anteriores
    /// (`sprintf` y `strcpy` no lo tocan), como en el original.
    pub nombre: [u8; LARGO_NOMBRE],
    pub disparos: u32,
    pub aciertos: u32,
    pub recibidos: u32,
    pub rotos: u32,
    pub bajas: u32,
    pub zonas: Zonas,
    pub bajas_arma: [u32; ARMAS],
    pub codigo_medalla: u32,
    pub desbloqueado: u32,
    pub escenarios: u32,
    /// Opciones de sonido: volúmenes 0–6, estéreo (0) o mono (1), solo ambiente.
    pub volumen_musica: u8,
    pub volumen_efectos: u8,
    pub sonido_mono: u8,
    pub solo_ambiente: u8,
    /// La misión en curso (índice de [`MISIONES`]) y su nivel.
    pub mision: usize,
    pub nivel: usize,
    /// El nivel en curso de cada misión (`g_Missions[].level`).
    pub nivel_de: [usize; 8],
    pub foto_nueva: bool,
    pub foto: u8,
    pub medallas: u32,
    pub trucos: u32,
    pub trucos_activos: u32,
    pub misiones: [RegistroMision; 10],
    /// Las opciones del mando de los dos jugadores (desde la versión 3).
    pub mandos: [MandoJugador; 2],
    /// `GameOpts.curPlayer`: el jugador de la pantalla de control (0 o 1).
    pub jugador_mando: u8,
}

impl Default for Progreso {
    /// `Opts_SetDefaults` y `Opts_NewGame`.
    fn default() -> Self {
        // `g_GameOpts` empieza a cero (.bss del SLUS) y `Opts_SetDefaults` escribe «noname».
        let mut p = Self {
            nombre: [0; LARGO_NOMBRE],
            disparos: 0,
            aciertos: 0,
            recibidos: 0,
            rotos: 0,
            bajas: 0,
            zonas: Zonas::default(),
            bajas_arma: [0; ARMAS],
            codigo_medalla: 0,
            desbloqueado: 0x7F,
            escenarios: 0x1F,
            volumen_musica: 4,
            volumen_efectos: 4,
            sonido_mono: 0,
            solo_ambiente: 0,
            mision: 0,
            nivel: 0,
            nivel_de: [0; 8],
            foto_nueva: false,
            foto: 0,
            medallas: 0,
            trucos: 0,
            trucos_activos: 0,
            misiones: [RegistroMision::default(); 10],
            mandos: [MandoJugador::default(); 2],
            jugador_mando: 0,
        };
        for m in &mut p.misiones {
            m.niveles[0].salud = 0x80_0000;
        }
        p.misiones[0].niveles[0].abierto = true;
        p.poner_nombre(SIN_NOMBRE);
        p
    }
}

/// Lo que se lanza: la misión y el nivel de [`MISIONES`] (`g_LaunchMission`, `g_LaunchLevel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lanzado {
    pub mision: usize,
    pub nivel: usize,
}

impl Lanzado {
    fn tabla(&self) -> MisionTabla {
        MISIONES[self.mision]
    }

    /// El último nivel de su misión.
    pub fn ultimo(&self) -> bool {
        self.nivel + 1 >= self.tabla().niveles
    }

    /// El nivel del disco (`1_1`…`9_4`): en la última misión, el tercero es el `LVL4`.
    pub fn id(&self) -> String {
        let t = self.tabla();
        let l = if self.mision == 7 && self.nivel == 2 {
            3
        } else {
            self.nivel
        };
        format!("{}_{}", t.slot + 1, l + 1)
    }
}

/// El título de una partida guardada, lo que enseña la lista de guardar y cargar: `MOH-%s (%d%%)`, de donde
/// `Save_BuildList` (save_menu.c:437-468) saca las diez letras del nombre (con espacios detrás) y el porcentaje.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Titulo {
    pub nombre: [u8; LARGO_NOMBRE - 1],
    pub porcentaje: u8,
}

impl Progreso {
    /// La versión del formato guardado: la 4 lleva delante el título ([`Titulo`]) y al final la firma otra vez; la 3,
    /// las opciones del mando; la 2, el nombre como `GameOpts.name` (once bytes); la 1, como texto (siempre «noname»,
    /// antes de la pantalla del nombre).
    pub const VERSION: u32 = 4;

    /// La firma, al principio y al final (`GameOpts.magic` y `magicEnd`, que mira `Load_Step`, load_menu.c:320).
    const FIRMA: &[u8; 5] = b"OPMOH";

    /// En bytes: la firma, la versión, el título, el progreso y la firma.
    pub fn guardar(&self) -> Vec<u8> {
        let mut v = Self::FIRMA.to_vec();
        v.extend_from_slice(&Self::VERSION.to_le_bytes());
        let t = self.titulo();
        v.extend_from_slice(&t.nombre);
        v.push(t.porcentaje);
        v.extend(postcard::to_allocvec(self).expect("serializar el progreso"));
        v.extend_from_slice(Self::FIRMA);
        v
    }

    /// El título de la partida (`Save_MakeTitle`, save_menu.c:547-632).
    pub fn titulo(&self) -> Titulo {
        let mut nombre = [b' '; LARGO_NOMBRE - 1];
        for (d, &c) in nombre
            .iter_mut()
            .zip(self.nombre.iter().take_while(|&&c| c != 0))
        {
            *d = c;
        }
        Titulo {
            nombre,
            porcentaje: self.porcentaje() as u8,
        }
    }

    /// Solo el título de lo guardado, como la lista de la tarjeta, que lee la cabecera de cada archivo
    /// (`Card_LoadNextHeader`): en la versión 4 está aparte y se ve aunque el resto esté dañado; en las de antes sale
    /// del progreso. `None` si no se reconoce.
    pub fn leer_titulo(datos: &[u8]) -> Option<Titulo> {
        let resto = datos.strip_prefix(Self::FIRMA)?;
        let (v, resto) = resto.split_first_chunk::<4>()?;
        if u32::from_le_bytes(*v) != Self::VERSION {
            return Self::leer(datos).map(|p| p.titulo());
        }
        let (nombre, resto) = resto.split_first_chunk()?;
        let &porcentaje = resto.first().filter(|&&p| p <= 99)?;
        Some(Titulo {
            nombre: *nombre,
            porcentaje,
        })
    }

    /// Desde lo guardado (versión 4, la 3, la 2 o la 1); `None` si no es una partida, está dañada o es de otra
    /// versión. Las de antes de la 3 traen las opciones del mando de serie.
    pub fn leer(datos: &[u8]) -> Option<Self> {
        let resto = datos.strip_prefix(Self::FIRMA)?;
        let (v, resto) = resto.split_first_chunk::<4>()?;
        // Lo que la 3 añade al final, de serie, para leer las de antes.
        let mandos_de_serie =
            || postcard::to_allocvec(&([MandoJugador::default(); 2], 0u8)).expect("serializar");
        let p: Self = match u32::from_le_bytes(*v) {
            Self::VERSION => {
                let resto = resto.strip_suffix(Self::FIRMA)?;
                let (p, sobra) = postcard::take_from_bytes(resto.get(LARGO_NOMBRE..)?).ok()?;
                sobra.is_empty().then_some(p)?
            }
            3 => postcard::from_bytes(resto).ok()?,
            2 => {
                let mut v3 = resto.to_vec();
                v3.extend(mandos_de_serie());
                postcard::from_bytes(&v3).ok()?
            }
            1 => {
                // En la 1 el nombre es el primer campo, un texto de postcard (largo y bytes); el resto es igual.
                let (nombre, resto) = postcard::take_from_bytes::<String>(resto).ok()?;
                let mut v2 = vec![0; LARGO_NOMBRE];
                let b = nombre.as_bytes();
                let n = b.len().min(LARGO_NOMBRE - 1);
                v2[..n].copy_from_slice(&b[..n]);
                v2.extend_from_slice(resto);
                v2.extend(mandos_de_serie());
                postcard::from_bytes(&v2).ok()?
            }
            _ => return None,
        };
        (p.mision < 8 && p.nivel < 4).then_some(p)
    }

    /// Escribe el nombre como `sprintf`/`strcpy` en `GameOpts.name`: sus letras (como mucho diez) y el 0; lo que
    /// sigue queda como estaba.
    pub fn poner_nombre(&mut self, texto: &[u8]) {
        let texto: Vec<u8> = texto.iter().copied().take_while(|&b| b != 0).collect();
        let n = texto.len().min(LARGO_NOMBRE - 1);
        self.nombre[..n].copy_from_slice(&texto[..n]);
        self.nombre[n] = 0;
    }

    /// El nombre hasta el 0.
    pub fn nombre_texto(&self) -> String {
        self.nombre
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| char::from(b))
            .collect()
    }

    fn nivel_reg(&mut self, mi: usize, l: usize) -> &mut RegistroNivel {
        &mut self.misiones[MISIONES[mi].slot].niveles[l.min(3)]
    }

    /// Si el nivel `l` de la misión `mi` está abierto.
    pub fn abierto(&self, mi: usize, l: usize) -> bool {
        self.misiones[MISIONES[mi].slot].niveles[l.min(3)].abierto
    }

    /// La nota del nivel.
    pub fn nota(&self, mi: usize, l: usize) -> i16 {
        self.misiones[MISIONES[mi].slot].niveles[l.min(3)].nota
    }

    /// `Game_SetLaunch(LAUNCH_MISSION)`: lo que se va a jugar. Con nota por estrenar, sin trucos de
    /// juego.
    pub fn lanzar(&mut self) -> Lanzado {
        if self.mision == 6 {
            self.mision = 7;
        }
        let l = Lanzado {
            mision: self.mision,
            nivel: self.nivel_de[self.mision],
        };
        self.nivel = l.nivel;
        if l.mision == 7 && l.nivel == 2 {
            self.misiones[8].niveles[3] = self.misiones[8].niveles[2];
        }
        if self.nota(l.mision, l.nivel) == -1 {
            self.trucos_activos &= 1 | 2;
        }
        l
    }

    /// La munición y la salud con que empieza lo lanzado (`None`: la de partida nueva).
    pub fn dotacion(&self, l: &Lanzado) -> Option<Vec<i16>> {
        let r = &self.misiones[l.tabla().slot].niveles[l.nivel];
        r.municion
            .iter()
            .any(|&m| m >= 0)
            .then(|| r.municion.to_vec())
    }

    /// Con el código de medalla (`GameOpts.medalCode`), la salud con que empieza cada vida en lo lanzado: la guardada
    /// del nivel (`Player_NewLife`, main_loop.c:312-318: `mis[mission].lv[level].health`, el registro de
    /// [`Progreso::dotacion`]); sin él, `None` (la llena).
    pub fn salud_vida(&self, l: &Lanzado) -> Option<i32> {
        (self.codigo_medalla != 0).then(|| self.misiones[l.tabla().slot].niveles[l.nivel].salud)
    }

    /// `Progress_Update`: apunta el nivel jugado; con `seguir`, la campaña pasa al siguiente.
    pub fn apuntar(&mut self, l: &Lanzado, r: &ResultadoNivel, nota: i16, seguir: bool) {
        let t = l.tabla();
        if l.ultimo() {
            self.misiones[t.slot].jugada = true;
        }
        // `Progress_SaveWeapons`.
        if l.nivel + 1 < t.niveles {
            let n = self.nivel_reg(l.mision, l.nivel + 1);
            for (i, m) in n.municion.iter_mut().enumerate() {
                *m = r.municion.get(i).copied().unwrap_or(-1);
            }
            n.salud = r.salud;
        }
        // `Progress_AddStats`.
        let e = &r.estadisticas;
        self.disparos += e.disparos;
        self.aciertos += e.aciertos;
        self.recibidos += e.recibidos;
        self.rotos += e.rotos;
        self.bajas += e.bajas;
        let z = Zonas::de(&e.zonas);
        let t = &mut self.zonas;
        t.cabeza += z.cabeza;
        t.torso += z.torso;
        t.pieza8 += z.pieza8;
        t.piernas_a += z.piernas_a;
        t.brazos_a += z.brazos_a;
        t.piernas_b += z.piernas_b;
        t.brazos_b += z.brazos_b;
        let nivel = self.nivel_de[l.mision];
        let reg = self.nivel_reg(l.mision, nivel);
        if nota > reg.nota {
            reg.nota = nota;
        }
        for (i, k) in r.bajas_arma.iter().enumerate().take(ARMAS) {
            self.bajas_arma[i] += k;
        }
        self.foto_nueva = true;
        // `Progress_AwardMedals`.
        let nuevas = self.medallas_nuevas(l, None);
        self.medallas |= nuevas;
        if nuevas & MEDALLA_HONOR != 0 {
            self.trucos |= TRUCO_INVENCIBLE;
        }
        if nuevas & MEDALLA_DWI != 0 {
            self.desbloqueado |= 0x0FE0_0000;
        }
        self.completar_mision(l);
        if seguir {
            self.siguiente_nivel();
        } else {
            let (mut i, mut j) = (l.mision, l.nivel + 1);
            if j >= t_niveles(i) {
                j = 0;
                i = if i == 5 { 7 } else { i + 1 };
            }
            if i < 8 {
                self.nivel_reg(i, j).abierto = true;
            }
        }
    }

    /// `Progress_NextLevel`.
    pub fn siguiente_nivel(&mut self) {
        let cm = self.mision;
        self.nivel_de[cm] += 1;
        let mut n = self.nivel_de[cm];
        if n >= MISIONES[cm].niveles {
            let mut nueva = cm + 1;
            if nueva == 6 {
                nueva += 1;
            }
            if nueva >= 8 {
                self.mision = 7;
                self.nivel_de[7] = MISIONES[7].niveles - 1;
            } else {
                self.mision = nueva;
                self.nivel_de[nueva] = 0;
                n = 0;
            }
        }
        self.nivel = self.nivel_de[self.mision];
        let m = self.mision;
        self.nivel_reg(m, n).abierto = true;
    }

    /// El truco de la misión de `l`, si se acaba de ganar (`Progress_MissionCheatEarned`): todos sus
    /// niveles en excelente. `nota` es la del nivel recién jugado, si aún no está apuntada.
    pub fn truco_ganado(&self, l: &Lanzado, nota: Option<i16>) -> Option<u32> {
        let mi = l.mision;
        let bit = if mi < 7 { 1 << mi } else { 1 << (mi - 1) };
        if self.trucos & bit != 0 {
            return None;
        }
        let todas = (0..MISIONES[mi].niveles).all(|k| {
            let r = match nota {
                Some(n) if k == self.nivel_de[mi] => n,
                _ => self.nota(mi, k),
            };
            r == 2
        });
        todas.then_some(bit)
    }

    fn completar_mision(&mut self, l: &Lanzado) {
        if let Some(b) = self.truco_ganado(l, None) {
            self.trucos |= b;
        }
        if !l.ultimo() {
            return;
        }
        self.misiones[l.tabla().slot].hecha = true;
        match l.mision {
            1 => self.desbloqueado |= 0x180,
            2 => self.desbloqueado |= 0x1E00,
            3 => {
                self.desbloqueado |= 0x2000;
                self.escenarios |= 0x20;
            }
            4 => self.desbloqueado |= 0xC000,
            5 => self.desbloqueado |= 0xF_0000,
            7 => {
                self.desbloqueado |= 0x10_0000;
                self.escenarios |= 0x40;
            }
            _ => {}
        }
    }

    /// `Progress_MedalMask`: las medallas nuevas tras jugar `l`. `nota` como en [`truco_ganado`].
    pub fn medallas_nuevas(&self, l: &Lanzado, nota: Option<i16>) -> u32 {
        let (mut hechas, mut estrellas, mut todas, mut mascara) = (0, 0, 0, 0);
        for m in (0..8).filter(|&m| m != 6) {
            let n = MISIONES[m].niveles;
            let cnt = (0..n)
                .filter(|&k| {
                    let r = match nota {
                        Some(x) if m == l.mision && k == self.nivel_de[m] => x,
                        _ => self.nota(m, k),
                    };
                    r == 2
                })
                .count();
            let acabada = (m == l.mision && l.ultimo()) || self.misiones[MISIONES[m].slot].jugada;
            if acabada {
                hechas += 1;
            }
            if cnt + 1 >= n && acabada {
                estrellas += 1;
                if self.medallas & (1 << m) == 0 {
                    mascara |= 1 << m;
                }
                if cnt >= n {
                    todas += 1;
                }
            }
        }
        let fin = (l.nivel == 2 && l.mision == 7) || self.misiones[8].jugada;
        if hechas >= 7 && fin {
            let mut dar = |b: u32, si: bool| {
                if si && self.medallas & b == 0 {
                    mascara |= b;
                }
            };
            dar(MEDALLA_BRONCE, true);
            dar(MEDALLA_PLATA, estrellas >= 4);
            dar(MEDALLA_HONOR, estrellas >= 7);
            dar(MEDALLA_DWI, todas >= 7 || self.codigo_medalla != 0);
        }
        mascara
    }

    /// La nota del nivel (`PmEval_ShowOverall`).
    pub fn calificar(l: &Lanzado, r: &ResultadoNivel) -> i16 {
        if !r.completo || r.estadisticas.bajas < BAJAS_META[l.mision][l.nivel.min(3)] {
            0
        } else if r.salud as f32 / 8_388_608.0 > 0.75 {
            2
        } else {
            1
        }
    }

    /// Lo que va de campaña, para el título de la partida guardada (`Save_MakeTitle`, save_menu.c:568-588): los
    /// niveles con nota sobre 24, como mucho 99. Cuenta los cuatro registros de cada misión de `g_Missions`, también
    /// el cuarto de las de tres niveles.
    pub fn porcentaje(&self) -> u32 {
        let n = MISIONES
            .iter()
            .flat_map(|m| &self.misiones[m.slot].niveles)
            .filter(|l| l.nota >= 0)
            .count() as u32;
        (n * 100 / 24).min(99)
    }
}

fn t_niveles(mi: usize) -> usize {
    MISIONES.get(mi).map_or(0, |t| t.niveles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ganado(bajas: u32) -> ResultadoNivel {
        let e = sim::estadisticas::Estadisticas {
            bajas,
            ..Default::default()
        };
        ResultadoNivel {
            municion: vec![10; ARMAS],
            bajas_arma: vec![0; ARMAS],
            cumplidos: 1,
            objetivos: 1,
            completo: true,
            salud: 0x80_0000,
            estadisticas: e,
        }
    }

    #[test]
    fn la_campana_entera_da_todas_las_medallas() {
        let mut p = Progreso::default();
        let mut jugados = Vec::new();
        for _ in 0..24 {
            let l = p.lanzar();
            jugados.push(l.id());
            let r = ganado(100);
            let nota = Progreso::calificar(&l, &r);
            assert_eq!(nota, 2);
            p.apuntar(&l, &r, nota, true);
        }
        assert_eq!(jugados, crate::campana::niveles());
        assert_eq!(
            p.medallas,
            0xBF | MEDALLA_BRONCE | MEDALLA_PLATA | MEDALLA_HONOR | MEDALLA_DWI
        );
        assert_eq!(p.porcentaje(), 99);
        // La munición pasa al nivel siguiente de la misión.
        assert_eq!(p.misiones[0].niveles[1].municion, [10; ARMAS]);
        let q = Progreso::leer(&p.guardar()).expect("leer lo guardado");
        assert_eq!(p, q);
        assert!(Progreso::leer(b"OPMOH\x02\0\0\0").is_none());
        assert!(Progreso::leer(b"OPMOH\x03\0\0\0").is_none());
        assert!(Progreso::leer(b"OPMOH\x04\0\0\0").is_none());
    }

    /// `Save_MakeTitle`: las diez letras con espacios y los niveles con nota de los 24, sin decimales; el cuarto
    /// registro de una misión de tres niveles también cuenta (save_menu.c:573 mira siempre cuatro).
    #[test]
    fn el_titulo_de_la_partida() {
        let mut p = Progreso::default();
        p.poner_nombre(b"JIMMY");
        assert_eq!(
            p.titulo(),
            Titulo {
                nombre: *b"JIMMY     ",
                porcentaje: 0
            }
        );
        p.misiones[0].niveles[0].nota = 0;
        assert_eq!(p.titulo().porcentaje, 4);
        p.misiones[8].niveles[2].nota = 2;
        p.misiones[8].niveles[3].nota = 2;
        assert_eq!(p.titulo().porcentaje, 12);
        // El registro 5 no es de ninguna misión de la tabla.
        p.misiones[5].niveles[0].nota = 2;
        assert_eq!(p.titulo().porcentaje, 12);
        assert_eq!(Progreso::leer_titulo(&p.guardar()), Some(p.titulo()));
    }

    /// Una partida cortada o sin la firma del final no se carga, pero su título se sigue leyendo, como en la tarjeta
    /// (la cabecera va aparte de los datos).
    #[test]
    fn el_titulo_de_una_partida_danada() {
        let mut p = Progreso::default();
        p.poner_nombre(b"PATTERSON");
        let datos = p.guardar();
        assert_eq!(Progreso::leer(&datos), Some(p.clone()));
        for n in 20..datos.len() {
            assert_eq!(Progreso::leer(&datos[..n]), None);
            assert_eq!(Progreso::leer_titulo(&datos[..n]), Some(p.titulo()));
        }
        for n in 0..20 {
            assert_eq!(Progreso::leer_titulo(&datos[..n]), None);
        }
        let mut de_mas = datos[..datos.len() - 5].to_vec();
        de_mas.extend(b"xOPMOH");
        assert_eq!(Progreso::leer(&de_mas), None);
        assert_eq!(Progreso::leer_titulo(b"otra cosa cualquiera"), None);
    }

    /// Con el código de medalla, la salud de cada vida es la guardada del nivel (la que dejó el anterior de la
    /// misión, o la llena en el primero: `Opts_NewGame`); sin él, ninguna.
    #[test]
    fn la_salud_del_codigo_de_medalla() {
        let mut p = Progreso::default();
        let l = p.lanzar();
        assert_eq!(p.salud_vida(&l), None);
        p.codigo_medalla = 1;
        assert_eq!(p.salud_vida(&l), Some(0x80_0000));
        let r = ResultadoNivel {
            salud: 0x25_0000,
            ..ganado(100)
        };
        p.apuntar(&l, &r, 2, true);
        let l = p.lanzar();
        assert_eq!(l.id(), "1_2");
        assert_eq!(p.salud_vida(&l), Some(0x25_0000));
    }

    /// Una partida de la versión 1 escrita por el port de 8c310e9 (nombre «noname» como texto, la medalla 0x205,
    /// la misión del registro 2 hecha con la nota 2 y 40 balas del arma 3 en su segundo nivel, efectos a 6 y en
    /// curso la misión 2, nivel 1) se lee con el nombre en sus once bytes y el resto igual.
    /// Una partida de la versión 2 (escrita por el port de d8e7f8c: «JIMMY», las medallas 0x205, efectos a 6, en curso
    /// la misión 2, nivel 1, con la misión del registro 2 hecha y la nota 2 en su segundo nivel) se lee con las
    /// opciones del mando de serie (`Opts_SetDefaults`); guardada otra vez es de la 4 y guarda las que se cambien.
    #[test]
    fn lee_la_version_2() {
        let h = concat!(
            "4F504D4F48020000004A494D4D5900000000000000000000000000000000000000000000000000000000000000007F1F",
            "040600000201000000000000000000008504000001010101010101010101010101018080800801010101010101010101",
            "010101010100000101010101010101010101010101000001010101010101010101010101010000000001010101010101",
            "010101010101018080800800010101010101010101010101010100000101010101010101010101010101000001010101",
            "010101010101010101010000000001010101010101010101010101018080800800010101010101010101010101010400",
            "000101010101010101010101010101000001010101010101010101010101010000010001010101010101010101010101",
            "018080800800010101010101010101010101010100000101010101010101010101010101000001010101010101010101",
            "010101010000000001010101010101010101010101018080800800010101010101010101010101010100000101010101",
            "010101010101010101000001010101010101010101010101010000000001010101010101010101010101018080800800",
            "010101010101010101010101010100000101010101010101010101010101000001010101010101010101010101010000",
            "000001010101010101010101010101018080800800010101010101010101010101010100000101010101010101010101",
            "010101000001010101010101010101010101010000000001010101010101010101010101018080800800010101010101",
            "010101010101010100000101010101010101010101010101000001010101010101010101010101010000000001010101",
            "010101010101010101018080800800010101010101010101010101010100000101010101010101010101010101000001",
            "010101010101010101010101010000000001010101010101010101010101018080800800010101010101010101010101",
            "0101000001010101010101010101010101010000010101010101010101010101010100000000",
        );
        let datos: Vec<u8> = (0..h.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(&datos[5..9], &2u32.to_le_bytes());
        let mut p = Progreso::leer(&datos).expect("leer la versión 2");
        let mut q = Progreso {
            medallas: 0x205,
            volumen_efectos: 6,
            mision: 2,
            nivel: 1,
            ..Progreso::default()
        };
        q.poner_nombre(b"JIMMY");
        q.misiones[2].hecha = true;
        q.misiones[2].niveles[1].nota = 2;
        assert_eq!(p, q);
        for m in &p.mandos {
            assert_eq!(
                (m.invertir, m.ayuda, m.vibracion, m.rapida, m.zoom, m.config),
                (false, true, true, false, false, 1)
            );
            assert_eq!(
                m.calibracion,
                [[0x80, 0x80, 0, 0, 0xFF, 0, 0xFF, 0xFF, 0, 0xFF]; 2]
            );
        }
        assert_eq!(p.jugador_mando, 0);
        p.mandos[1] = MandoJugador {
            invertir: true,
            ayuda: false,
            vibracion: false,
            rapida: true,
            zoom: true,
            config: 4,
            calibracion: [[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], CALIBRACION],
        };
        p.jugador_mando = 1;
        // La 3, que solo llevaba detrás de la versión el progreso, y la que se guarda ahora.
        let mut v3 = b"OPMOH\x03\0\0\0".to_vec();
        v3.extend(postcard::to_allocvec(&p).unwrap());
        assert_eq!(Progreso::leer(&v3).as_ref(), Some(&p));
        assert_eq!(Progreso::leer_titulo(&v3), Some(p.titulo()));
        let v4 = p.guardar();
        assert_eq!(&v4[5..9], &4u32.to_le_bytes());
        assert_eq!(Progreso::leer(&v4), Some(p));
    }

    /// Las opciones de la partida que salen de las del mando (`PlayerApplyOptions`, player.c:346-377): el esquema
    /// 1 a 4 el suyo, el 0 el 0, y con el mando digital el 5.
    #[test]
    fn opciones_del_mando() {
        let mut m = MandoJugador::default();
        assert_eq!(m.opciones(false), sim::OpcionesMando::default());
        assert_eq!(m.opciones(true).esquema, 5);
        m.config = 0;
        m.invertir = true;
        m.zoom = true;
        let o = m.opciones(false);
        assert_eq!(
            (o.esquema, o.invertir, o.zoom, o.rapida, o.ayuda),
            (0, true, true, false, true)
        );
    }

    #[test]
    fn lee_la_version_1() {
        let h = concat!(
            "4F504D4F4801000000066E6F6E616D6500000000000000000000000000000000000000000000000000007F1F04060000",
            "020100000000000000000000850400000101010101010101010101010101808080080101010101010101010101010101",
            "010000010101010101010101010101010100000101010101010101010101010101000000000101010101010101010101",
            "010101808080080001010101010101010101010101010000010101010101010101010101010100000101010101010101",
            "010101010101000000000101010101010101010101010101808080080001010150010101010101010101040000010101",
            "010101010101010101010100000101010101010101010101010101000001000101010101010101010101010101808080",
            "080001010101010101010101010101010000010101010101010101010101010100000101010101010101010101010101",
            "000000000101010101010101010101010101808080080001010101010101010101010101010000010101010101010101",
            "010101010100000101010101010101010101010101000000000101010101010101010101010101808080080001010101",
            "010101010101010101010000010101010101010101010101010100000101010101010101010101010101000000000101",
            "010101010101010101010101808080080001010101010101010101010101010000010101010101010101010101010100",
            "000101010101010101010101010101000000000101010101010101010101010101808080080001010101010101010101",
            "010101010000010101010101010101010101010100000101010101010101010101010101000000000101010101010101",
            "010101010101808080080001010101010101010101010101010000010101010101010101010101010100000101010101",
            "010101010101010101000000000101010101010101010101010101808080080001010101010101010101010101010000",
            "01010101010101010101010101010000010101010101010101010101010100000000",
        );
        let datos: Vec<u8> = (0..h.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(&datos[5..9], &1u32.to_le_bytes());
        let p = Progreso::leer(&datos).expect("leer la versión 1");
        let mut q = Progreso {
            medallas: 0x205,
            volumen_efectos: 6,
            mision: 2,
            nivel: 1,
            ..Progreso::default()
        };
        q.misiones[2].hecha = true;
        q.misiones[2].niveles[1].nota = 2;
        q.misiones[2].niveles[1].municion[3] = 40;
        assert_eq!(p, q);
        assert_eq!(&p.nombre, b"noname\0\0\0\0\0");
        assert_eq!(
            Progreso::leer_titulo(&datos),
            Some(Titulo {
                nombre: *b"noname    ",
                porcentaje: 4
            })
        );
        // Guardada otra vez, ya es de la 4 y se lee igual.
        let v4 = p.guardar();
        assert_eq!(&v4[5..9], &4u32.to_le_bytes());
        assert_eq!(Progreso::leer(&v4), Some(q));
        // Un texto de más de diez letras se corta en diez y el 0.
        let mut largo = datos[..9].to_vec();
        largo.push(12);
        largo.extend_from_slice(b"ABCDEFGHIJKL");
        largo.extend_from_slice(&datos[16..]);
        assert_eq!(&Progreso::leer(&largo).unwrap().nombre, b"ABCDEFGHIJ\0");
    }

    /// El nombre se escribe como `sprintf`/`strcpy`: lo que sigue al 0 se queda.
    #[test]
    fn poner_nombre_como_strcpy() {
        let mut p = Progreso::default();
        p.poner_nombre(b"JIMMYPATTERSON");
        assert_eq!(&p.nombre, b"JIMMYPATTE\0");
        p.poner_nombre(SIN_NOMBRE);
        assert_eq!(&p.nombre, b"noname\0TTE\0");
        assert_eq!(p.nombre_texto(), "noname");
        let q = Progreso::leer(&p.guardar()).unwrap();
        assert_eq!(q.nombre, p.nombre);
    }
}
