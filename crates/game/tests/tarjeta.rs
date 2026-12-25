//! Las pantallas de guardar y de cargar (`save_menu.c`, `load_menu.c`) con las quince partidas en memoria: lo que se ve
//! en cada paso, moverse, guardar, sustituir, cargar y los fallos. Fotograma a fotograma frente al original las compara
//! `tools/oraculo/tests/f13_tarjeta.rs`. Sin `OPENPATTERSON_DISC` se saltan con un aviso.

use std::sync::OnceLock;

use game::shell::Menus;
use game::shell::control;
use game::shell::dibujo::Pieza;
use game::shell::flujo::{Boton, Salida, Shell, botones};
use game::shell::progreso::{MISIONES, MandoJugador, Progreso};
use game::shell::tarjeta::{
    BLOQUES, Bloque, DIGITOS, LETRAS, MARCA_DIGITO, MARCA_HECHO, MARCA_ICONO, MARCA_LINEA,
    MARCA_MENSAJE, MARCA_PORCIENTO, SI_O_NO, cargar, guardar,
};

/// `SFX_MOVE`, `SFX_ACCEPT`, `SFX_BACK` y `SFX_DENIED`.
const MOVER: u16 = 5;
const ACEPTAR: u16 = 6;
const ATRAS: u16 = 7;
const NO: u16 = control::SFX_NO;

fn menus() -> Option<&'static Menus> {
    static M: OnceLock<Option<Menus>> = OnceLock::new();
    M.get_or_init(|| {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return None;
        };
        let mut d = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        Some(game::shell::cargar(&mut d, 1).expect("montar las pantallas"))
    })
    .as_ref()
}

/// La shell con su tarjeta: hace lo que la aplicación con lo que pide.
struct Banco {
    s: Shell,
    bloques: Vec<Bloque>,
    /// La próxima escritura falla.
    falla: bool,
    escrituras: Vec<usize>,
    lecturas: Vec<usize>,
    sonidos: Vec<u16>,
    /// Los huecos donde se ha pedido el icono.
    iconos: Vec<String>,
}

fn banco(pantalla: &str, bloques: &[Bloque]) -> Option<Banco> {
    let mut s = Shell::new(menus()?.clone());
    s.con_nombre = true;
    s.progreso.poner_nombre(b"JIMMY");
    s.empezar_en(pantalla);
    let mut b = bloques.to_vec();
    b.resize(BLOQUES, Bloque::Libre);
    let mut b = Banco {
        s,
        bloques: b,
        falla: false,
        escrituras: Vec::new(),
        lecturas: Vec::new(),
        sonidos: Vec::new(),
        iconos: Vec::new(),
    };
    // El primer paso entra en la pantalla.
    b.paso(None);
    Some(b)
}

impl Banco {
    fn paso(&mut self, b: Option<Boton>) {
        self.s.paso(botones(|x| Some(x) == b));
        loop {
            let v = std::mem::take(&mut self.s.salidas);
            if v.is_empty() {
                break;
            }
            for o in v {
                match o {
                    Salida::LeerTarjeta => self.s.tarjeta_leida(&self.bloques),
                    Salida::Guardar(k) => {
                        self.escrituras.push(k);
                        let ok = !std::mem::take(&mut self.falla);
                        if ok {
                            self.bloques[k] = Bloque::Datos(self.s.progreso.guardar());
                        }
                        self.s.guardado(ok);
                    }
                    Salida::Cargar(k) => {
                        self.lecturas.push(k);
                        let p = match &self.bloques[k] {
                            Bloque::Datos(d) => Progreso::leer(d),
                            _ => None,
                        };
                        self.s.cargado(p);
                    }
                    Salida::Sonido { id, .. } => self.sonidos.push(id),
                    Salida::IconoPartida(en) => self.iconos.push(en),
                    _ => {}
                }
            }
        }
    }

    fn quieto(&mut self, n: usize) {
        for _ in 0..n {
            self.paso(None);
        }
    }

    /// Pulsa y suelta; lo que ha sonado.
    fn pulsar(&mut self, b: Boton) -> Vec<u16> {
        self.sonidos.clear();
        self.paso(Some(b));
        self.paso(None);
        std::mem::take(&mut self.sonidos)
    }

