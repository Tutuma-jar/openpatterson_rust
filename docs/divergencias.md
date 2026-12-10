# Divergencias conscientes respecto al original

Lo que se hace distinto a propósito: qué cambia, por qué y, si aplica, cómo volver a lo del original.
Las funciones y direcciones son las del decomp (`moh99_decomp`).

## Imagen

- **Profundidad por píxel en vez de tablas de ordenación.** El original ordena los polígonos con
  tablas de ordenación (OT) por la profundidad media de cada uno, y los modelos con su propia tabla
  desde `zMin` (`RenderObj_DrawSkinMesh`). Aquí hay un búfer de profundidad (`Depth32Float`, Z
  invertida), así que no se ven los cruces mal ordenados del original. Lo semitransparente se dibuja
  después de lo opaco y sin escribir profundidad.
- **Texturas con la perspectiva corregida y vértices con subpíxel.** La GPU de la PS1 interpola las
  UV en pantalla (afín) y redondea los vértices a píxeles enteros: las texturas se deforman y la
  geometría tiembla. Aquí la interpolación es la de la GPU moderna. El téxel sí se elige como en la
  PS1: UV enteras, limitadas a la caja de la cara y decodificadas de la VRAM con su página y su
  paleta.
- **Sin tramado (dithering).** El color sale con los 5 bits por canal de la PS1, sin la trama que la
  GPU aplica a las caras con Gouraud.
- **Recorte por el plano cercano.** El original descarta el triángulo entero si un vértice queda
  detrás de la cámara (en los modelos, `vz < 0`); aquí se recorta en el plano cercano.
- **Pantalla ancha.** El campo de visión vertical es el del original (240 líneas con la proyección
  0x190); a más de 4:3 se ve más a los lados.
- **El HUD, en el 4:3 central.** El HUD del original es una pantalla de 512 × 240
  (`Panel_Create(0, 0, 0x200, 0xF0, …)`) que la tele muestra a 4:3. Aquí ese 4:3 se ajusta a la
  ventana (todo el alto; todo el ancho si es más estrecha) y se centra (`render::HudViewport`): en
  pantalla ancha el mundo llega a los bordes pero las esquinas del HUD se quedan donde caerían en una
  tele 4:3, con la mira en el centro y sin estirar nada. Llevarlas a los bordes sería cambiar el
  origen de las primitivas de cada esquina, no el pase 2D.

- **El arma en primera persona** se dibuja con el mundo, con x e y escaladas en el espacio de la vista a
  la proyección de las manos (0x85 en vez de 0x190, lo mismo que proyectarla aparte), pero sin borrar la
  profundidad: una pared más cerca que el cañón lo tapa. Sin fogonazo ni semitransparencia al apuntar.
- **La aguja del HUD** se coloca suponiendo el centro de la pantalla en (256, 120), el desplazamiento
  del GTE que no se ve en `HitIndicator_SetQuad`.

## Mundo

- **Se dibuja el nivel entero.** El original carga y dibuja los compartimentos (TSP) según dónde está
  el jugador y recorta con las máscaras de cada nodo (`mask0`/`mask1`). Aquí se cargan todos los
  compartimentos del nivel y se dibujan todos: hoy sobra potencia y así se recorre el nivel con la
  cámara libre sin huecos. Tampoco se recorta por distancia: la niebla lleva al color del fondo como
  en el original, pero lo que queda más allá se sigue dibujando.

## Cielo

- **Color de las estrellas.** `Stars_Init` lo lee de más allá del final de su tabla (casi siempre son
  las propias coordenadas de las estrellas); aquí es un blanco azulado de brillo al azar.
- **Degradado sin bandas por debajo.** Con el cabeceo al máximo quedan 7 bandas y la de arriba del
  todo no se calcula: el original repite la del fotograma anterior; aquí, el último color.

## Poses

- **`rsin`, `ratan2` y `SquareRoot12`** (libgte) salen en el original de tablas; aquí se calculan en
  coma flotante con las mismas unidades y se redondean. La interpolación de las poses puede diferir
  en una unidad (4.12) de la original.
- **Articulaciones fuera de la pose.** `Skin_TransformBones` deja pasar la articulación igual al
  número de articulaciones (lee un cuaternión de más) y el grupo de vértices igual al número de
  grupos. Aquí las dos cortan ese hueso como las mayores.

## Simulación

- **Dos generadores aleatorios.** El original tiene uno solo, el `rand` de PSY-Q, y lo usan a la vez
  la lógica, el dibujo (`Sky_DrawStars`, `Stars_Init`) y el sonido, así que lo que se dibuja cambia la
  partida. Aquí la simulación lleva el suyo en el estado y lo cosmético usa otro, con la misma
  fórmula.
