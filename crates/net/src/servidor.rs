//! El servidor de una partida: reparte plazas, reúne un comando por plaza en cada paso y se lo manda a
//! todos. No tiene red ni reloj: quien lo usa le pasa los mensajes de cada conexión, llama a
//! [`Servidor::paso`] al ritmo de la lógica y envía lo que sale de [`Servidor::salida`].

use std::collections::{BTreeMap, VecDeque};

use sim::{Arranque, Comando, Grabacion, accion};

use crate::protocolo::{AlCliente, AlServidor, PROTOCOLO, codificar, decodificar};

/// Identificador de una conexión; lo pone quien lleva las conexiones.
pub type Id = u32;

/// Comandos que esperan como mucho en la cola de un jugador: los que llegan de más se unen al último,
/// para que un equipo que va algo rápido no acumule retraso, salvo si así se perdería una pulsación.
pub const COLA_MAX: usize = 4;

/// Las huellas que se guardan para comparar, en pasos hacia atrás.
const HUELLAS_GUARDADAS: u32 = 3600;

/// Cómo es la partida.
#[derive(Debug, Clone)]
pub struct Config {
    /// Nivel y semilla. `jugadores` son las plazas con las que empieza (al menos 1).
    pub arranque: Arranque,
    /// Plazas como mucho.
    pub jugadores_max: usize,
}

/// Lo que hay que hacer con las conexiones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Salida {
    Mensaje(Id, Vec<u8>),
    /// Cerrarla, después de enviarle lo anterior.
    Cerrar(Id),
}

/// Lo que pasa en la partida, para el registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suceso {
    Entra {
        id: Id,
        jugador: usize,
        paso: u32,
    },
    Sale {
        id: Id,
        jugador: usize,
    },
    Rechazo {
        id: Id,
        motivo: String,
    },
    /// Las huellas de dos jugadores no coinciden tras `paso`.
    Desincronia {
        paso: u32,
        jugadores: [usize; 2],
    },
}

#[derive(Debug, Default)]
struct Conexion {
    /// Su plaza, tras el saludo.
    jugador: Option<usize>,
    cola: VecDeque<(u32, Comando)>,
    /// Lo que mantiene, para los pasos en que no llega su comando.
    ultimo: Comando,
    /// El último comando recibido, tal cual llegó (sin unir).
    recibido: Comando,
    /// El número del último comando suyo que ha entrado en un paso.
    confirmado: u32,
    /// Ocupa la plaza de otro que se fue: su primer paso le hace volver al inicio.
    reaparecer: bool,
}

pub struct Servidor {
    config: Config,
    grabacion: Grabacion,
    conexiones: BTreeMap<Id, Conexion>,
    /// Quién ocupa cada plaza.
    plazas: Vec<Option<Id>>,
    /// Las plazas que alguien ha ocupado alguna vez.
    ocupadas: Vec<bool>,
    /// Por paso, la primera huella recibida y de quién.
    huellas: BTreeMap<u32, (u64, usize)>,
    salida: Vec<Salida>,
    sucesos: Vec<Suceso>,
}

impl Servidor {
    pub fn new(config: Config) -> Self {
        let mut arranque = config.arranque.clone();
        arranque.jugadores = arranque.jugadores.max(1);
        Self {
            plazas: vec![None; usize::from(arranque.jugadores)],
            grabacion: Grabacion::new(arranque),
            ocupadas: Vec::new(),
            config,
            conexiones: BTreeMap::new(),
            huellas: BTreeMap::new(),
            salida: Vec::new(),
            sucesos: Vec::new(),
        }
    }

    /// La partida hasta ahora.
    pub fn grabacion(&self) -> &Grabacion {
        &self.grabacion
    }

    /// Pasos dados.
    pub fn pasos(&self) -> u32 {
        self.grabacion.comandos.len() as u32
    }

    /// Jugadores conectados con plaza.
    pub fn jugando(&self) -> usize {
        self.plazas.iter().filter(|p| p.is_some()).count()
    }

    /// Una conexión nueva; juega cuando salude.
    pub fn conectar(&mut self, id: Id) {
        self.conexiones.insert(id, Conexion::default());
    }

    /// La conexión `id` se ha cerrado: su plaza queda libre y su jugador, quieto.
    pub fn desconectar(&mut self, id: Id) {
        let Some(c) = self.conexiones.remove(&id) else {
            return;
        };
        if let Some(j) = c.jugador {
            self.plazas[j] = None;
            self.sucesos.push(Suceso::Sale { id, jugador: j });
        }
    }

    /// Un mensaje de la conexión `id`.
    pub fn recibir(&mut self, id: Id, bytes: &[u8]) {
        if !self.conexiones.contains_key(&id) {
            return;
        }
        match decodificar::<AlServidor>(bytes) {
            Ok(AlServidor::Hola {
                protocolo,
                simulacion,
            }) => self.saludo(id, protocolo, simulacion),
            Ok(AlServidor::Comando { numero, comando }) => {
                let Some(c) = self.conexiones.get_mut(&id) else {
                    return;
                };
                if c.jugador.is_none() {
                    return;
                }
                // Las acciones que se pulsan en este comando (sueltas en el anterior recibido).
                let nuevas = comando.acciones & !c.recibido.acciones;
                let recibido = std::mem::replace(&mut c.recibido, comando);
                // Lo que verá el mundo `k` pasos antes del último de la cola (`k` = 0, el último).
                let previo = |c: &Conexion, k: usize| {
                    c.cola
                        .len()
                        .checked_sub(k + 1)
                        .map_or(c.ultimo, |i| c.cola[i].1)
                };
                let atras = previo(c, 0).acciones;
                // Unido al último, una acción que se vuelve a pulsar no se vería si el último ya la tiene
                // (se soltó dentro de él) o el de antes la mantiene: entonces va aparte.
                let unible =
                    c.cola.len() >= COLA_MAX && nuevas & (atras | previo(c, 1).acciones) == 0;
                match c.cola.back_mut() {
                    Some((n, ultimo)) if unible => {
                        *n = numero;
                        *ultimo = crate::unir(*ultimo, comando);
                    }
                    _ => {
                        if nuevas & atras != 0 {
                            // El último la tiene de una unión y se soltó antes de este: un paso con
                            // ella suelta, para que la pulsación se vea.
                            let n = c.cola.back().map_or(c.confirmado, |&(n, _)| n);
                            c.cola.push_back((n, crate::repetido(recibido)));
                        }
                        c.cola.push_back((numero, comando));
                    }
                }
            }
            Ok(AlServidor::Huella { paso, huella }) => self.huella(id, paso, huella),
            Err(e) => self.rechazar(id, e),
        }
    }

