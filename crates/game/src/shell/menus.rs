//! Las pantallas de la shell montadas desde los guiones `.sst` de `DATA\GLOBAL.RSC`, como
//! `Menu_Parse` y `Menu_ResolveLinks` (`src/shell/menu.c`, `docs/motor/menus.md` del decomp).
//!
//! Un guion es una lista de registros: una pantalla (1) abre la pantalla en curso; un elemento (2), el
//! elemento en curso; las imágenes (3 y 6) van al elemento en curso (su rótulo con `fixed`, si no una
//! opción más); el fondo (5) y el primer plano (0xC) abren elementos sueltos de la pantalla; el vídeo
//! (7) va al elemento en curso. Los actores (0xA) son de la pantalla en curso y las claves (0xB), de su
//! último actor (`Menu_Parse`, menu.c:461-499); los modelos (4) solo se cuentan: los dos del disco se
//! llaman `NULL` y `MenuModel_Load` no crea nada (informe F8).

use assets::sst::{self, Record};

/// Una imagen de un elemento (`MenuImage`): con la textura entera (registro 3) o un trozo (6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imagen {
    /// Recurso de la textura, por ejemplo `mtitle1\titlel.tim`; `NULL` no carga nada.
    pub nombre: String,
    pub x: i32,
    pub y: i32,
    /// Tamaño en pantalla si `ajustada`; si no, el de la textura (o del trozo).
    pub w: i32,
    pub h: i32,
    pub ajustada: bool,
    pub girada: bool,
    /// Textura en `DATA\GLOBAL2.RSC`.
    pub alt: bool,
    /// Trozo de la textura (x, y, ancho, alto), solo del registro 6.
    pub trozo: Option<[i32; 4]>,
    /// Posición en la tabla de ordenación (0–0x5FF; más alto, más al fondo).
    pub profundidad: i32,
    /// Los extremos del vaivén de color y sus pasos (-1: ninguno; el color es `desde`).
    pub desde: [u8; 3],
    pub hasta: [u8; 3],
    pub periodo: i32,
    pub oculta: bool,
    /// El cursor de opciones la salta.
    pub deshabilitada: bool,
    /// Semitransparente, con la mezcla 0 (la media; `MenuImage.semi` y `abr`): solo la pone `CalibMenu_OnEnter`.
    pub semi: bool,
    /// El vaivén de color en curso (sigue de una visita a la siguiente, como en el original).
    pub pulso: super::dibujo::Pulso,
}

impl Imagen {
    fn de(i: &sst::Image) -> Self {
        Self {
            nombre: i.name.clone(),
            x: i.x,
            y: i.y,
            w: i.w,
            h: i.h,
            ajustada: i.sized != 0,
            girada: i.rotated != 0,
            alt: i.alt_rsc != 0,
            trozo: None,
            profundidad: i.depth,
            desde: [i.from[0], i.from[1], i.from[2]],
            hasta: [i.to[0], i.to[1], i.to[2]],
            periodo: i.pulse_period,
            oculta: false,
            deshabilitada: false,
            semi: false,
            pulso: Default::default(),
        }
    }

    fn de_trozo(i: &sst::SubImage) -> Self {
        let c = [i.color[0], i.color[1], i.color[2]];
        Self {
            nombre: i.name.clone(),
            x: i.x,
            y: i.y,
            w: i.w,
            h: i.h,
            ajustada: i.sized != 0,
            girada: false,
            alt: i.alt_rsc != 0,
            trozo: Some([i.sub_x, i.sub_y, i.sub_w, i.sub_h]),
            profundidad: i.depth,
            desde: c,
            hasta: c,
            periodo: -1,
            oculta: false,
            deshabilitada: false,
            semi: false,
            pulso: Default::default(),
        }
    }

    /// No carga nada.
    pub fn vacia(&self) -> bool {
        self.nombre.eq_ignore_ascii_case("NULL")
    }
}

/// Un vídeo de un elemento (`MenuMovie`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pelicula {
    pub ruta: String,
    pub ultimo: i32,
    pub doble: bool,
}

/// Un elemento de una pantalla (`MenuItem`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Elemento {
    pub nombre: String,
    /// La pantalla a la que lleva (índice en [`Menus::pantallas`]); `_no_link` o un nombre que no
    /// está, ninguna.
    pub enlace: Option<usize>,
    pub nombre_enlace: String,
    /// Estilo de dibujo (0–15).
    pub estilo: u8,
    pub rotulo: Option<Imagen>,
    pub opciones: Vec<Imagen>,
    /// La opción elegida.
    pub opcion: usize,
    pub peliculas: Vec<Pelicula>,
    pub modelos: usize,
    pub oculto: bool,
    /// El cursor lo salta.
    pub deshabilitado: bool,
    /// Se dibuja como el elegido aunque el cursor no esté en él (`MenuItem.lit`, `Menu_Draw`, menu.c:1473); lo ponen
    /// los dos jugadores de `m_uniform`.
    pub encendido: bool,
}

/// Una pantalla (`Menu`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pantalla {
    pub nombre: String,
    pub elementos: Vec<Elemento>,
    /// El elemento elegido.
    pub cursor: usize,
    pub fondo: Option<Elemento>,
    pub primer_plano: Option<Elemento>,
    /// La tabla de palabras (registro 9).
    pub tabla: Vec<u32>,
    /// Los actores animados (`Menu.actors`), con sus pistas.
    pub actores: Vec<super::modelo::Actor>,
    /// Las texturas de los actores (`MenuActor.tex`, `tex2`), que se suben a la VRAM al entrar.
    pub texturas_actores: Vec<assets::tim::Tim>,
}

