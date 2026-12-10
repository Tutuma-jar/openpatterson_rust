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

## Provisional (visor de la fase 2)

No son divergencias del juego, sino del visor mientras no hay simulación:

- Los personajes reproducen en bucle una animación de pose, la 0 al empezar, sin los programas de
  animación (`AnimDef.cmds`), sin mezcla entre animaciones, sin el movimiento de la raíz
  (`PoseFrame.motion`/`rot`) y sin su equipo (casco, arma).
- Las animaciones de textura de los compartimentos (`TexAnim_Step`) las arrancan los guiones de nivel;
  hasta que se interpreten, las texturas no se animan.
- La cámara se interpola entre pasos de lógica para que vaya suave a más de 30 fotogramas por segundo.