    fn saludo(&mut self, id: Id, protocolo: u32, simulacion: u32) {
        if self
            .conexiones
            .get(&id)
            .is_some_and(|c| c.jugador.is_some())
        {
            return;
        }
        if protocolo != PROTOCOLO || simulacion != sim::grabacion::VERSION {
            return self.rechazar(
                id,
                format!(
                    "versión distinta: protocolo {protocolo} y simulación {simulacion}, el servidor \
                     tiene {PROTOCOLO} y {}",
                    sim::grabacion::VERSION
                ),
            );
        }
        let libre = self.plazas.iter().position(Option::is_none);
        // Las plazas libres del principio aún no han jugado: solo vuelve al inicio quien hereda el
        // cuerpo de otro.
        let heredada = libre.is_some_and(|j| self.ocupadas.get(j).copied().unwrap_or(false));
        let jugador = match libre {
            Some(j) => j,
            None if self.plazas.len() < self.config.jugadores_max => {
                self.plazas.push(None);
                self.plazas.len() - 1
            }
            None => {
                return self.rechazar(
                    id,
                    format!("partida llena: {} jugadores", self.plazas.len()),
                );
            }
        };
        self.plazas[jugador] = Some(id);
        if self.ocupadas.len() <= jugador {
            self.ocupadas.resize(jugador + 1, false);
        }
        self.ocupadas[jugador] = true;
        if let Some(c) = self.conexiones.get_mut(&id) {
            c.jugador = Some(jugador);
            c.reaparecer = heredada;
        }
        let m = AlCliente::Bienvenida {
            jugador: jugador as u8,
            grabacion: self.grabacion.clone(),
        };
        self.salida.push(Salida::Mensaje(id, codificar(&m)));
        self.sucesos.push(Suceso::Entra {
            id,
            jugador,
            paso: self.pasos(),
        });
    }

    fn rechazar(&mut self, id: Id, motivo: String) {
        let m = AlCliente::Rechazo {
            motivo: motivo.clone(),
        };
        self.salida.push(Salida::Mensaje(id, codificar(&m)));
        self.salida.push(Salida::Cerrar(id));
        self.sucesos.push(Suceso::Rechazo { id, motivo });
        self.desconectar(id);
    }

    fn huella(&mut self, id: Id, paso: u32, huella: u64) {
        let Some(jugador) = self.conexiones.get(&id).and_then(|c| c.jugador) else {
            return;
        };
        if paso > self.pasos() || paso + HUELLAS_GUARDADAS < self.pasos() {
            return;
        }
        match self.huellas.get(&paso) {
            None => {
                self.huellas.insert(paso, (huella, jugador));
            }
            Some(&(h, otro)) if h != huella => {
                self.sucesos.push(Suceso::Desincronia {
                    paso,
                    jugadores: [otro, jugador],
                });
                let m = codificar(&AlCliente::Desincronia { paso });
                for (&id, c) in &self.conexiones {
                    if c.jugador.is_some() {
                        self.salida.push(Salida::Mensaje(id, m.clone()));
                    }
                }
            }
            Some(_) => {}
        }
    }

    /// Un paso de la partida, si hay alguien jugando: el comando de cada plaza (el que toca de su cola,
    /// o lo que mantiene si no ha llegado; el vacío en las libres) a la grabación y a todos.
    pub fn paso(&mut self) {
        if self.jugando() == 0 {
            return;
        }
        let comandos: Vec<Comando> = self
            .plazas
            .iter()
            .map(|p| {
                let Some(c) = p.and_then(|id| self.conexiones.get_mut(&id)) else {
                    return Comando::default();
                };
                let mut comando = match c.cola.pop_front() {
                    Some((n, comando)) => {
                        c.confirmado = n;
                        c.ultimo = crate::repetido(comando);
                        comando
                    }
                    None => c.ultimo,
                };
                if std::mem::take(&mut c.reaparecer) {
                    comando.acciones |= accion::REINICIAR;
                }
                comando
            })
            .collect();
        for (&id, c) in &self.conexiones {
            if c.jugador.is_some() {
                let m = AlCliente::Paso {
                    comandos: comandos.clone(),
                    confirmado: c.confirmado,
                };
                self.salida.push(Salida::Mensaje(id, codificar(&m)));
            }
        }
        self.grabacion.comandos.push(comandos);
        let viejo = self.pasos().saturating_sub(HUELLAS_GUARDADAS);
        self.huellas = self.huellas.split_off(&viejo);
    }

    /// Lo que hay que enviar o cerrar, en orden.
    pub fn salida(&mut self) -> Vec<Salida> {
        std::mem::take(&mut self.salida)
    }

    /// Lo que ha pasado desde la última vez.
    pub fn sucesos(&mut self) -> Vec<Suceso> {
        std::mem::take(&mut self.sucesos)
    }
}