- **Semilla de la grabación.** El original siembra una vez con `srand(g_TitleCount)` en `Shell_Init`,
  un número que depende de lo pulsado en los menús, y el estado sigue corriendo entre niveles. Aquí
  cada partida empieza con la semilla de su arranque (`--semilla`, 1 por defecto) y la grabación la
  guarda.
- **Nada depende del tiempo de CPU.** El original hace en el tiempo libre de cada fotograma
  (`Frame_IdleWork`) el trabajo que le da tiempo: mensajes, cola de entidades, carga de
  compartimentos; y `MSG_TICK` de los guiones cuenta interrupciones de VSync (`g_VSyncTicks`). Aquí
  todo eso irá por paso de lógica y en cantidad fija.
- **Comandos de acción, no de botón.** Cada jugador manda acciones (`CTL_*`), ejes y giros por paso,
  no el estado del mando; la traducción del mando o del teclado (`CtlLoadScheme`) queda fuera de la
  simulación. El ratón gira por ángulos, sin la curva ni la zona muerta de un stick.

## Jugador y colisiones

- **El suelo con varias zonas** (research BY1). `World_FloorAt` compara la `y` del punto en 16.16 con
  alturas enteras, así que donde se solapan zonas gana el suelo más alto por encima del origen, o la
  última zona. Aquí se compara en unidades, que es lo que buscaba: el suelo más cercano por debajo.
- **Cámara sin retraso.** En el original la cámara sigue al jugador con un paso de lógica de retraso;
  aquí va en su ojo en el mismo paso y se interpola entre pasos para que vaya suave a más de 30
  fotogramas por segundo.
- **Ejes analógicos lineales.** Un stick a medias da una velocidad proporcional, sin la curva ni la
  zona muerta del mando del original (eso es de la traducción del mando, fuera de la simulación). Con
  el eje al máximo, la rampa de `CtlDigitalUpdate` es la del original.
- **El vaivén del ojo agachado** mira si el jugador giró en el paso anterior, en vez de la velocidad de
  giro (`spin.y`) del cuerpo, que aquí no existe.
- **Escaleras de mano sin el sistema de volúmenes.** El original crea el objeto de la escalera cuando
  el jugador entra en la celda de su entidad (`Entity_OnPlayerEnter`) y lo borra al entrar en otra
  (`PendingEntity_Set`). Aquí la escalera se elige al entrar en su cilindro, con las mismas medidas.
- **Los objetos fijos están siempre.** El original crea los objetos al verlos y los borra al cabo de
  unos fotogramas fuera de la vista (`OBJ_DELETE_OFFSCREEN`); aquí sus cajas de choque existen desde
  el principio. Un `TYPE_PROP` a menos de 55 del suelo se pone en él desde el principio (el original
  lo hace en la entidad, así que vale desde que se vuelve a crear).
- **Entre jugadores se apartan.** El original no tiene choque entre jugadores (en pantalla partida,
  `Player_OnTouch` con el otro jugador no hace nada). Aquí se apartan como el jugador se aparta de un
  soldado: lo que se meten, 65 como mucho, en el paso siguiente.
- **`VectorNormalSS`** (libgte) sale en el original de una tabla; aquí, de la raíz entera. El empuje
  entre jugadores puede diferir en una unidad.
- **Modo vuelo.** Un modo de desarrollo que no está en el original (V): sin gravedad ni choques, a 24
  unidades por paso (×4 con Mayús).

## Combate

- **Las balas salen del ojo.** `Player_UpdateAim` hace salir el proyectil del cañón cuando la mira
  queda lejos y del ojo cuando queda cerca; aquí sale siempre del ojo hacia la mira, sin el punto de
  mira contra las esferas de los objetos. El recorrido hasta la mira no choca con el escenario
  (`noCollide`), como en el original.
- **La granada**, con física simplificada: cae, rebota en el triángulo que toca perdiendo un tercio y
  rueda frenando por el suelo, sin el reparto de `Obj_Move` entre paredes y suelo. Estalla a los 90
  pasos (`Player_ThrowGrenade`) o si toca a alguien.
- **La explosión** hace daño 25 pasos (su fuego) y se ve 90; en el original los dos dependen de sus
  partículas.
- **Un golpe por blanco**: la bala da al blanco más cercano en su recorrido y a la primera pieza que
  toca; la explosión, a la primera pieza de cada blanco por paso.