    /// Las imágenes del fondo con esa marca que se ven, contadas desde la primera.
    fn ve(&self, marca: i32) -> Vec<i32> {
        self.s.menus.pantallas[self.s.actual]
            .fondo
            .as_ref()
            .unwrap()
            .opciones
            .iter()
            .filter(|o| o.w == marca)
            .enumerate()
            .filter(|(_, o)| !o.oculta)
            .map(|(i, _)| i as i32)
            .collect()
    }

    /// El porcentaje que forman los dígitos a la vista.
    fn porcentaje(&self) -> Option<usize> {
        let f = &self.s.menus.pantallas[self.s.actual]
            .fondo
            .as_ref()
            .unwrap()
            .opciones;
        let k = f.iter().position(|o| o.w == MARCA_DIGITO).unwrap();
        let v: Vec<usize> = (0..DIGITOS - 1).filter(|i| !f[k + i].oculta).collect();
        assert_eq!(self.ve(MARCA_PORCIENTO).len(), usize::from(!v.is_empty()));
        assert_eq!(self.ve(MARCA_HECHO).len(), usize::from(!v.is_empty()));
        assert_eq!(self.ve(MARCA_ICONO).len(), usize::from(!v.is_empty()));
        match v[..] {
            [] => None,
            [u] => Some(u),
            [u, d] => Some(u + (d - 10) * 10),
            _ => panic!("dígitos a la vista: {v:?}"),
        }
    }

    /// Los nombres que se dibujan, uno por línea (las letras a la vista, por su `y`).
    fn nombres(&self) -> Vec<String> {
        let p = &self.s.menus.pantallas[self.s.actual];
        let f = &p.fondo.as_ref().unwrap().opciones;
        let mut v = vec![String::new(); BLOQUES];
        let mut letras: Vec<(i32, i32, char)> = self
            .s
            .dibujos
            .iter()
            .filter_map(|d| match d {
                Pieza::Imagen(d) => {
                    let k = LETRAS.clone().take(26).find(|&k| f[k].nombre == d.nombre)?;
                    Some((d.y, d.x, char::from(b'A' + (k - LETRAS.start) as u8)))
                }
                _ => None,
            })
            .collect();
        letras.sort();
        for (y, x, c) in letras {
            let i = p
                .tabla
                .chunks_exact(2)
                .position(|t| t[1] as i32 == y && (0..140).contains(&(x - t[0] as i32)))
                .expect("una letra fuera de las líneas");
            v[i].push(c);
        }
        while v.last().is_some_and(String::is_empty) {
            v.pop();
        }
        v
    }

    /// Qué elementos puede elegir el cursor.
    fn habilitados(&self) -> Vec<usize> {
        let p = &self.s.menus.pantallas[self.s.actual];
        (0..p.elementos.len())
            .filter(|&i| !p.elementos[i].deshabilitado)
            .collect()
    }

    fn cursor(&self) -> usize {
        self.s.menus.pantallas[self.s.actual].cursor
    }

    /// Espera a la lista y a que se lea el mando: al entrar, la espera del mando empieza ocho pasos después que la de la
    /// máquina (`g_InputEnabled`).
    fn lista(&mut self, mensaje: i32) {
        self.hasta(mensaje);
        self.quieto(12);
    }

    /// Da pasos hasta que se ve ese mensaje; mientras, exige que no haya nunca más de uno.
    fn hasta(&mut self, mensaje: i32) {
        for _ in 0..200 {
            let v = self.ve(MARCA_MENSAJE);
            assert!(v.len() <= 1, "mensajes a la vez: {v:?}");
            if v == [mensaje] {
                return;
            }
            self.paso(None);
        }
        panic!("no llega el mensaje {mensaje}");
    }
}

fn partida(nombre: &[u8], niveles: usize) -> Progreso {
    let mut p = Progreso::default();
    p.poner_nombre(nombre);
    for n in 0..niveles {
        p.misiones[MISIONES[n / 4].slot].niveles[n % 4].nota = 1;
    }
    p
}

fn datos(nombre: &[u8], niveles: usize) -> Bloque {
    Bloque::Datos(partida(nombre, niveles).guardar())
}

fn leida(b: &Bloque) -> Progreso {
    match b {
        Bloque::Datos(d) => Progreso::leer(d).expect("una partida entera"),
        _ => panic!("sin partida: {b:?}"),
    }
}

