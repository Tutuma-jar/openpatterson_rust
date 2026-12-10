//! El cliente de una partida en red: saluda, manda un comando por paso y dice qué pasos aplicar. No
//! tiene red ni reloj ni mundo: quien lo usa le pasa lo que llega de la conexión, envía lo que sale de
//! [`Cliente::salida`] y da los pasos de [`Cliente::pasos`] en su simulación.

use std::collections::VecDeque;

use sim::{Comando, Grabacion};

use crate::protocolo::{
    AlCliente, AlServidor, PASOS_POR_HUELLA, PROTOCOLO, codificar, decodificar,
};

/// Pasos recibidos que se dejan esperando como colchón cuando hay retraso que recuperar.
const COLCHON: usize = 2;
/// Con más de estos pasos esperando se dan dos por paso de lógica.
const RETRASO: usize = 3;
/// Con más de estos se recupera de golpe hasta dejar el colchón.
const RETRASO_GRANDE: usize = 30;

/// Lo que ha pasado al recibir un mensaje, para el registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aviso {
    /// Las huellas de dos jugadores no coinciden tras ese paso.
    Desincronia(u32),
}

#[derive(Debug)]
pub struct Cliente {
    /// La plaza, tras la bienvenida.
    jugador: Option<usize>,
    /// La bienvenida, hasta que se recoge.
    bienvenida: Option<(usize, Grabacion)>,
    /// Pasos recibidos sin aplicar, con el último comando propio que ha entrado en cada uno.
    pendientes: VecDeque<(Vec<Comando>, u32)>,
    /// Comandos enviados que aún no han entrado en un paso aplicado.
    enviados: VecDeque<(u32, Comando)>,
    numero: u32,
    salida: Vec<Vec<u8>>,
    avisos: Vec<Aviso>,
}

impl Default for Cliente {
    fn default() -> Self {
        Self::new()
    }
}

impl Cliente {
    /// Un cliente que saluda en cuanto se abre la conexión.
    pub fn new() -> Self {
        Self {
            jugador: None,
            bienvenida: None,
            pendientes: VecDeque::new(),
            enviados: VecDeque::new(),
            numero: 0,
            salida: vec![codificar(&AlServidor::Hola {
                protocolo: PROTOCOLO,
                simulacion: sim::grabacion::VERSION,
            })],
            avisos: Vec::new(),
        }
    }

    /// La plaza, si ya la tiene.
    pub fn jugador(&self) -> Option<usize> {
        self.jugador
    }

    /// Un mensaje del servidor. `Err` si rechaza al jugador o el mensaje no se entiende: la partida en
    /// red se acaba.
    pub fn recibir(&mut self, bytes: &[u8]) -> Result<(), String> {
        match decodificar::<AlCliente>(bytes)? {
            AlCliente::Bienvenida { jugador, grabacion } => {
                if self.jugador.is_some() {
                    return Err("segunda bienvenida".into());
                }
                self.jugador = Some(usize::from(jugador));
                self.bienvenida = Some((usize::from(jugador), grabacion));
            }
            AlCliente::Paso {
                comandos,
                confirmado,
            } => {
                if self.jugador.is_none() {
                    return Err("paso antes de la bienvenida".into());
                }
                self.pendientes.push_back((comandos, confirmado));
            }
            AlCliente::Desincronia { paso } => self.avisos.push(Aviso::Desincronia(paso)),
            AlCliente::Rechazo { motivo } => return Err(format!("rechazado: {motivo}")),
        }
        Ok(())
    }

    /// La plaza y la partida hasta ahora, una vez, cuando llega.
    pub fn bienvenida(&mut self) -> Option<(usize, Grabacion)> {
        self.bienvenida.take()
    }

    /// El comando local de este paso. Antes de tener plaza no se manda.
    pub fn comando(&mut self, comando: Comando) {
        if self.jugador.is_none() {
            return;
        }
        self.numero += 1;
        self.enviados.push_back((self.numero, comando));
        self.salida.push(codificar(&AlServidor::Comando {
            numero: self.numero,
            comando,
        }));
    }

    /// Los pasos que toca dar ahora: ninguno si no ha llegado ninguno, uno normalmente, dos si se van
    /// acumulando y casi todos de golpe si hay mucho retraso (tras una pausa de la red o de la
    /// ventana).
    pub fn pasos(&mut self) -> Vec<Vec<Comando>> {
        let n = self.pendientes.len();
        let dar = match n {
            0 => 0,
            _ if n > RETRASO_GRANDE => n - COLCHON,
            _ if n > RETRASO => 2,
            _ => 1,
        };
        let pasos: Vec<_> = self.pendientes.drain(..dar).collect();
        if let Some(&(_, confirmado)) = pasos.last() {
            while self.enviados.front().is_some_and(|&(k, _)| k <= confirmado) {
                self.enviados.pop_front();
            }
        }
        pasos.into_iter().map(|(c, _)| c).collect()
    }

    /// Pasos recibidos sin dar.
    pub fn esperando(&self) -> usize {
        self.pendientes.len()
    }

    /// El mundo ha llegado al paso `paso` con la huella `huella`: se manda cada
    /// [`PASOS_POR_HUELLA`] pasos.
    pub fn huella(&mut self, paso: u32, huella: u64) {
        if self.jugador.is_some() && paso % PASOS_POR_HUELLA == 0 {
            self.salida
                .push(codificar(&AlServidor::Huella { paso, huella }));
        }
    }

    /// Los giros del ratón (guiñada, cabeceo) de los comandos propios que aún no han entrado en el
    /// mundo: la cámara se adelanta con ellos para que mirar no tenga el retraso de la red.
    pub fn prediccion(&self) -> (i32, i32) {
        self.enviados.iter().fold((0, 0), |(g, p), (_, c)| {
            (g.wrapping_add(c.guinada), p.saturating_add(c.cabeceo))
        })
    }

    /// Lo que hay que enviar al servidor, en orden.
    pub fn salida(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.salida)
    }

    /// Lo que ha pasado desde la última vez.
    pub fn avisos(&mut self) -> Vec<Aviso> {
        std::mem::take(&mut self.avisos)
    }
}