impl Pantalla {
    /// El índice del elemento llamado `nombre`.
    pub fn elemento(&self, nombre: &str) -> Option<usize> {
        self.elementos.iter().position(|e| e.nombre == nombre)
    }
}

/// Todas las pantallas de los guiones.
#[derive(Debug, Clone, Default)]
pub struct Menus {
    pub pantallas: Vec<Pantalla>,
    /// Las dos variantes del título (`mtitle1` y `mtitle2`), tal como se montan; en [`Menus::pantallas`]
    /// está la que se usa ([`Menus::usar_titulo`]).
    pub titulos: Vec<Pantalla>,
    /// La posición de la vista de los modelos en el título (`k_TitleEnter_ViewPos`, de `SHELL.BIN`).
    pub vista_titulo: [i32; 3],
}

/// Dónde va el siguiente registro de imagen, vídeo o modelo.
#[derive(Clone, Copy)]
enum Destino {
    Nada,
    Elemento,
    Fondo,
    PrimerPlano,
}

impl Menus {
    /// Añade las pantallas de un guion.
    pub fn leer(&mut self, guion: &[u8]) -> Result<(), String> {
        let recs = sst::parse(guion).map_err(|e| e.to_string())?;
        let mut destino = Destino::Nada;
        for r in recs {
            if let Record::Menu { name } = &r {
                self.pantallas.push(Pantalla {
                    nombre: name.clone(),
                    ..Default::default()
                });
                destino = Destino::Nada;
                continue;
            }
            let p = self
                .pantallas
                .last_mut()
                .ok_or("registro antes de la primera pantalla")?;
            let el = match destino {
                Destino::Elemento => p.elementos.last_mut(),
                Destino::Fondo => p.fondo.as_mut(),
                Destino::PrimerPlano => p.primer_plano.as_mut(),
                Destino::Nada => None,
            };
            match r {
                Record::Item { name, link, style } => {
                    p.elementos.push(Elemento {
                        nombre: name,
                        nombre_enlace: link,
                        estilo: style.clamp(0, 0xF) as u8,
                        ..Default::default()
                    });
                    destino = Destino::Elemento;
                }
                Record::Backdrop => {
                    p.fondo = Some(Elemento::default());
                    destino = Destino::Fondo;
                }
                Record::Overlay => {
                    p.primer_plano = Some(Elemento::default());
                    destino = Destino::PrimerPlano;
                }
                Record::Image(i) => {
                    if let Some(el) = el {
                        poner(el, Imagen::de(&i), i.fixed);
                    }
                }
                Record::SubImage(i) => {
                    if let Some(el) = el {
                        poner(el, Imagen::de_trozo(&i), i.fixed);
                    }
                }
                Record::Movie {
                    name,
                    last_frame,
                    double_speed,
                } => {
                    if let Some(el) = el {
                        el.peliculas.push(Pelicula {
                            ruta: name,
                            ultimo: last_frame,
                            doble: double_speed != 0,
                        });
                    }
                }
                Record::Model(_) => {
                    if let Some(el) = el {
                        el.modelos += 1;
                    }
                }
                Record::Table(t) => p.tabla = t,
                Record::Actor(a) => p.actores.push(super::modelo::Actor::de(&a)),
                // `REC_KEY`: a la pista del último actor (`menu->actors->prev`); sin actor, nada.
                Record::Key(k) => {
                    if let Some(a) = p.actores.last_mut() {
                        a.pista.anadir(&k);
                    }
                }
                Record::Box(_) | Record::Menu { .. } => {}
            }
        }
        Ok(())
    }

    /// Cambia cada nombre de enlace por su pantalla (`Menu_ResolveLinks`: con dos del mismo nombre,
    /// la última).
    pub fn enlazar(&mut self) {
        let nombres: Vec<String> = self.pantallas.iter().map(|p| p.nombre.clone()).collect();
        for p in &mut self.pantallas {
            for e in &mut p.elementos {
                e.enlace = nombres.iter().rposition(|n| *n == e.nombre_enlace);
            }
        }
    }

    /// Pone la variante `v` (1 o 2) del título en el sitio del título en curso (`TitleMenu_Create`,
    /// title_menu.c:45-51) y vuelve a resolver los enlaces.
    pub fn usar_titulo(&mut self, v: u8) {
        let Some(t) = self.titulos.get(usize::from(v.clamp(1, 2)) - 1).cloned() else {
            return;
        };
        if let Some(i) = self.pantallas.iter().rposition(|p| p.nombre == t.nombre) {
            self.pantallas[i] = t;
        } else {
            self.pantallas.push(t);
        }
        self.enlazar();
    }

    /// La pantalla llamada `nombre` (`FindMenuByName`: la primera).
    pub fn buscar(&self, nombre: &str) -> Option<usize> {
        self.pantallas.iter().position(|p| p.nombre == nombre)
    }
}

fn poner(el: &mut Elemento, img: Imagen, fija: bool) {
    if fija {
        el.rotulo = Some(img);
    } else {
        el.opciones.push(img);
    }
}