/// Lo que se ve en cada paso de guardar en una tarjeta vacía: un mensaje cada vez, y las líneas solo con la lista.
#[test]
fn guardar_con_la_lista_vacia() {
    let Some(mut b) = banco("m_save", &[]) else {
        return;
    };
    b.s.sin_guardar = true;
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::COMPROBANDO]);
    assert!(b.ve(MARCA_LINEA).is_empty() && b.habilitados().is_empty());
    b.lista(guardar::ELEGIR);
    assert_eq!(b.ve(MARCA_LINEA).len(), BLOQUES);
    assert_eq!(b.habilitados(), (0..BLOQUES).collect::<Vec<_>>());
    assert_eq!((b.nombres(), b.porcentaje()), (vec![], None));

    // START no hace nada (como en el original); la X guarda.
    assert!(b.pulsar(Boton::Start).is_empty());
    assert_eq!(b.pulsar(Boton::Cruz), [ACEPTAR]);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::GUARDANDO]);
    assert!(b.ve(MARCA_LINEA).is_empty() && b.habilitados().is_empty());
    // Mientras guarda, el triángulo no sale.
    b.quieto(20);
    assert!(b.pulsar(Boton::Triangulo).is_empty());
    assert!(b.escrituras.is_empty() && b.s.sin_guardar);
    b.hasta(guardar::GUARDADA);
    assert_eq!(b.sonidos, [ACEPTAR]);
    assert_eq!(b.escrituras, [0]);
    assert!(!b.s.sin_guardar);
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["JIMMY"]);
    assert_eq!(b.porcentaje(), Some(0));

    // En la lista sí sale.
    assert_eq!(b.pulsar(Boton::Triangulo), [ATRAS]);
    b.quieto(40);
    assert_eq!(b.s.nombre(), "m_war");
}

/// El triángulo no hace nada mientras escribe, borra o lee (`SaveMenu_OnInput`, save_menu.c:760; `LoadMenu_OnInput`,
/// load_menu.c:612). Acabada la espera, cada paso dura un fotograma: se pulsa en uno de cada dos, en los pares y en
/// los impares.
#[test]
fn el_triangulo_mientras_trabaja() {
    let antes = [datos(b"MANON", 3)];
    for impar in [false, true] {
        for (pantalla, linea, elegir, trabajando, hecha) in [
            // Escribir en una línea libre; borrar y escribir, al sustituir; y leer.
            (
                "m_save",
                1,
                guardar::ELEGIR,
                guardar::GUARDANDO,
                guardar::GUARDADA,
            ),
            (
                "m_save",
                0,
                guardar::ELEGIR,
                guardar::GUARDANDO,
                guardar::GUARDADA,
            ),
            (
                "m_load",
                0,
                cargar::ELEGIR,
                cargar::CARGANDO,
                cargar::CARGADA,
            ),
        ] {
            let Some(mut b) = banco(pantalla, &antes) else {
                return;
            };
            b.lista(elegir);
            if linea == 1 {
                b.pulsar(Boton::Abajo);
            }
            b.pulsar(Boton::Cruz);
            if pantalla == "m_save" && linea == 0 {
                b.pulsar(Boton::Arriba);
                b.pulsar(Boton::Cruz);
            }
            assert_eq!(b.ve(MARCA_MENSAJE), [trabajando]);
            b.sonidos.clear();
            if impar {
                b.paso(None);
            }
            for _ in 0..100 {
                b.paso(Some(Boton::Triangulo));
                b.paso(None);
                if b.ve(MARCA_MENSAJE) != [trabajando] {
                    break;
                }
            }
            let caso = (pantalla, linea, impar);
            assert_eq!(b.ve(MARCA_MENSAJE), [hecha], "{caso:?}");
            assert_eq!(b.sonidos, [ACEPTAR], "{caso:?}");
            assert_eq!(b.escrituras.len() + b.lecturas.len(), 1, "{caso:?}");
        }
    }
}

/// Al entrar en las dos pantallas se pide el icono, una vez y en la imagen que se ve con el porcentaje.
#[test]
fn se_pide_el_icono() {
    for (pantalla, elegir) in [("m_save", guardar::ELEGIR), ("m_load", cargar::ELEGIR)] {
        let Some(mut b) = banco(pantalla, &[datos(b"MANON", 3)]) else {
            return;
        };
        b.lista(elegir);
        let f = &b.s.menus.pantallas[b.s.actual].fondo;
        let hueco = f.as_ref().unwrap().opciones.iter();
        let vistos: Vec<&str> = hueco
            .filter(|o| o.w == MARCA_ICONO && !o.oculta)
            .map(|o| o.nombre.as_str())
            .collect();
        assert_eq!(vistos.len(), 1, "{pantalla}");
        assert_eq!(b.iconos, vistos, "{pantalla}");
    }
}

