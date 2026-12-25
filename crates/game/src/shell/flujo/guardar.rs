//! Las pantallas de guardar (`m_save`, `save_menu.c` del decomp) y de cargar (`m_load`, `load_menu.c`): la máquina de
//! pasos de la tarjeta, los mensajes y la lista de quince líneas. Las dos son gemelas en el original y comparten aquí
//! lo que es igual; los números de línea son de `save_menu.c` salvo que se diga otra cosa.
//!
//! Cada orden de la tarjeta la hace la aplicación en el acto ([`Salida::LeerTarjeta`], [`Salida::Guardar`],
//! [`Salida::Cargar`]): el original espera además lo que tarde la tarjeta.

use super::super::control::SFX_NO;
use super::super::dibujo::{self, Lista};
use super::super::progreso::Progreso;
use super::super::tarjeta::{
    BLOQUES, Bloque, DIGITOS, LETRAS, MARCA_DIGITO, MARCA_HECHO, MARCA_ICONO, MARCA_LINEA,
    MARCA_MENSAJE, MARCA_PORCIENTO, PASO_LETRA, Paso, SI_O_NO, Tarjeta, cargar, guardar,
};
use super::{
    ANTERIOR, Boton, DERECHA, IZQUIERDA, Lanzado, Pantalla, Razon, SALIR, SFX_ACEPTAR, SFX_ATRAS,
    SFX_MOVER, SIGUIENTE, Salida, Shell, VOLVER,
};

/// `CMD_SELECT` (shell.h:1657).
const ELEGIR: u8 = VOLVER;

/// Las esperas de la máquina, en fotogramas: tras encontrar la tarjeta (0x1E), con un mensaje a la vista (0x3C) y
/// las cortas (7).
const ESPERA_CABECERAS: i32 = 0x1E;
const ESPERA_MENSAJE: i32 = 0x3C;
const ESPERA_CORTA: i32 = 7;

/// Lo que se habilita con un mensaje (`Save_ShowPrompt`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    /// Nada: el cursor, en el último elemento.
    Solo,
    /// Las líneas de la lista.
    Lista,
    /// La fila de sí y no.
    Pregunta,
}

/// La primera imagen del fondo con esa marca (`FindOptionByTag`: `img->w`).
fn marcada(p: &Pantalla, marca: i32) -> Option<usize> {
    p.fondo.as_ref()?.opciones.iter().position(|o| o.w == marca)
}

impl Shell {
    /// `Save_ShowPrompt` (:472-544) y `Load_ShowPrompt` (load_menu.c:427-490): deshabilita todos los elementos y oculta
    /// los mensajes y las marcas de las líneas; luego, solo lo de `modo` y el mensaje (-1, ninguno).
    fn mensaje_tarjeta(&mut self, mensaje: i32, modo: Modo) {
        let p = self.p();
        for e in &mut p.elementos {
            e.deshabilitado = true;
        }
        let primero = marcada(p, MARCA_MENSAJE);
        if let Some(f) = &mut p.fondo {
            let mut lineas = 0;
            for o in &mut f.opciones {
                if o.w == MARCA_MENSAJE {
                    o.oculta = true;
                } else if o.w == MARCA_LINEA {
                    lineas += 1;
                    o.oculta = modo != Modo::Lista || lineas > BLOQUES;
                }
            }
            if let (Some(k), Ok(n)) = (primero, usize::try_from(mensaje))
                && let Some(o) = f.opciones.get_mut(k + n)
            {
                o.oculta = false;
            }
        }
        match modo {
            // Con el «no», la última opción, marcado.
            Modo::Pregunta => {
                if let Some(e) = p.elementos.get_mut(SI_O_NO) {
                    e.deshabilitado = false;
                    e.opcion = e.opciones.len().saturating_sub(1);
                    p.cursor = SI_O_NO;
                }
            }
            Modo::Lista => {
                for e in p.elementos.iter_mut().take(BLOQUES) {
                    e.deshabilitado = false;
                }
                p.cursor = 0;
            }
            Modo::Solo => p.cursor = p.elementos.len().saturating_sub(1),
        }
        let t = &mut self.tarjeta;
        if modo == Modo::Lista {
            t.lista = true;
        }
        if mensaje >= 0 {
            t.mensaje = mensaje;
        }
    }