- **`ratan2`** (libgte) sale en el original de una tabla de arcotangentes; aquí se busca en la del
  seno. Puede diferir en una unidad.
- **Lo que sueltan los enemigos** cae siempre a sus pies (el original deja las armas donde estaba la
  pieza que se suelta) y no se borra al quedar fuera de la vista (`OBJ_DELETE_OFFSCREEN`, 150 pasos).
- **Los centros de las piezas de golpe** de los enemigos se calculan al cargar, con las poses del disco,
  para cada fotograma de cada animación; el desplazamiento de la pieza se gira con `Quat_ToMatrix`.

## Red

El original no tiene juego en red: dos jugadores en pantalla partida en la misma consola. Todo esto es
nuevo y es un prototipo (fase 5); el multijugador completo es de la fase 9.

- **Lockstep con un servidor que ordena los comandos.** Cada equipo simula la partida entera con los
  comandos que reparte el servidor, que no simula. La propia entrada se ve con el retraso de un viaje
  de ida y vuelta más un paso de colchón (unos 70 ms en una red local), salvo los giros del ratón: la
  cámara se adelanta con los que aún no han entrado en el mundo. No hay predicción del movimiento ni
  rollback.
- **Si un jugador no manda su comando a tiempo**, el servidor repite lo que mantenía, sin los giros del
  ratón; si manda de más, se juntan (más de 4 en cola). Una pulsación corta no se pierde.
- **Los demás jugadores se ven con el modelo del primer enemigo del nivel**, en su primera pose y sin
  animar. El juego no tiene modelo del protagonista, que nunca se ve.
- **Fuego entre jugadores con los valores de un jugador.** Solo LEVEL2P (pantalla partida) deja que los
  jugadores se disparen; aquí se usa la vida, las armas y el daño de LEVEL, las piezas de golpe del
  modelo del arma que llevan y la regla de que los propios proyectiles no dañan a quien los dispara
  (sus explosiones, sí). Quien muere reaparece a los 300 pasos en su punto de inicio, con la salud y
  las armas de partida nueva.
- **Quien se va deja su cuerpo quieto** donde estaba; quien entra después ocupa la primera plaza libre
  y su cuerpo vuelve al inicio. Las plazas nuevas aparecen en el punto de inicio de su número, o en el
  del jugador 0 si el nivel no lo tiene.
- **La lógica sigue sin dibujar** si dejan de llegar fotogramas (ventana tapada, pestaña oculta), para
  que la partida no espere a nadie. Los navegadores frenan los temporizadores de las pestañas ocultas
  (a 1 por segundo o menos), así que el cliente se retrasa y, al volver, se pone al día de golpe.

## Provisional

Lo que falta mientras no lleguen las fases que lo hacen:

- Al morir, el jugador se queda quieto 300 pasos y reaparece en su inicio (también con un jugador): sin
  la animación de muerte, el fundido ni el menú de volver a empezar.
- Sin la máscara de la mira telescópica (`Player_DrawScope`): con el francotirador apuntado solo cambia
  el zum.
- Los enemigos son solo blancos: no se mueven ni disparan (su IA es de la fase 7). Al morir se quedan
  quietos en su última pose y dejan de chocar con las balas, sin animación de muerte ni casco que
  salta.
- Los recogibles de mensaje (clases 15–19) desaparecen al tocarlos sin mandar su mensaje: no hay
  guiones que lo reciban.
- Sin sonido: los disparos, impactos y explosiones no suenan (llega con el sonido de la fase 7).
- Un `TYPE_SOLID_PROP` choca en su pose inicial: su programa de animación no corre hasta que se
  interpreten los guiones.
- Los personajes reproducen en bucle una animación de pose, la 0 al empezar, sin los programas de
  animación (`AnimDef.cmds`), sin mezcla entre animaciones, sin el movimiento de la raíz
  (`PoseFrame.motion`/`rot`) y sin su equipo (casco, arma).
- Apuntar deja los pies quietos sin asomarse de lado (`aimStrafe`), y sin la mira móvil de los modos de
  apuntar (`PlayerScaleAim`, `Player_UpdateAim`).
- Los programas de animación interpretan lo que usa el arma del jugador; las órdenes de movimiento, IA,
  luces, sonido, mensajes y piezas se saltan por su longitud, sin efecto. Los disparadores de botones
  del mando no saltan (la simulación recibe acciones, no botones).
- Las animaciones de textura de los compartimentos (`TexAnim_Step`) las arrancan los guiones de nivel;
  hasta que se interpreten, las texturas no se animan.