/// Moverse por las quince líneas, con el porcentaje de cada una; guardar en cualquiera libre usa el primer bloque sin
/// partida y no toca las demás.
#[test]
fn moverse_y_guardar_en_una_linea_libre() {
    let antes = [datos(b"MANON", 3), datos(b"PATTERSON", 13)];
    let Some(mut b) = banco("m_save", &antes) else {
        return;
    };
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON", "PATTERSON"]);
    assert_eq!((b.cursor(), b.porcentaje()), (0, Some(12)));
    assert_eq!(b.pulsar(Boton::Abajo), [MOVER]);
    assert_eq!((b.cursor(), b.porcentaje()), (1, Some(54)));
    b.pulsar(Boton::Abajo);
    assert_eq!((b.cursor(), b.porcentaje()), (2, None));
    // Da la vuelta por los dos lados, sin pasar por el sí y el no.
    for _ in 0..3 {
        b.pulsar(Boton::Arriba);
    }
    assert_eq!(b.cursor(), BLOQUES - 1);
    b.pulsar(Boton::Abajo);
    assert_eq!(b.cursor(), 0);
    b.pulsar(Boton::Arriba);
    b.pulsar(Boton::Cruz);
    b.hasta(guardar::GUARDADA);
    assert_eq!(b.escrituras, [2]);
    assert_eq!(b.bloques[..2], antes);
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON", "PATTERSON", "JIMMY"]);
}

/// Sustituir una partida: la pregunta sola, con el «no» marcado; «no» vuelve a la lista sin tocar nada y «sí» escribe en
/// el mismo bloque.
#[test]
fn sustituir_si_y_no() {
    let antes = [
        datos(b"MANON", 3),
        datos(b"PATTERSON", 13),
        datos(b"DICK", 1),
    ];
    let Some(mut b) = banco("m_save", &antes) else {
        return;
    };
    b.lista(guardar::ELEGIR);
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Cruz);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::SUSTITUIR]);
    assert!(b.ve(MARCA_LINEA).is_empty());
    assert_eq!((b.nombres(), b.porcentaje()), (vec![], None));
    assert_eq!((b.habilitados(), b.cursor()), (vec![SI_O_NO], SI_O_NO));
    let marcada = |b: &Banco| {
        let e = &b.s.menus.pantallas[b.s.actual].elementos[SI_O_NO];
        (e.opcion, e.opciones.len())
    };
    assert_eq!(marcada(&b), (1, 2));
    // No.
    b.pulsar(Boton::Cruz);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::COMPROBANDO]);
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON", "PATTERSON", "DICK"]);
    assert!(b.escrituras.is_empty());

    // Sí.
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Cruz);
    assert_eq!(marcada(&b), (1, 2));
    assert_eq!(b.pulsar(Boton::Abajo), [MOVER]);
    assert_eq!(marcada(&b), (0, 2));
    b.pulsar(Boton::Arriba);
    assert_eq!(marcada(&b), (1, 2));
    b.pulsar(Boton::Arriba);
    b.pulsar(Boton::Cruz);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::GUARDANDO]);
    assert!(b.habilitados().is_empty());
    b.hasta(guardar::GUARDADA);
    assert_eq!(b.escrituras, [1]);
    assert_eq!(leida(&b.bloques[1]).nombre_texto(), "JIMMY");
    assert_eq!((&b.bloques[0], &b.bloques[2]), (&antes[0], &antes[2]));
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON", "JIMMY", "DICK"]);
}

/// Un fallo al escribir: su mensaje, la partida sigue sin guardar y la que se iba a sustituir no se pierde.
#[test]
fn un_fallo_al_escribir() {
    let antes = [datos(b"MANON", 3)];
    let Some(mut b) = banco("m_save", &antes) else {
        return;
    };
    b.s.sin_guardar = true;
    b.falla = true;
    b.lista(guardar::ELEGIR);
    b.pulsar(Boton::Cruz);
    b.pulsar(Boton::Arriba);
    b.pulsar(Boton::Cruz);
    b.hasta(guardar::FALLO);
    assert_eq!(b.sonidos, [ATRAS]);
    assert!(b.s.sin_guardar);
    assert_eq!(b.bloques[0], antes[0]);
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON"]);
}