    /// `SaveMenu_OnEnter` (:50-118) y `LoadMenu_OnEnter` (load_menu.c:55-107), tras cargar los recursos.
    pub(super) fn tarjeta_entrar(&mut self) {
        // El icono de la partida, en el hueco del fondo (`LoadImage` de la cabecera, :687-694).
        let p = self.p();
        if let Some(k) = marcada(p, MARCA_ICONO)
            && let Some(f) = &p.fondo
        {
            let en = f.opciones[k].nombre.clone();
            self.salidas.push(Salida::IconoPartida(en));
        }
        self.tarjeta = Tarjeta::default();
        // Con el mismo sitio en las dos (`SAVE_CHECKING`, `LOAD_CHECKING`); después, `g_SavePrompt = SAVE_NOTHING`.
        self.mensaje_tarjeta(guardar::COMPROBANDO, Modo::Solo);
        self.tarjeta.mensaje = guardar::NADA;
        let p = self.p();
        let digitos = marcada(p, MARCA_DIGITO);
        if let Some(f) = &mut p.fondo {
            for k in LETRAS.chain(digitos.into_iter().flat_map(|k| k..k + DIGITOS)) {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = true;
                }
            }
        }
    }

    /// `SaveMenu_OnDraw` (:635-703) y `LoadMenu_OnDraw` (load_menu.c:493-561): el porcentaje de la línea elegida, con
    /// las unidades y las decenas de los dígitos del fondo, y su icono. El de un archivo dañado no se ve: el original
    /// sube los ceros de una cabecera sin leer, que son transparentes.
    pub(super) fn tarjeta_dibujar(&mut self) {
        let c = self.cursor();
        let titulo = if self.tarjeta.lista {
            self.tarjeta.lineas.get(c).and_then(|l| l.titulo)
        } else {
            None
        };
        let p = self.p();
        let digitos = marcada(p, MARCA_DIGITO);
        let sueltas = [MARCA_HECHO, MARCA_ICONO, MARCA_PORCIENTO].map(|m| marcada(p, m));
        let Some(f) = &mut p.fondo else { return };
        let mut ver = |k: usize, si: bool| {
            if let Some(o) = f.opciones.get_mut(k) {
                o.oculta = !si;
            }
        };
        if let Some(k) = digitos {
            for i in k..k + DIGITOS {
                ver(i, false);
            }
            if let Some(t) = titulo {
                let n = usize::from(t.porcentaje);
                ver(k + n % 10, true);
                if n >= 10 {
                    ver(k + 10 + n / 10, true);
                }
            }
        }
        for k in sueltas.into_iter().flatten() {
            ver(k, titulo.is_some());
        }
    }

    /// `Save_DrawList` (:706-757) y `Load_DrawList`: los nombres letra a letra, cada una con su imagen del fondo en la
    /// posición de la línea (la tabla del guion). Lo que no es una letra ni el comodín solo deja su hueco.
    pub(super) fn tarjeta_letras(&mut self, l: &mut Lista) {
        if !self.tarjeta.lista {
            return;
        }
        let i = self.actual;
        let p = &mut self.menus.pantallas[i];
        let Some(f) = &mut p.fondo else { return };
        for (linea, pos) in self.tarjeta.lineas.iter().zip(p.tabla.chunks_exact(2)) {
            let (mut x, y) = (pos[0] as i32, pos[1] as i32);
            for &c in linea.nombre() {
                let k = match c {
                    b'A'..=b'Z' | b'a'..=b'z' => {
                        Some(usize::from(c.to_ascii_uppercase() - b'A') + LETRAS.start)
                    }
                    0xFF => Some(LETRAS.end - 1),
                    _ => None,
                };
                if let Some(img) = k.and_then(|k| f.opciones.get(k)) {
                    let mut img = img.clone();
                    (img.x, img.y, img.oculta) = (x, y, false);
                    l.fija(&mut img);
                }
                x += PASO_LETRA;
            }
        }
    }

    /// `SaveMenu_OnInput` (:760-812) y `LoadMenu_OnInput` (load_menu.c:612-644). START no hace nada.
    pub(super) fn tarjeta_leer(&mut self, guarda: bool) -> u8 {
        use Boton::*;
        let t = &mut self.tarjeta;
        if t.espera_mando > 0 {
            t.espera_mando -= 1;
            return 0;
        }
        let (paso, mensaje) = (t.paso, t.mensaje);
        // Triángulo sale salvo mientras escribe o lee.
        if !matches!(paso, Paso::Pasar | Paso::Borrar) && self.mando.pulsado(Triangulo) {
            self.sonido(SFX_ATRAS);
            return SALIR;
        }
        let pregunta = guarda && mensaje == guardar::SUSTITUIR;
        if !pregunta && paso != Paso::Lista {
            return 0;
        }
        // En la pregunta, arriba y abajo cambian la opción; en la lista, la línea.
        if self.mando.hacia(Arriba) {
            self.sonido(SFX_MOVER);
            return if pregunta { IZQUIERDA } else { ANTERIOR };
        }
        if self.mando.hacia(Abajo) {
            self.sonido(SFX_MOVER);
            return if pregunta { DERECHA } else { SIGUIENTE };
        }
        if self.mando.pulsado(Cruz) {
            // La de cargar suena al atender la orden, según la línea.
            if guarda {
                self.sonido(SFX_ACEPTAR);
            }
            return ELEGIR;
        }
        0
    }

    /// `SaveMenu_OnCommand` (:148-256), con el fundido acabado.
    pub(super) fn guardar_orden(&mut self, orden: u8) {
        if orden == ELEGIR && self.tarjeta.paso == Paso::Lista {
            let c = self.cursor();
            self.tarjeta.elegida = c;
            self.tarjeta.lista = false;
            if c < self.tarjeta.lineas.len() {
                self.tarjeta.paso = Paso::Preguntar;
                self.mensaje_tarjeta(guardar::SUSTITUIR, Modo::Pregunta);
            } else {
                self.tarjeta.a(Paso::Pasar, ESPERA_MENSAJE);
                self.mensaje_tarjeta(guardar::GUARDANDO, Modo::Solo);
            }
            return;
        }
        if orden == ELEGIR && self.tarjeta.mensaje == guardar::SUSTITUIR {
            let e = &self.menus.pantallas[self.actual].elementos[self.cursor()];
            if e.opcion + 1 == e.opciones.len() {
                // No: vuelve a comprobar.
                self.tarjeta.a(Paso::Buscar, ESPERA_CORTA);
                self.mensaje_tarjeta(guardar::COMPROBANDO, Modo::Solo);
            } else {
                self.tarjeta.a(Paso::Borrar, ESPERA_MENSAJE);
                self.mensaje_tarjeta(guardar::GUARDANDO, Modo::Solo);
            }
            return;
        }
        if self.tarjeta.espera_paso > 0 {
            self.tarjeta.espera_paso -= 1;
        } else {
            self.guardar_paso();
        }
        if self.tarjeta_mover(orden) {
            return;
        }
        // Guardada tras una misión, se sale sola a la pantalla de después de la misión.
        if self.guardado && self.guardar_desde_mision && self.tarjeta.espera_paso < ESPERA_CORTA {
            self.fundir_salida();
        }
    }

    /// `LoadMenu_OnCommand` (load_menu.c:138-203), con el fundido acabado.
    pub(super) fn cargar_orden(&mut self, orden: u8) {
        if orden == ELEGIR && self.tarjeta.paso == Paso::Lista {
            let c = self.cursor();
            self.tarjeta.elegida = c;
            // Una línea libre o sin partida (`lineNum < 0`): suena que no.
            if self
                .tarjeta
                .lineas
                .get(c)
                .is_none_or(|l| l.titulo.is_none())
            {
                return self.sonido(SFX_NO);
            }
            self.sonido(SFX_ACEPTAR);
            self.tarjeta.a(Paso::Pasar, ESPERA_MENSAJE);
            self.mensaje_tarjeta(cargar::CARGANDO, Modo::Solo);
            self.tarjeta.lista = false;
            return;
        }
        if self.tarjeta.espera_paso > 0 {
            self.tarjeta.espera_paso -= 1;
        } else {
            if std::mem::take(&mut self.tarjeta.fallo) {
                self.mensaje_tarjeta(cargar::COMPROBANDO, Modo::Solo);
            }
            // Cargada: al título.
            if self.cargada {
                return self.fundir_salida();
            }
            self.cargar_paso();
        }
        self.tarjeta_mover(orden);
    }

    /// Lo común de las órdenes: salir (`true`) o mover el cursor o la opción.
    fn tarjeta_mover(&mut self, orden: u8) -> bool {
        let p = &mut self.menus.pantallas[self.actual];
        match orden {
            SALIR => {
                self.fundir_salida();
                return true;
            }
            ANTERIOR => dibujo::anterior(p),
            SIGUIENTE => dibujo::siguiente(p),
            DERECHA => dibujo::derecha(&mut p.elementos[p.cursor]),
            IZQUIERDA => dibujo::izquierda(&mut p.elementos[p.cursor]),
            _ => {}
        }
        false
    }

    /// `Save_Step` (:289-430). La tarjeta está siempre puesta y con formato: en la lista y en la pregunta no hay nada
    /// que vigilar.
    fn guardar_paso(&mut self) {
        match self.tarjeta.paso {
            Paso::Buscar => self.tarjeta_buscar(),
            Paso::Cabeceras => self.tarjeta_cabeceras(guardar::ELEGIR),
            // Lo demás, según cómo vaya ([`Shell::guardado`]).
            Paso::Pasar => {
                if self.guardar_desde_mision {
                    self.apuntar(true);
                }
                match self.tarjeta.destino() {
                    Some(b) => self.salidas.push(Salida::Guardar(b)),
                    None => self.guardado(false),
                }
            }
            // El original borra aquí la vieja y luego escribe la nueva; aquí la escritura la sustituye de una vez, y si
            // falla no se pierde.
            Paso::Borrar => {
                self.tarjeta.a(Paso::Pasar, ESPERA_CORTA);
                self.mensaje_tarjeta(guardar::GUARDANDO, Modo::Solo);
            }
            Paso::Lista | Paso::Preguntar | Paso::Hecho => {}
        }
    }

    /// `Load_Step` (load_menu.c:236-368).
    fn cargar_paso(&mut self) {
        let t = &self.tarjeta;
        match t.paso {
            Paso::Buscar => self.tarjeta_buscar(),
            Paso::Cabeceras => self.tarjeta_cabeceras(cargar::ELEGIR),
            Paso::Pasar => match t.lineas.get(t.elegida) {
                Some(l) => self.salidas.push(Salida::Cargar(l.bloque)),
                None => self.cargado(None),
            },
            _ => {}
        }
    }

    /// `STEP_DETECT` con la tarjeta puesta: se lee su directorio ([`Shell::tarjeta_leida`]) si no lo estaba ya, como
    /// tras decir que no a sustituir (`Card_Command`, card.c:399-413).
    fn tarjeta_buscar(&mut self) {
        self.tarjeta.a(Paso::Cabeceras, ESPERA_CABECERAS);
        if !self.tarjeta.leida {
            self.salidas.push(Salida::LeerTarjeta);
        }
    }

    /// Lo que hay en los quince bloques, tras [`Salida::LeerTarjeta`].
    pub fn tarjeta_leida(&mut self, bloques: &[Bloque]) {
        self.tarjeta.leer(bloques);
    }

    /// `STEP_HEADERS`: una cabecera por fotograma (`Card_LoadNextHeader`) y, con la última o sin archivos, la lista
    /// (`Save_BuildList`).
    fn tarjeta_cabeceras(&mut self, elegir: i32) {
        let t = &mut self.tarjeta;
        t.cabeceras += 1;
        if t.cabeceras < t.archivos.len() {
            return;
        }
        t.lineas = t.archivos.clone();
        t.paso = Paso::Lista;
        self.mensaje_tarjeta(elegir, Modo::Lista);
    }

    /// El resultado de [`Salida::Guardar`] (`Save_Step`, `STEP_TRANSFER`, :368-398): con la partida escrita ya no queda
    /// nada sin guardar. En los dos casos se enseña el mensaje y se vuelve a la lista.
    pub fn guardado(&mut self, ok: bool) {
        self.tarjeta.leida = false;
        self.tarjeta.a(Paso::Buscar, ESPERA_MENSAJE);
        if ok {
            self.sin_guardar = false;
            self.guardado = true;
            self.sonido(SFX_ACEPTAR);
            self.mensaje_tarjeta(guardar::GUARDADA, Modo::Solo);
        } else {
            self.sonido(SFX_ATRAS);
            self.mensaje_tarjeta(guardar::FALLO, Modo::Solo);
        }
    }

    /// La partida leída tras [`Salida::Cargar`] (`Load_Step`, `STEP_TRANSFER`, load_menu.c:301-351, y `Load_ApplyGame`,
    /// :371-380); `None`, si no se pudo leer o está dañada.
    pub fn cargado(&mut self, p: Option<Progreso>) {
        let Some(p) = p else {
            self.tarjeta.leida = false;
            self.tarjeta.a(Paso::Buscar, ESPERA_MENSAJE);
            self.tarjeta.fallo = true;
            self.mensaje_tarjeta(cargar::FALLO, Modo::Solo);
            return self.sonido(SFX_ATRAS);
        };
        self.progreso = p;
        self.razon = Razon::Hecho;
        self.sin_guardar = false;
        self.lanzado = Lanzado {
            mision: self.progreso.mision,
            nivel: self.progreso.nivel,
        };
        let m = self.progreso.mision;
        self.progreso.nivel_de[m] = self.progreso.nivel;
        self.con_nombre = true;
        self.cargada = true;
        self.salidas.push(Salida::Opciones);
        self.tarjeta.a(Paso::Hecho, ESPERA_MENSAJE);
        self.mensaje_tarjeta(cargar::CARGADA, Modo::Solo);
        self.sonido(SFX_ACEPTAR);
    }
}