/// Con las quince líneas ocupadas, todas piden sustituir.
#[test]
fn la_tarjeta_llena() {
    let antes = vec![datos(b"MANON", 24); BLOQUES];
    let Some(mut b) = banco("m_save", &antes) else {
        return;
    };
    b.lista(guardar::ELEGIR);
    assert_eq!(b.nombres().len(), BLOQUES);
    // Como mucho, 99 (`Save_MakeTitle`).
    b.pulsar(Boton::Arriba);
    assert_eq!((b.cursor(), b.porcentaje()), (BLOQUES - 1, Some(99)));
    b.pulsar(Boton::Cruz);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::SUSTITUIR]);
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Cruz);
    b.hasta(guardar::GUARDADA);
    assert_eq!(b.escrituras, [BLOQUES - 1]);
}

/// Guardar tras una misión vuelve sola al fin de misión.
#[test]
fn tras_una_mision_vuelve_sola() {
    let Some(mut b) = banco("m_postmis", &[]) else {
        return;
    };
    b.quieto(40);
    let i = b.s.actual;
    b.s.menus.pantallas[i].cursor = 0;
    b.pulsar(Boton::Cruz);
    b.quieto(40);
    assert_eq!(b.s.nombre(), "m_save");
    b.lista(guardar::ELEGIR);
    b.pulsar(Boton::Cruz);
    b.hasta(guardar::GUARDADA);
    b.quieto(120);
    assert_eq!(b.s.nombre(), "m_postmis");
    assert_eq!(b.escrituras, [0]);
}

/// Cargar una de varias: la elegida, con sus mensajes, y al título.
#[test]
fn cargar_una_de_varias() {
    let antes = [
        datos(b"MANON", 3),
        datos(b"PATTERSON", 13),
        datos(b"DICK", 1),
    ];
    let Some(mut b) = banco("m_load", &antes) else {
        return;
    };
    b.s.sin_guardar = true;
    assert_eq!(b.ve(MARCA_MENSAJE), [cargar::COMPROBANDO]);
    b.lista(cargar::ELEGIR);
    assert_eq!(b.nombres(), ["MANON", "PATTERSON", "DICK"]);
    // Una línea vacía: suena que no y todo sigue igual.
    b.pulsar(Boton::Arriba);
    assert_eq!(b.pulsar(Boton::Cruz), [NO]);
    b.quieto(80);
    assert_eq!(b.ve(MARCA_MENSAJE), [cargar::ELEGIR]);
    assert!(b.lecturas.is_empty());
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Abajo);
    assert_eq!(b.porcentaje(), Some(54));
    assert_eq!(b.pulsar(Boton::Cruz), [ACEPTAR]);
    assert_eq!(b.ve(MARCA_MENSAJE), [cargar::CARGANDO]);
    b.quieto(20);
    assert!(b.pulsar(Boton::Triangulo).is_empty());
    b.hasta(cargar::CARGADA);
    assert_eq!(b.lecturas, [1]);
    assert_eq!(b.s.progreso, leida(&antes[1]));
    assert!(b.s.con_nombre && !b.s.sin_guardar);
    b.quieto(120);
    assert_eq!(b.s.nombre(), "m_title");
    assert_eq!(b.bloques[..3], antes);
}

/// Los archivos dañados no tapan los demás: el que conserva el título sale con él y da el mensaje de error al cargarlo;
/// el que no, como ocupado, y no se carga. Guardar encima lo pregunta.
#[test]
fn las_partidas_danadas() {
    let Bloque::Datos(cortada) = datos(b"PATTERSON", 13) else {
        unreachable!()
    };
    let antes = [
        Bloque::Datos(b"nada que ver".to_vec()),
        Bloque::Datos(cortada[..60].to_vec()),
        datos(b"DICK", 1),
        Bloque::Ilegible,
    ];
    let Some(mut b) = banco("m_load", &antes) else {
        return;
    };
    b.lista(cargar::ELEGIR);
    assert_eq!(b.nombres(), ["BLOCKUSED", "PATTERSON", "DICK", "BLOCKUSED"]);
    assert_eq!(b.porcentaje(), None);
    assert_eq!(b.pulsar(Boton::Cruz), [NO]);
    b.pulsar(Boton::Abajo);
    assert_eq!(b.porcentaje(), Some(54));
    b.pulsar(Boton::Cruz);
    let progreso = b.s.progreso.clone();
    b.hasta(cargar::FALLO);
    assert_eq!(b.sonidos, [ATRAS]);
    assert_eq!(b.s.progreso, progreso);
    b.lista(cargar::ELEGIR);
    assert_eq!(b.nombres().len(), 4);
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Abajo);
    b.pulsar(Boton::Cruz);
    b.hasta(cargar::CARGADA);
    assert_eq!(b.s.progreso.nombre_texto(), "DICK");

    let mut b = banco("m_save", &antes).unwrap();
    b.lista(guardar::ELEGIR);
    b.pulsar(Boton::Cruz);
    assert_eq!(b.ve(MARCA_MENSAJE), [guardar::SUSTITUIR]);
    assert!(b.escrituras.is_empty());
}

/// La partida que ya había (el archivo `partida`, de cualquier versión) sale en la primera línea, no se toca al guardar
/// en otra y se carga entera.
#[test]
fn la_partida_de_antes() {
    let mut p = partida(b"noname", 5);
    p.medallas = 0x205;
    p.mision = 1;
    p.nivel = 1;
    p.nivel_de[1] = 1;
    // La 3 no llevaba título ni firma final; la 2, además, sin las opciones del mando; la 1, con el nombre como texto.
    let cuerpo = postcard::to_allocvec(&p).unwrap();
    let mandos = postcard::to_allocvec(&([MandoJugador::default(); 2], 0u8)).unwrap();
    let sin_mandos = &cuerpo[..cuerpo.len() - mandos.len()];
    let de = |v: u32, c: &[u8]| {
        let mut d = b"OPMOH".to_vec();
        d.extend(v.to_le_bytes());
        d.extend(c);
        d
    };
    let mut texto = vec![6];
    texto.extend(b"noname");
    texto.extend(&sin_mandos[11..]);
    for (v, d) in [
        (1, de(1, &texto)),
        (2, de(2, sin_mandos)),
        (3, de(3, &cuerpo)),
        (4, p.guardar()),
    ] {
        let antes = Bloque::Datos(d);
        let Some(mut b) = banco("m_save", std::slice::from_ref(&antes)) else {
            return;
        };
        b.lista(guardar::ELEGIR);
        assert_eq!(b.nombres(), ["NONAME"], "versión {v}");
        assert_eq!(b.porcentaje(), Some(20), "versión {v}");
        b.pulsar(Boton::Abajo);
        b.pulsar(Boton::Cruz);
        b.hasta(guardar::GUARDADA);
        assert_eq!(b.escrituras, [1]);
        assert_eq!(b.bloques[0], antes, "versión {v}");
        let bloques = b.bloques;
        let mut b = banco("m_load", &bloques).unwrap();
        b.lista(cargar::ELEGIR);
        assert_eq!(b.nombres(), ["NONAME", "JIMMY"]);
        b.pulsar(Boton::Cruz);
        b.hasta(cargar::CARGADA);
        assert_eq!(b.s.progreso, p, "versión {v}");
    }
}

/// Las imágenes que `AudioMenu_Create` (audio_menu.c:61-67) y `VideoMenu_Create` (video_menu.c:54-64) dejan ocultas en
/// el fondo desde que se crean las pantallas, antes de entrar.
#[test]
fn las_imagenes_ocultas_al_crear() {
    let Some(m) = menus() else {
        return;
    };
    let s = Shell::new(m.clone());
    let fondo = |n: &str| {
        let p = &s.menus.pantallas[s.menus.buscar(n).unwrap()];
        &p.fondo.as_ref().unwrap().opciones
    };
    let audio = fondo("m_audio");
    let ocultas: Vec<usize> = (0..audio.len()).filter(|&k| audio[k].oculta).collect();
    assert_eq!(ocultas, [3, 4]);
    let video = fondo("m_video");
    assert!(video.iter().any(|o| o.oculta));
    assert!(video.iter().all(|o| o.oculta == (0..4).contains(&o.w)));
}
