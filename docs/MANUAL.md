# HIPSO · Manual de uso

**HIPSO: procesamiento y edición de nubes de puntos.**
Autor: Julio M. Sevilla · julio@jsevilla.es · https://es.linkedin.com/in/juliomsevilla

---

## 1. Qué es HIPSO

HIPSO es un programa para abrir nubes de puntos LiDAR (LAS y LAZ entre otros), clasificarlas y editarlas, generar modelos del terreno y de alturas de la vegetación, calcular métricas e inventarios de la vegetación, medir troncos y estimar el volumen de los individuos en nubes de escáner terrestre y trabajar, además, con las imágenes y los datos vectoriales propios de un sistema de información geográfica.

Su diseño responde a tres premisas, y las tres se deducen de un mismo problema: una nube LiDAR de un territorio tiene cientos de millones de puntos. La primera premisa es la rapidez, que no se declara, se mide, y por eso este manual da el tiempo de cada herramienta allí donde se ha medido. La segunda es la eficiencia con nubes enormes: los procesos leen la nube como un flujo, de modo que la memoria depende del área y del tamaño de celda, no del número de puntos, y los pasos locales trabajan por teselas, en paralelo, una por núcleo. La tercera es la edición cómoda: seleccionar, reclasificar y borrar con pocos clics, deshacer y rehacer, y ver el resultado al instante en planta, perfil y 3D.

Funciona en Windows, macOS y Linux, y es gratuito (las condiciones están en el archivo `LICENSE`).

## 2. Instalación

El programa no necesita instalador y basta con tres pasos. Primero se descomprime el ZIP del sistema en una carpeta con permisos de escritura. Después se ejecuta `hipso-gui` (`hipso-gui.exe` en Windows); en macOS y Linux, si no arranca, hay que darle permiso de ejecución con `chmod +x hipso-gui hipso`. Por último, `hipso` es la versión de línea de comandos, descrita en el capítulo 14.

La primera vez en macOS se abre `HIPSO.app`, el sistema lo bloquea y hay que ir a Ajustes del Sistema, Privacidad y seguridad, y pulsar Abrir igualmente. En Windows, si aparece el aviso azul de SmartScreen, se pulsa Más información y después Ejecutar de todas formas. Ambos avisos tienen el mismo origen, el programa aún esta en estado beta y no está firmado por un editor reconocido por el sistema. Ten la abosulta seguridad que ninguno indica un problema del archivo o un virus.

Los requisitos son Windows 10/11, macOS 12 o superior, o un Linux con X11 o Wayland y OpenGL 2 o superior. En Linux hacen falta además las bibliotecas GTK 3, porque de ellas dependen los diálogos de archivo.

## 3. Primeros pasos

El flujo de trabajo normal tiene cuatro momentos, y conviene conocerlos en orden porque cada uno condiciona el siguiente.

El primero es abrir los datos. El icono de la carpeta de la cabecera (Ctrl+O), el botón *Añadir nubes y capas* de *Archivo*, o arrastrar los archivos a la ventana, admiten nubes de puntos, rásteres e imágenes, GeoPackage, shapefiles, GeoJSON, KML/KMZ, GML, GPX, FlatGeobuf, GeoParquet y DXF, varios a la vez, y los añaden a lo que ya está abierto (*Cerrar todo* empieza de nuevo). Cada nube es una hoja. *Recientes*, en *Archivo*, guarda los diez últimos archivos, y todos los diálogos de archivo empiezan en la carpeta del último abierto; el programa lo recuerda entre sesiones en `preferencias.txt`, dentro de la carpeta de configuración del sistema. Lo abierto aparece en el panel *Contenido*, a la izquierda.

El segundo es revisar. La nube se dibuja en la planta (y, si se elige en *Ver → Visualización → Ventanas*, también en el perfil y en 3D). La rueda del ratón acerca y aleja, el botón central desplaza y *Ver → Visualización → Color* cambia el atributo con el que se colorean los puntos. El apartado 4.4 explica cada botón de la pestaña *Ver*.

El tercero es procesar. El panel de herramientas, a la derecha, reúne las herramientas en tres familias: *LiDAR*, con seis grupos (*Preparar*, *Calidad*, *Superficies*, *ALS*, *TLS* e *Infraestructuras*), *Ráster* para las de rásteres y *Vectorial* para las de capas vectoriales, con un buscador para llegar a cualquiera por su nombre. Cada herramienta abre una ventana con sus parámetros y el botón *▶ Ejecutar*, y el apartado 4.5 y siguientes explican cada una. Para repetir un proceso sobre otra zona, la pestaña *Flujos* encadena las herramientas. Y para que los resultados vayan siempre al mismo sitio, el catálogo del panel lateral fija una carpeta de resultados para todo el proyecto (apartado 4.9).

El cuarto es evaluar el resultado. Los resultados se guardan en la carpeta de resultados del proyecto, si se ha fijado una en el catálogo, y si no junto a los datos, en la carpeta de la nube de origen, con otro nombre, y se cargan solos en el visor al terminar. El primer resultado queda el primero de la lista, encima y seleccionado; una nube resultado pasa a ser la primera nube, y la original se queda cargada (si no hace falta, se quita a mano). Si un proceso produce más de 8 nubes, se cargan las 8 primeras, un aviso lo indica y el resto queda en disco. Lo que se abre al terminar un proceso se decide en *Ajustes* (el botón naranja), apartado *Resultados de los procesos*: *Abrir todos los resultados* (lo habitual), *Preguntar cuáles abrir* (una ventana lista los archivos que ha escrito el proceso, con una casilla cada uno) o *No abrir ninguno* (se quedan en disco y el registro lo indica). Cuenta como resultado todo archivo que el proceso ha escrito y se puede abrir en el mapa (ráster, capa vectorial o nube), también el que sobrescribe uno que ya existía; las tablas y los informes (CSV, texto) no se abren. La nube de troncos y ramas de las herramientas TLS (`…_troncos`) es grande y no se abre sola: con la opción de preguntar aparece sin marcar.

Todo trabajo se puede detener con *■ Detener*, y lo que se hubiera escrito a medias se borra. Al cerrar el programa, los procesos que sigan en marcha se detienen del mismo modo, de manera que ninguno continúa escribiendo sin que se vea. Mientras corre un trabajo, la barra de estado y el Registro dicen cuánto falta (apartado 7).

## 4. La interfaz

Este capítulo recorre la ventana de HIPSO de arriba abajo y de izquierda a derecha, y explica uno a uno los botones y las opciones que contiene. Cada botón tiene su propio título, y bajo él se dice qué hace, cuándo conviene usarlo y dónde está explicado con detalle el método que lleva detrás. El orden es el de la propia pantalla: primero la ventana entera (apartado 4.1), luego la cabecera (4.2), las pestañas de la cinta de izquierda a derecha (4.3 y 4.4), las herramientas de procesado del panel de la derecha (4.5 a 4.7) y la pestaña de flujos (4.8), después el panel lateral (4.9) y, por último, las vistas (4.10) y los ajustes (4.11).

### 4.1 Las piezas de la ventana

La ventana se compone de siete piezas, y cada una responde a una pregunta distinta. La **cabecera** (arriba) responde a qué se guarda, se deshace, se abre y se busca a un clic. La **cinta de opciones** (debajo) responde a cómo se trabaja con el mapa, y se divide en pestañas y, dentro de cada una, en grupos. El **panel lateral** (a la izquierda) responde a qué hay cargado, dónde está en el disco y cómo se dibuja. El **área de vistas** (en el centro) muestra la planta, el perfil y la vista 3D. El **panel de herramientas** (a la derecha) responde a qué se puede calcular, y reúne todas las herramientas de procesado en un árbol con buscador. La **barra de estado** (abajo) dice dónde está el cursor, qué hay seleccionado y qué proceso corre. El **Registro** (un cuadro de texto bajo las vistas, que se muestra o se oculta) conserva lo ocurrido.

La cinta tiene a la izquierda el botón naranja *Proyecto*, que abre la trastienda (apartado 4.2), y tres pestañas fijas: *Mapa*, *Ver* y *Flujos*. El criterio de reparto es la tarea. *Mapa* se ocupa de los datos abiertos y de moverse por ellos, además de mostrar u ocultar los paneles, *Ver* de cómo se dibuja lo abierto y *Flujos* de encadenar herramientas. Las herramientas de procesado no tienen pestaña propia, porque son demasiadas para una cinta: están en el panel de herramientas, que se describe al final de este apartado. Cuando la ventana se estrecha, los grupos de la derecha se pliegan en un botón con menú, de manera que todo sigue a un clic.

En la cinta hay tres clases de botón. El **botón grande** (un icono sobre la etiqueta) se reserva para lo más usado de cada grupo. El **botón pequeño** (un icono junto a la etiqueta, en columnas de hasta tres) es el resto de las herramientas. El **botón con menú** (marcado con ▾) abre una lista de herramientas emparentadas. Pasar el ratón sobre un botón muestra un texto de ayuda con lo que hace y su atajo, y el botón de una herramienta con ventana propia queda marcado mientras la ventana está abierta.

Las herramientas de las familias *LiDAR*, *Vectorial* y *Ráster* del panel de herramientas abren una ventana flotante con sus opciones y un botón para calcular. Muchas de esas ventanas se generan a partir de la orden equivalente de la línea de comandos (capítulo 14), con idénticas opciones y la misma ayuda, y cada herramienta que tiene orden es también un nodo del constructor de flujos (capítulo 13). Por eso lo que hace el botón lo hace la orden `hipso` correspondiente, con los mismos resultados. Todo trabajo largo se puede detener con *■ Detener*, y lo que se hubiera escrito a medias se borra. Mientras corre, la barra de estado y el Registro dicen cuánto falta.

Las herramientas que usan la ventana común de las familias *Vectorial* y *Ráster* (las que se generan a partir de la orden de la línea de comandos) pueden estar abiertas a la vez y ejecutarse a la vez, cada una en su proceso: abrir una nueva no cierra las demás ni detiene lo que corre. La ventana de la herramienta en marcha dice «Ejecutando… N s» y la última línea que escribió la orden, y al terminar dice cómo acabó. La barra de estado nombra cada herramienta en marcha con el tiempo que lleva y un botón ■ que detiene solo esa. Las herramientas con ventana propia (clasificar, MDT, terreno y otras) corren de una en una, porque comparten el estado de cancelación y de avance: mientras una corre, el botón de ejecutar de las demás está apagado y la barra de estado dice cuál es. Sí pueden correr a la vez que una de las herramientas de la ventana común. Una herramienta de la ventana común no se lanza dos veces a la vez.

Las herramientas de la familia *LiDAR* que trabajan con nubes comparten la forma de toda ventana de proceso, que se describe a continuación: primero qué hace la herramienta, después sus opciones (entre ellas *Entrada*, las nubes cargadas que procesa, una hoja cada una) y, al pie, *Guardar en* y el botón *▶ Ejecutar*, que mientras corre se convierte en *■ Detener y borrar lo parcial*. Si la ruta de salida elegida a mano ya existe, la ventana pregunta antes de sobrescribirla. Esos controles son iguales en todas las ventanas y por eso no se repiten en las tablas siguientes.

**Todas las ventanas de proceso tienen la misma forma**, sea cual sea la familia (LiDAR, Vectorial, Ráster, terreno): se abren a la derecha, bajo la cinta, con el mismo ancho y a la altura disponible (de modo que el pie con el botón principal queda a la vista), y siguen el orden en que se piensa una herramienta: se entiende, se decide, se guarda y se ejecuta. Arriba, la descripción de lo que hace; debajo, en naranja, los avisos (lo que falta, lo que no cuadra), que se quitan solos cuando se arreglan; después la fila *Aplicar a*, siempre en este sitio y con el mismo aspecto (apartado *Procesar por lotes*); después las entradas, cada una en una fila con el mismo aspecto (el nombre del archivo elegido, *Archivo…* o *Añadir archivos…* si admite varios, *De las capas cargadas*, que ofrece las capas del mapa del tipo que toca, y la papelera para quitarlo; en las listas, *Vaciar lista* y una fila por archivo), y los ajustes; y al pie, *Guardar en* (la carpeta de resultados; vacía, junto a la entrada) y el botón principal, relleno con el color de acento (*▶ Ejecutar*, *▶ Calcular*, *▶ Reproyectar*…), que mientras hay un proceso en marcha se desactiva y deja ver *■ Detener y borrar lo parcial* y una rueda. Los resultados se abren en el mapa al terminar, sin mover el encuadre (apartado 4.10). Las ventanas pequeñas de edición de una capa (*Calculadora de campos*, *Seleccionar por expresión*, *Transformar selección*, *Comprobar topología*) son cuadros de diálogo y no siguen este orden.

**Las órdenes que no se pueden usar ahora se ven atenuadas, no desaparecen.** Sin una nube cargada, por ejemplo, *TIN*, *Curvas de nivel* y *Color* salen apagados, y al pasar el ratón por encima dicen qué falta («Carga una nube de puntos para usar esta orden»). Lo mismo ocurre en el buscador de comandos. Así se sabe que la orden existe y qué hay que hacer para usarla. Las herramientas que eligen ellas mismas sus archivos de entrada, como las de proceso, no se apagan nunca, porque no dependen de lo que haya abierto.

**La capa seleccionada llega puesta.** Al abrir una herramienta, su entrada principal se rellena con la capa elegida en *Contenido*, siempre que sea de un tipo que la herramienta admita (un ráster para el terreno, polígonos para la estadística zonal o puntos para Voronoi, por ejemplo). Si la capa no sirve, la entrada conserva lo que tenía, y las herramientas que admiten una lista de archivos solo la reciben cuando la lista está vacía. La papelera (🗑) que aparece junto a una entrada rellena la deja sin elegir. Si la entrada principal es una lista de nubes (como en *Segmentar con puntos* o *Métricas de vóxeles*), la ventana se abre con todas las nubes del mapa en esa lista, y se puede vaciar o cambiar con *Vaciar lista*, *Añadir archivos…* y *De las capas cargadas*.

**Las listas de capas ofrecen lo que la herramienta puede leer.** *De las capas cargadas* incluye los rásteres de varias bandas en las herramientas que los admiten (*Cortar por máscara*, *Calculadora*, *Reclasificar*, *Estadística zonal*, *Reproyectar* o *Análisis por objetos*, entre otras). Las que trabajan sobre una sola banda, como las del terreno, ofrecen únicamente los rásteres de una banda, también los que por su tamaño se muestran como imagen. Un índice calculado que todavía no se ha guardado no se ofrece, porque las herramientas leen archivos.

**Los avisos no interrumpen.** Al añadir una capa o una nube aparece, bajo la cinta, la franja *Capa añadida*, con su nombre, un dato que la describe y los botones que tienen sentido para ella (*Cambiar simbología*, *Abrir tabla* y *Zoom a la capa* en una capa vectorial; *Cambiar simbología* y *Zoom a la capa* en un ráster; *Zoom a todo* en una nube). Lo que llega junto, como los resultados de una herramienta, se reúne en una sola franja, que se queda hasta pulsar uno de sus botones o la ×, o hasta que llegue otra carga. Cuando además hay que responder a la franja *Sistema de coordenadas* (apartado 4.10), esta se muestra sola, y la de la capa añadida espera a la respuesta. Los errores y las advertencias salen abajo, a la derecha, sin tapar el mapa, y se quedan hasta pulsar *Entendido*. La franja *Capa añadida* se retira sola a los 15 segundos si no se actúa sobre ella ni se deja el ratón encima; con el ratón encima, o al pulsar uno de sus botones, el plazo vuelve a empezar. Las ventanas de herramientas se abren justo debajo de las franjas que haya a la vista, de modo que no tapan sus botones.

**Esc cancela de menos a más.** La primera pulsación cancela el gesto en curso (una medida, un trazo, un borrador de selección), la segunda deja la herramienta y vuelve a Zoom, y la tercera quita la selección vectorial.

#### El panel de herramientas

El panel de la derecha reúne todas las herramientas de procesado en un árbol de tres familias, *LiDAR*, *Vectorial* y *Ráster*, que son las de los capítulos 7, 9 y 8. Cada familia se divide en grupos (*Preparar*, *Calidad*, *Geometría*, *Geoprocesos* y los demás), y tanto las familias como los grupos se pliegan con su flecha, de modo que solo queda a la vista lo que se está usando. Los grupos con más de doce herramientas (*Geometría* y *Geoprocesos* de las vectoriales, y *Análisis del terreno* de las ráster) se parten además en subgrupos plegables, que empiezan cerrados, como *Modificar la forma*, *Superponer* o *Hidrología*. Un clic en una herramienta abre su ventana, y las que no se pueden usar en ese momento se ven atenuadas y dicen por qué.

El campo *Buscar herramienta…* filtra todas las familias a la vez por el nombre, por el grupo o por la familia, sin distinguir mayúsculas ni acentos, y *Recientes* guarda las últimas seis herramientas que se abrieron. El panel se muestra y se oculta con *Mapa → Paneles → Herramientas* y con la × de su cabecera. Las ventanas de las herramientas no dependen de él: flotan sobre el mapa, se pueden mover, seguir abiertas con el panel oculto y tener varias a la vez. La lista sale de los mismos datos con los que se dibujaban antes los botones de la cinta, y el buscador de comandos (Ctrl+K) conoce las mismas herramientas, de modo que una herramienta nueva aparece en todos los sitios a la vez.

### 4.2 La cabecera y el botón Proyecto

#### Tema claro y Tema oscuro

Es el último icono de la cabecera, tras *Capturar coordenadas*. Alterna entre el tema claro (el predeterminado) y el oscuro, y su icono muestra siempre el tema al que se pasaría. Los dos usan grises neutros y el naranja de HIPSO como único color de acento (el botón *Proyecto*, las pestañas que aparecen con una capa y los trazos de lo que está activo). Lo seleccionado en la interfaz (una fila de una lista, un botón pulsado) se marca en gris, y el naranja se reserva para los datos seleccionados en el mapa, la tabla y el EDA.

#### Guardar (Ctrl+S)

Es el primer icono de la cabecera (un disquete) y hace lo mismo que *Guardar proyecto* del botón *Proyecto*. Si el proyecto ya tiene archivo, porque se abrió o se guardó antes, lo reescribe sin preguntar nada. Si no lo tiene, pide dónde guardarlo. Con Ctrl+Mayús+S pide siempre un archivo nuevo, de modo que el proyecto anterior queda como estaba. Un proyecto con la extensión antigua `.elp` se abre, pero no se reescribe: al guardar se pide un archivo `.hipso`.

#### Deshacer y Rehacer (Ctrl+Z y Ctrl+Y)

Son el segundo y el tercer icono. Actúan donde se esté trabajando: en el constructor de flujos, si está a la vista; en la capa vectorial activa, mientras se usa una herramienta de edición vectorial; y en la nube editada. Fuera de esos casos, vuelven a la capa vectorial activa. Cuando no hay nada que deshacer o que rehacer, el icono se ve atenuado. Las teclas Ctrl+Z y Ctrl+Y siguen funcionando en cada uno de esos sitios. La edición de una capa vectorial recuerda hasta 200 pasos en capas de hasta 5 000 elementos, 40 hasta 50 000 y 3 en las mayores, porque cada paso guarda una copia de la capa.

#### Abrir (Ctrl+O)

Es el cuarto icono de la cabecera (una carpeta). Abre nubes de puntos (LAS y LAZ, también COPC, PLY y E57), escenas de Gaussian Splatting (PLY de 3DGS y `.splat`), rásteres, imágenes y capas vectoriales, y los añade a lo que ya está abierto. También se pueden arrastrar a la ventana, y un proyecto `.hipso` arrastrado se abre como proyecto.

Una nube que no se puede leer (un archivo vacío, cortado en su cabecera o que, pese a su extensión, no es una nube) no se añade a la lista, y el Registro dice cuál ha sido. El motivo es que todas las nubes abiertas se leen juntas, de modo que una sola dañada impediría cargar las que se abrieran después. Lo que no se puede abrir se avisa además en un recuadro sobre la ventana, dado que el Registro puede estar cerrado.

#### Guardar vista PNG

El quinto icono (una imagen) guarda en PNG lo que se ve en el área de vistas, con la disposición de ventanas que esté activa.

#### Zoom completo y Zoom anterior

El sexto icono encuadra todo lo cargado, y el séptimo vuelve al encuadre anterior de la planta. Son los mismos botones que *Extensión completa* y *Zoom anterior* de la pestaña *Mapa*, repetidos aquí porque se usan constantemente.

#### Capturar coordenadas

El octavo icono (una mira) activa la herramienta *Capturar coordenadas*: queda marcado mientras está activa, y otro clic vuelve al zoom. Con ella, cada clic en la planta anota el punto (lo marca con una cruz roja numerada) y copia sus coordenadas «X Y» al portapapeles, de modo que se pegan donde haga falta. Una ventana lista lo anotado. *Mostrar en EPSG* pasa las coordenadas a otro sistema (por ejemplo, 4326 para ver longitud y latitud; vacío, el de la vista), y lo que se copia sigue ese sistema. *Copiar*, junto a cada fila, copia esa pareja; *Copiar todo* copia una tabla de tres columnas (n, x e y) separada por tabuladores, con su cabecera, lista para pegar en una hoja de cálculo; y *Vaciar* borra las marcas. Las coordenadas llevan siete decimales en un sistema geográfico (grados) y tres en los demás. Para el camino contrario, centrar el mapa en unas coordenadas, véase *Ir a coordenadas* en la barra de estado (apartado 4.9).

#### Buscar comando (Ctrl+K)

El campo de la derecha localiza cualquier herramienta o acción por su nombre, desde *Clasificar puntos* hasta *Curvas de nivel*, y la ejecuta. Es la forma más rápida de llegar a una herramienta cuando no se recuerda dónde está. Incluye las herramientas del panel de herramientas y de la cinta, los colores de los puntos, el cambio de tema, el constructor de flujos y las páginas de *Proyecto*.

#### Proyecto

El botón naranja abre una vista a pantalla completa, con sus órdenes en una columna a la izquierda. La página principal, *Recientes*, lista los proyectos y archivos recientes. *Abrir…* añade nubes, capas o un proyecto, *Abrir proyecto…* carga un proyecto y *Guardar proyecto…* y *Guardar proyecto como…* lo escriben. *Ajustes* gobierna la caché (apartado 4.11), qué se abre en el mapa al terminar un proceso y los ajustes avanzados. *Manual* abre este manual dentro del programa (también con F1). *Atajos de teclado* lista todos los atajos (el capítulo 15 los resume). *Acerca de* muestra la versión y las licencias. El botón *Volver* regresa a la vista de trabajo.

##### Guardar proyecto

Escribe un archivo `.hipso` con lo que hay abierto. Un proyecto recuerda qué nubes y capas están cargadas, los grupos con su nombre, su orden de dibujo, su visibilidad, su opacidad y su simbología (rampas, bandas, cortes, campos, colores y etiquetas), el encuadre de la planta, la disposición de ventanas, la orientación de la vista 3D y el modo de color de las nubes, de manera que una sesión se retoma donde se dejó. El archivo contiene rutas, no datos: los archivos se quedan donde están, y si alguno se ha movido, solo ese deja de cargarse y el Registro lo dice. Antes de darlo por perdido se busca un archivo con el mismo nombre junto al propio proyecto, que es lo que ocurre al llevarlo a otro equipo con otra letra de unidad, y el mensaje de estado dice cuántos archivos faltan. De una capa de GeoPackage recuerda también la tabla. Con Ctrl+S, o con el icono de la cabecera, el proyecto ya guardado se reescribe sin preguntar; Ctrl+Mayús+S pide un archivo nuevo.

##### Abrir proyecto

Cierra lo que hubiera abierto y carga lo del proyecto elegido. Los proyectos `.elp` de versiones anteriores se siguen abriendo, pero se guardan siempre como `.hipso`.

##### Guardar como…

Hace lo mismo que Ctrl+Mayús+S: pide siempre un archivo nuevo, de modo que el proyecto anterior queda como estaba y el abierto pasa a ser el nuevo. El nombre del proyecto abierto aparece en el título de la ventana, como el de un documento, y sirve para saber qué archivo reescribirá Ctrl+S antes de pulsarlo.

### 4.3 Pestaña Mapa

La pestaña *Mapa* tiene tres grupos y recoge lo que se hace con los datos abiertos: *Archivos*, que gestiona qué datos hay cargados y en qué sistema se ve el mapa, *Navegación*, que mueve la vista y consulta lo que hay en ella, y *Paneles*, que muestra u oculta el panel de herramientas, el catálogo, el análisis exploratorio, el asistente y el Registro. Guardar y abrir proyectos no está en la cinta, sino en el botón *Proyecto* y en la cabecera (apartado 4.2).

#### Mapa → Archivos

##### Añadir nubes y capas

Añade archivos a lo abierto, igual que *Abrir* de la cabecera. Al cargar varios a la vez entran todos juntos, y lo que esté en otro sistema de coordenadas se pasa al de la vista, que es el de la nube o, sin nubes, el de la primera capa (apartado 4.10).

##### Nueva capa

Crea una capa vacía de puntos, líneas o polígonos, con los campos y los tipos que se le den (texto, entero, decimal, sí/no, fecha o hipervínculo). Se rellena después con *Dibujar* en el panel *Edición*. Método: apartado 9.1, *Nueva capa*.

| Control | Qué hace |
|---|---|
| Nombre | Nombre de la capa y del archivo. |
| Tipo | *Puntos*, *Líneas* o *Polígonos*. |
| Campos de la tabla | Lista de campos con su nombre y su tipo (texto, entero, decimal, sí/no, fecha o hipervínculo); se añaden y se quitan antes de crear la capa. |
| GeoPackage | Con *Elegir…* la capa nace ya como tabla de un GeoPackage, nuevo o existente; *Quitar* deja la elección para el primer guardado. |

La capa se crea vacía y se rellena con *Dibujar* en el panel *Edición*. Los tipos de campo se explican en el apartado 9.1, *Tipos de campo*.

##### Servicio web

Abre la ventana de servicios web (véase *Servicios web* en el apartado 4.10): añade al mapa una capa WMS, WMTS o de teselas XYZ, o descarga elementos de un WFS como capa vectorial.

##### Sistema del mapa

Cambia el sistema de coordenadas en el que se ve el mapa, que hasta entonces lo fijaba la primera nube o, sin nubes, la primera capa que se abría. También se abre con un clic en *Sistema:* de la barra de estado. En la ventana se escribe un código EPSG o se elige uno de los de las capas abiertas o de los habituales, y *Cambiar la vista* pasa al sistema nuevo todas las capas vectoriales, remuestrea los ráster y cambia la conversión de las imágenes; lo que se abra después se convierte a él. Los archivos no se modifican, y el sistema se guarda en el proyecto. Los ráster se remuestrean sobre la vista que ya se dibuja, así que no conviene encadenar muchos cambios; para un ráster nítido, ábrelo de nuevo.

Con nubes abiertas se dibujan en sus propias coordenadas, así que para verlo todo en otro sistema hay que escribir una copia de cada una en él. El botón pasa a *Reproyectar las nubes…* y antes de escribir nada abre un aviso que lista cada nube con su sistema de origen y el nombre del archivo nuevo, y dice cuántos archivos LAZ se van a crear y cuánto ocuparán más o menos. Solo al aceptar se reproyectan; las copias sustituyen a las originales en la vista y en el proyecto, y las capas y los ráster abiertos se cargan de nuevo en el sistema nuevo. Los originales no se tocan. Solo se pasan nubes LAS y LAZ que declaran su sistema, y el destino ha de ser un sistema proyectado (en metros). Los puntos fuera del dominio del sistema nuevo se descartan y las alturas no cambian; para cambiar también las alturas usa *LiDAR → Reproyectar*. Las ediciones y las marcas hechas sobre las nubes abiertas no pasan a las copias, así que conviene guardarlas antes.

También se abre con el botón derecho sobre *Mapa* en el panel *Contenido* (*Cambiar el sistema de coordenadas de la vista…*). Si el mapa base o un servicio web piden un sistema y la vista aún no tiene ninguno (porque lo cargado no declara el suyo), el programa abre la misma ventana de asignación que aparece al abrir una capa sin sistema, en lugar de un aviso que deje el mapa parado.

##### Recientes

Menú con los diez últimos archivos abiertos o guardados, con los proyectos `.hipso` primero, bajo el rótulo *Proyectos*, y el resto de datos después, bajo *Archivos*. Un proyecto guardado entra en la lista igual que uno abierto. Pulsar uno lo vuelve a abrir, y *Vaciar la lista* los olvida. Está desactivado mientras no se haya abierto ninguno. La lista no espera al disco: un archivo que está en una unidad de red caída o en un disco dormido aparece igual y, en cuanto se comprueba que ya no existe, desaparece de la lista, sin que el programa se detenga mientras tanto.

##### Cerrar todo

Cierra todas las nubes y capas y deja la ventana vacía.

#### Mapa → Navegación

##### Desplazar

Botón grande (atajo X). Con él, arrastrar con el botón izquierdo mueve la planta. El botón central del ratón hace lo mismo con cualquier herramienta.

##### Zoom

Atajo Z. La rueda acerca y aleja. Un clic acerca ×2, un clic derecho aleja y arrastrar dibuja la ventana a la que se acerca.

##### Limpiar marcas

Quita de la vista las mediciones y la caja del perfil.

##### Extensión completa

Encuadra todo lo cargado.

##### Zoom a la capa

Encuadra la capa elegida en *Contenido*. Está desactivado si no hay ninguna.

##### Zoom a la selección

Encuadra los puntos seleccionados o, si la capa activa es vectorial, los elementos seleccionados.

##### Zoom anterior y Zoom adelante

Recorren el historial de encuadres de la planta, como las flechas de un navegador. Cada uno se desactiva cuando no hay a dónde ir. El botón central del ratón hace también *Zoom anterior*.

#### Mapa → Información

##### EDA

Muestra u oculta el dock del **EDA** (análisis exploratorio de datos), acoplado bajo las vistas y encima de la tabla de atributos si esta está abierta. Tiene dos pestañas: *Gráficos*, con un histograma, una dispersión y unas cajas de la misma fuente de datos, enlazados a la selección; y *Estadísticas*, con la tabla de recuento, media, desviación, cuartiles y demás de cada columna. La fuente puede ser una capa vectorial, una tabla CSV o XLSX abierta como capa, la nube de puntos o un ráster. Se explica con detalle en el capítulo 5, *EDA*.

##### Consultar

Atajo Q. Un clic sobre un punto de la nube da sus atributos (coordenadas, clase, intensidad, retorno, pasada y, cuando la nube los tiene, ángulo de barrido, altura sobre el suelo, árbol y archivo de origen), y sobre una capa vectorial, la fila de su tabla (apartado 5). Funciona en la planta, en el perfil y en la vista 3D; en 3D elige el punto más cercano a la cámara entre los que caen bajo el cursor. El punto queda marcado con un aro en todas las vistas, y la tarjeta con los datos sale en la que se hizo el clic. En la planta, el clic también pregunta a cada capa WMS encendida qué hay en ese punto (petición `GetFeatureInfo` del WMS 1.1.1 y 1.3.0, OGC 06-042): prueba texto plano, JSON, HTML y GML por ese orden y añade a la ficha lo que el servidor contesta, o «sin datos en este punto». Las capas WMTS y de teselas XYZ no tienen esa petición, y un servidor que no la admite no contesta nada útil.

En la planta, la consulta y la medida trabajan con los puntos que se ven en cada momento, es decir, con los de la lectura de más detalle cuando la hay (apartado *Detalle al acercar*), y no solo con la muestra inicial de la nube.

##### Estadísticas de zona

Botón pequeño con el icono de un histograma. Al arrastrar un rectángulo sobre la planta se miden los rásteres y las imágenes visibles, con las celdas cuyo centro queda dentro, y un clic sin arrastrar mide la celda que está bajo el cursor. La ventana *Estadísticas de zona* da, por cada capa y cada banda, el número de celdas con valor y vacías, la media, la mediana, la desviación típica, la relación entre la media y la desviación (snr), el mínimo, el máximo y los percentiles 5, 25, 75 y 95. Cuando la imagen tiene varias bandas, añade debajo el gráfico espectral, que dibuja la media de cada banda y, por encima y por debajo, una desviación típica.

El rectángulo queda dibujado mientras la ventana esté abierta. En una zona muy grande de una imagen (más de cuatro millones de celdas) se lee una celda de cada varias por cada lado, y la ventana lo dice junto a la capa. Es una herramienta de consulta, de modo que no escribe ningún archivo por sí sola: *Copiar* lleva las tablas al portapapeles, separadas por tabuladores para pegarlas en una hoja de cálculo, y *Exportar CSV…* las guarda únicamente cuando se pide. Para un resultado que forme parte de una cadena de proceso está *Estadística zonal* (apartado 9.6).

#### Mapa → Paneles

##### Herramientas

Muestra u oculta el panel de herramientas, a la derecha de la ventana, que reúne todas las herramientas de procesado de LiDAR, vectorial y ráster (apartado 4.1). Queda marcado mientras el panel está a la vista, y se oculta también con la × de su cabecera. Las ventanas de las herramientas flotan sobre el mapa y siguen abiertas cuando el panel se oculta.

##### Catálogo

Abre el catálogo en el panel lateral, que pasa a mostrar la pestaña *Catálogo* (apartado 4.9). Sirve para encontrar los archivos en el disco, abrirlos y fijar la carpeta de resultados del proyecto.

##### Asistente IA

Muestra u oculta el panel del asistente de IA, acoplado a la derecha de la ventana, que conoce HIPSO, explica sus herramientas, explora los datos abiertos y crea flujos. Se explica en el apartado 4.12.

##### Registro

Muestra u oculta el Registro, que conserva el historial de lo hecho, los errores y el avance de los procesos largos. Es de solo lectura, de modo que el texto se puede seleccionar a través de varias líneas y copiar.

### 4.4 Pestaña Ver

La pestaña *Ver* reúne todo lo que cambia cómo se dibuja lo abierto, y se divide en cinco grupos que van de lo general a lo particular: *Visualización* decide qué se ve y cómo se colorea, *Comparar* guarda vistas y pone dos capas frente a frente, *Herramientas* actúa sobre lo que la vista deja a la vista (medir, perfilar, calcular densidades o curvas de nivel) y *Vista 3D* y *Perfil* ajustan esas dos ventanas.

#### Ver → Visualización

##### Ventanas

Botón grande con menú que reparte la pantalla entre la planta, el perfil y la vista 3D. Las cuatro disposiciones son *2D* (solo la planta), *2D + perfil* (la planta y, debajo, el perfil de una franja de la nube), *3D* (la vista 3D a pantalla completa, independiente de la planta) y *2D + perfil + 3D* (las tres a la vez). El botón muestra la disposición activa.

##### Color

Botón grande, a la derecha de *Ventanas*, con un menú que elige el atributo con el que se colorean los puntos. Cada modo tiene su icono, que dibuja lo que enseña, y el botón muestra el del modo activo. Los modos son:

- *Elevación* (de azul abajo a rojo arriba), *Elevación (tierra)*, con una rampa de verdes y ocres, y *Elevación (viridis)*, del morado al amarillo.
- *Altura sobre el suelo*: lo que se separa cada punto del suelo clasificado (clase 2). La copa de un árbol sale a su altura real aunque esté en una ladera, que es lo que no da la elevación. Se calcula con los puntos de suelo de lo que hay en pantalla: el mínimo de cada celda de un metro, los huecos rellenos con la media de los vecinos y una interpolación entre celdas. Es una aproximación para mirar y editar, no se guarda en ningún archivo, y se recalcula cuando una edición cambia las clases. El extremo de la rampa deja fuera el 1 % de puntos más altos, para que un pájaro o un cable no la estire. Sin puntos de suelo clasificados no hay referencia: el programa lo dice en el registro y los puntos quedan en gris.
- *Clasificación*, con los colores de *Clases y colores…*.
- *Clase + intensidad*: el color de la clase, más claro o más oscuro según la intensidad. Deja ver la clase sin perder el relieve que da la intensidad.
- *Elevación + intensidad*: lo mismo con la rampa de elevación.
- *Intensidad*, en tonos de gris.
- *Retorno*: único, primero, intermedio o último.
- *Ángulo de barrido*, con signo: azul a un lado de la pasada, gris en el nadir y rojo al otro lado, hasta 30°. Muestra los bordes de pasada y los puntos oblicuos. Necesita archivos con ángulo de barrido; sin él, todo sale del color del nadir.
- *ID de fuente* (un color por pasada), *Archivo* (un color por archivo) y *RGB* (el color que trae el punto).
- *ID de árbol (treeID)*: cada copa de un color a partir del atributo `treeID` que escribe *Segmentar con CHM*. Solo está disponible si la nube lo trae; los puntos sin árbol quedan en gris.

Al cargar una nube con color, el programa la muestra en RGB, salvo cuando se abre un proyecto, que recupera el modo de color con el que se guardó. Si dos nubes se solapan, prevalece la que está más arriba en la lista de nubes: sus puntos tapan a los de las de abajo donde ella cubre el terreno con una densidad apreciable (se comprueba en celdas de unos pocos metros, no en el rectángulo que la envuelve, y unos puntos sueltos en el borde de un vuelo no tapan nada), en la planta, el perfil y el 3D. Una nube que se abre queda arriba de la lista, y el orden se cambia en *Contenido* arrastrando la nube o con el botón derecho. La leyenda sale en la planta; si solo se ve el 3D, sale en el 3D. Con *Altura sobre el suelo* y *Ángulo de barrido* la leyenda es la rampa con sus valores. El perfil también se colorea por altura: calcula la altura con los puntos de suelo de su propia franja, a toda su densidad.

##### Filtros

Botón grande, junto a *Color*, con el menú de qué puntos se dibujan. Brilla y dice *activos* mientras haya algún filtro puesto, para que no se olvide que se está viendo solo una parte de la nube. El menú tiene:

- *Retornos*: cuatro casillas (*Primeros*, *Intermedios*, *Últimos* y *Únicos*).
- *Cota*: la casilla *Dibujar solo entre dos cotas* y el mínimo y el máximo. Oculta los puntos que quedan fuera, en la planta, el perfil y el 3D, y las selecciones y ediciones tampoco los alcanzan. *Todo el rango de la nube* devuelve los extremos reales. Con una franja fina es una **rebanada horizontal**, útil para ver troncos, postes y fachadas: *Centro* y *Grosor* la definen, *Bajar* y *Subir* (o las teclas `[` y `]`) la mueven un grosor, y si no había franja, `[` o `]` crean una en la base de la nube.
- *Clases y colores…*, que abre la tabla de clases ASPRS: qué clases se ven y de qué color (apartado 6.2).
- *Quitar todos los filtros*, que aparece cuando hay alguno puesto.

Al colorear por clasificación o por retorno, la planta y la vista 3D muestran una leyenda con los colores. El texto de la leyenda, el de la escala, los títulos de las vistas y los demás textos que se pintan sobre los puntos llevan un halo blanco, y los cuadrados de color de la leyenda, un borde blanco, para que se lean con puntos de cualquier color detrás.

##### Puntos (− y +)

Los dos botones agrandan o encogen el punto en la planta y en la vista 3D, un 1 % cada vez, y a su derecha se lee el tamaño respecto al que da el programa (100 %, entre 20 % y 800 %). El factor se aplica sobre el tamaño ya calculado con el espaciado de los puntos y con el tope de *Punto máx.*, y en la vista 3D se reduce además a la mitad, porque en perspectiva el tamaño de la planta empasta la nube. Los tamaños son píxeles enteros, de modo que no todas las pulsaciones cambian el dibujo y un punto de un píxel no baja de ahí. Con la tecla mantenida el valor avanza seguido. En la planta de una nube aérea, que cierra sola los huecos entre puntos, estos se funden y el tamaño apenas se aprecia. El valor se guarda en el proyecto. Los atajos son las teclas + y −, que cambian el tamaño del perfil si el cursor está sobre él.

##### Máx. puntos

Debajo de *Puntos*, fija el máximo de millones de puntos que se cargan en pantalla, entre 0,5 y 200. Se escribe el valor y con Intro se recargan las nubes. Una nube mayor se decima de forma uniforme, y la decimación en uso (1 de cada *n*) aparece en la barra de estado. Al acercar, el programa lee a más detalle lo que cabe en la ventana (apartado 4.10).

##### Visor de splats

Debajo de *Máx. puntos*, abre o cierra la ventana donde se mira una escena de Gaussian Splatting. Con una escena seleccionada en *Contenido* abre esa; con varias abiertas y ninguna seleccionada, la primera; y sin ninguna pide el archivo (PLY de 3DGS, `.splat` o una nube LAS o LAZ, que se convierte al abrirla). La ventana es aparte, pero del mismo programa: sigue su tema y se cierra con él. Para convertir una nube que ya está cargada basta el botón derecho sobre ella en *Contenido* (*Ver en el visor de splats*). Se explica en el apartado *Visor de escenas de Gaussian Splatting* del capítulo 5.

#### Ver → Comparar

##### Marcadores

Guarda la vista actual (el centro y la escala de la planta) con un nombre y vuelve a ella más tarde. El botón abre un menú: *Añadir marcador aquí* guarda la vista con el nombre «Marcador 1», «Marcador 2»… (el primero libre), y debajo de él cada marcador tiene una fila para ir a él, otra para renombrarlo y otra para borrarlo. Ir a un marcador cuenta como un cambio de vista, de modo que *Zoom anterior* devuelve a donde se estaba. Los marcadores se guardan con el proyecto, no con las capas: son vistas del trabajo, no datos. Los nueve primeros tienen atajo: Ctrl+1 a Ctrl+9 llevan la vista al marcador de ese número de la lista (el menú lo recuerda al pasar el ratón sobre *Ir*), y todos aparecen en el buscador de comandos (Ctrl+K) como «Marcador › nombre».

##### Cortinilla

Parte la planta en dos con una línea que se arrastra, y deja de un lado una capa y del otro lo demás, para comparar dos estados de la misma zona (un MDT de dos años, una ortofoto y su clasificación). El botón abre un menú: *Activar* enciende o apaga la cortinilla; *Vertical* o *Horizontal* orienta la línea; *Invertir lados* cambia el lado de lo recortado; y la lista de capas marca cuáles quedan en el lado recortado (por defecto, la capa elegida en *Contenido*), con la nube de puntos como una entrada más. Cada capa marcada solo se dibuja a un lado de la línea, y el resto, entero. La línea se agarra en cualquier punto, con una tolerancia de unos catorce píxeles. El mapa base (y las capas de servicio web que lo acompañan) entra en la lista como *Mapa base* cuando está encendido, y se recorta igual que una capa. La cortinilla se guarda con el proyecto: la posición de la línea, su orientación, el lado y las capas marcadas se recuperan al abrirlo, y una capa marcada que ya no está en el proyecto simplemente no se parte.

#### Ver → Herramientas

##### Densidad

Calcula los puntos por metro cuadrado de un recuadro dibujado en la planta (apartado 5).

##### Perfil

Dibuja una caja sobre la planta (un clic en el extremo izquierdo, otro en el derecho y un tercero en el borde de la caja) y abre su perfil, una vista lateral con todos los puntos de la franja (apartado 5).

##### Medir

Atajo W. Da distancias y áreas sobre la planta (apartado 5). Pulsarlo de nuevo devuelve la herramienta *Zoom*.

##### TIN

Atajo T. Dibuja un TIN sombreado de las nubes en la planta; mientras está activo, los puntos se ocultan. El engranaje contiguo abre dos opciones: la *Equidistancia* de las curvas de nivel y las clases con las que se construye el TIN (*suelo* o *todas las clases*).

##### Curvas de nivel

Dibuja curvas de nivel sobre el TIN, con la equidistancia fijada en el engranaje.

#### Ver → Vista 3D

La primera vez que se elige la vista *3D* en una sesión (desde cualquier otra ventana, no con *2D + perfil + 3D*), el programa activa los ajustes que dan a la nube el aspecto de un visor web: *Relieve* (a 0,4, si estaba apagado), *Cuadrados* con un *Punto máx.* de 2 y *Detalle por vista* con 12 millones de puntos. Este último solo empieza a leer cuando la copia COPC de la que lee está lista, y con una nube sin ella no hace nada. Después los ajustes son del usuario: se pueden quitar uno a uno, y volver a elegir el 3D no los toca.

##### Exageración

Multiplica la escala vertical de la vista 3D, de × 0,1 a × 100, tanto para nubes como para superficies ráster. Se arrastra el valor o se escribe.

##### Enlazar con la planta

Con *2D + perfil + 3D* activo, hace que la vista 3D siga lo que se ve en la planta. Apagada, la vista 3D se mueve por su cuenta.

##### Encuadrar como la planta

Lleva una sola vez la vista 3D a lo que se ve en la planta, conservando su dirección de mirada. Sirve para quien prefiere mover las dos vistas por separado y, en un momento dado, quiere volver a hacerlas coincidir. Solo está activo con *2D + perfil + 3D*, con una nube cargada y con *Enlazar con la planta* desmarcada, porque en los demás casos el 3D ya sigue a la planta o no hay dos vistas que igualar.

##### Relieve de la nube

Casilla de la vista 3D que oscurece lo que queda detrás de sus vecinos y da profundidad y bordes a las nubes densas (iluminación por la profundidad de la pantalla, en la línea del *eye-dome lighting* de los visores de nubes). Para cada píxel mide el escalón de profundidad con sus cuatro vecinos contiguos, en logaritmo de la profundidad, de modo que la intensidad no depende de lo grande que sea la escena, y no oscurece más de un tercio del color para no tapar la clase ni el color de un árbol. Al lado, un campo da la intensidad, de 0,05 a 2; 0,4 es la habitual. Es solo de la vista 3D, suelta o en combinación con la planta y el perfil: la planta y el perfil se dibujan siempre sin relieve y con puntos redondos.

##### Detalle por vista

Casilla que, en el 3D, lee de la copia COPC de la caché los puntos que ve la cámara: los nodos cercanos con todo su detalle y los lejanos más ralos, hasta un presupuesto de puntos que se da en millones en el campo de al lado (de 2 a 40; por defecto 12). Está pensada para nubes terrestres densas, en las que al entrar en el bosque la muestra uniforme de la nube se queda corta, y se activa cuando la copia COPC está lista. La lectura se hace cuando la cámara se detiene. Con un presupuesto bajo, al entrar en una nube muy densa se ven huecos entre puntos; subirlo los rellena a costa de memoria (con 12 millones, del orden de 1 GB). Con el dibujo en CPU, las ediciones y las selecciones no se ven en este modo; con el dibujo en GPU, que es el que se usa por defecto cuando hay tarjeta gráfica, sí.

Mientras el detalle por vista no ha llegado, el 3D enseña solo la muestra de la nube y lo avisa con una tarjeta en la parte superior: *Nube incompleta: se ve 1 de cada N puntos*, seguida de *preparando el detalle* (la primera vez, mientras se crea la copia COPC, y puede tardar unos minutos) o de *cargando el detalle*. La tarjeta desaparece en cuanto hay detalle en pantalla y no vuelve al mover la cámara, porque las lecturas siguientes ya parten de un detalle visible.

##### Dibujo en GPU

Con *Detalle por vista* activo y una tarjeta gráfica de verdad (no el adaptador por software), la vista 3D se dibuja en la tarjeta en lugar de en el procesador. La diferencia se mide: en un Mac con M4, a pantalla completa de una pantalla retina (3120 × 1600 píxeles), 6 millones de puntos tardan unos 26 ms (39 fotogramas por segundo) y 8 millones, unos 35 ms (29); el dibujo en CPU tardaba cerca de 1,7 s con 17 millones. Como cada fotograma es barato, los nodos se leen también mientras la cámara se mueve, y el presupuesto por defecto baja a 6 millones para no pasar de los 30 fotogramas por segundo. Cada punto se dibuja como un cuadrado cuyo tamaño sigue el espaciado de su nivel del octree, con un mínimo de un píxel lógico y un máximo de seis, de modo que las superficies se cierran sin dejar ver el fondo y sin baldosas. El *Relieve* se aplica en la tarjeta con la intensidad elegida, escalada para que 0,4 equivalga al aspecto de siempre.

La edición no cambia: la selección en 3D se calcula en el procesador con la misma cámara con que se dibuja, y lo seleccionado, borrado o reclasificado se ve en la tarjeta tras cada cambio. Para forzar uno u otro dibujo al arrancar existe `--gpu3d on|off`; sin tarjeta, o con el renderizador OpenGL, el programa dibuja en CPU.

##### Vuelo por dentro de la nube

El botón *Controles de vuelo* de *Ver → Vista 3D*, o la tecla *F* con el ratón sobre la vista, entra y sale del modo de vuelo. En vuelo, la cámara es el ojo y aparecen unos mandos sobre la vista: la palanca de abajo a la izquierda avanza, retrocede y se desplaza a los lados (cuanto más se aparta del centro, más rápido), la de abajo a la derecha mira alrededor, los botones ▲ y ▼ suben y bajan, − y + cambian la velocidad y *Salir del vuelo*, arriba a la derecha, vuelve a la órbita. El teclado hace lo mismo con el ratón sobre la vista: *W*, *A*, *S* y *D* manejan la palanca izquierda, las flechas de dirección la derecha, *+* y *−* (o el guion) cambian la velocidad (de 0,05 a 500 m/s; 2 m/s al empezar) y la rueda del ratón sube y baja. *Mayús* multiplica por cuatro el avance, y arrastrar con el ratón también gira la cabeza. Al salir, el ojo se queda donde estaba y la cámara vuelve a orbitar a una distancia que sigue la escala de la nube (de 10 a 300 m). La herramienta de selección sigue funcionando en vuelo, porque la cámara de vuelo es la misma de siempre con el objetivo a medio metro.

##### Cuadrados

Dibuja los puntos de la vista 3D como cuadrados en vez de círculos: se solapan mejor y dan un aspecto más compacto en nubes densas. La planta y el perfil dibujan siempre círculos.

La diferencia entre ambas formas depende del tamaño con que se dibuja el punto, porque un círculo de tres píxeles o menos ocupa exactamente los mismos píxeles que un cuadrado, y con cuatro o cinco solamente se recortan sus esquinas. Para apreciar los círculos es necesario subir el tamaño de *Puntos* o el valor de *Punto máx.*.

##### Punto máx.

Tamaño máximo de un punto en la vista 3D, en píxeles (de 1 a 24; por defecto 2). Al acercarse, los puntos crecerían con la perspectiva hasta hacerse bloques; este tope los mantiene pequeños y la masa se ve compacta. En la vista 3D el tamaño de cada punto sigue además el nivel de detalle del que viene, de modo que los puntos de niveles gruesos, más separados, son algo mayores.

#### Ver → Perfil

##### Ancho

Ancho de la caja del perfil, de 0,5 a 1000 m.

##### Paso

Cuánto avanza la caja del perfil con cada paso de la rueda o de las flechas: *Medio ancho*, *Casi el ancho (0,95)*, *Ancho completo* (el valor por defecto) o *Fijo*, con una distancia en metros. Una muesca de la rueda del ratón es un paso, también en los ratones con rueda suave. *Casi el ancho* deja un pequeño solape entre una posición y la siguiente, para no perder puntos del borde por el redondeo al acercar la vista.

##### Cursor compartido y corte perpendicular

Con el perfil a la vista, el cursor se sigue entre vistas: al pasar el ratón por el perfil, un marcador cian señala ese punto en la planta y en el 3D; al pasarlo por la planta, una línea vertical marca en el perfil esa posición a lo largo de la caja (si cae dentro de ella). **Mayús + clic** en el perfil (sin una herramienta de selección activa) crea un perfil nuevo perpendicular al actual por ese punto, con el mismo largo y ancho; **Mayús + clic derecho** vuelve al perfil anterior.

##### Eje

*Eje de capa* toma como eje de recorrido la línea elegida de la capa vectorial activa (o la primera, si no hay ninguna elegida) y coloca el perfil al principio, a través de ella, con el largo de la caja actual. Con un eje, la rueda y las flechas hacen avanzar el perfil por el eje en lugar de en línea recta, y la caja gira con sus curvas, de modo que cada sección es perpendicular al eje en ese punto. *Quitar eje* devuelve el movimiento recto; dibujar una caja nueva también lo quita. Las ediciones hechas sobre cada sección son ediciones de perfil normales.

##### Cuadrícula

Dibuja líneas horizontales con las cotas en el lado izquierdo del perfil.

##### Puntos (− y +)

Tamaño de los puntos del perfil, independiente del de la planta y el 3D.

##### Sin decimar

El perfil lee de los archivos todos los puntos de su caja, hasta 6 millones, en segundo plano. Es lo que garantiza que el perfil nunca decime: lo que se ve es lo que hay. Desmarcada, el perfil usa los puntos de la pantalla.

### 4.5 Herramientas de LiDAR

La familia *LiDAR* del panel de herramientas (apartado 4.1) reúne lo que parte de una nube de puntos. Sus seis grupos siguen el orden natural de un proyecto: se *prepara* la nube (clasificarla, proyectarla, limpiarla), se comprueba su *calidad*, se derivan las *superficies*, se mide la vegetación en *ALS* (escáner aéreo) o en *TLS* (escáner terrestre) y se estudian las *infraestructuras*. Cada herramienta se explica con detalle en el apartado que se cita.

#### LiDAR → Preparar

El grupo reúne *Clasificar* y *Asignar proyección*, y a continuación *Recortar con polígonos*, *Adelgazar nube*, *Quitar duplicados*, *Exportar puntos*, *Alturas sobre suelo*, *Propagar clase*, *Editar con capas*, *Colorear con imagen*, *Normalizar intensidad* e *Imagen de intensidad*.

##### Clasificar

Clasifica ruido, suelo, edificios, vegetación por alturas, cables y postes, carreteras y agua, con varios métodos de suelo, reglas propias y recetas guardadas en un archivo. Es la herramienta central de la preparación, porque casi todo lo demás (MDT, CHM, métricas, árboles) parte de la clase de suelo. Método: apartado 7.2.

La ventana *Clasificar puntos (ruido, suelo, edificios)* tiene tres pestañas (*Clasificación*, *Reglas* y *Teselas y rendimiento*), una sección *Guardar en* (carpeta de resultados; vacía, junto a cada nube), el nombre de salida, el formato de salida y los botones *Guardar receta…* y *Cargar receta…*. Cada hoja se clasifica por separado y se escribe en su propio archivo. Las clases se aplican en un orden fijo (solape, ruido, suelo, edificios, carreteras y agua, vegetación, cables y postes, reglas), y cada paso solo ve lo que dejaron los anteriores.

##### Pestaña Clasificación

| Control | Qué hace |
|---|---|
| Apartar el solape (clase 12) | Donde varias pasadas cubren una celda, la de menor ángulo de barrido medio se queda con ella y los puntos de las otras pasan a la clase 12, que los pasos siguientes no usan. Requiere nubes con ángulo de escaneo. |
| Solape: *Celda (m)* | Lado de la celda con la que se decide qué pasada se queda cada zona (5 m por defecto). |
| Ruido: *Sin filtro*, *Puntos aislados*, *Estadístico (SOR)*, *Puntos bajos (ELM)* | Método con el que se marca el ruido (clase 7). *Puntos aislados* marca los puntos con pocos vecinos en celdas de 3×3×3; *Estadístico* los que están a más desviaciones típicas de lo normal de la distancia media a sus vecinos; *Puntos bajos* los puntos más bajos de una celda que quedan por debajo de todo lo que tienen alrededor. |
| Ruido aislado: *Celda xy*, *Celda z* | Tamaño horizontal y vertical de las celdas en las que se cuentan los vecinos (4 m por defecto). |
| Ruido estadístico: *Vecinos (k)* y *Desviaciones (m)* | Con cuántos vecinos se calcula la distancia media de cada punto (10) y cuántas desviaciones típicas por encima de la media hacen falta para llamarlo ruido (3). |
| Puntos bajos: *Celda* y *Bajada mínima (m)* | Lado de la celda (10 m) y cuántos metros por debajo del resto de su celda y de las vecinas debe quedar el punto más bajo para ser ruido (3 m). |
| Suelo: método | *Kraus y Pfeifer (iterativo)*, *MCC (curvatura multiescala)*, *CSF (simulación de tela)*, *PMF (morfológico progresivo)*, *SMRF (morfológico simple)*, *Axelsson (TIN progresivo)* o *Clase 2 existente* (no busca suelo: usa el que trae la nube). Véase *Suelo (clase 2)*. |
| Kraus y Pfeifer | *Celda del filtro* (tamaño de las superficies intermedias, 5 m), *Iteraciones* (5). Los parámetros de la función de peso se dan por la línea de comandos. |
| MCC | *Espaciado (s)* (celda del dominio de escala, aproximadamente el espaciado de los puntos, 1,5 m) y *Umbral de curvatura (t)* (0,3 m). |
| CSF | *Resolución de la tela* (distancia entre partículas, 0,5 m), *Rigidez* (de 1, terreno abrupto, a 3, llano) y *Umbral* (altura sobre la tela hasta la que un punto es suelo, 0,5 m). |
| PMF | *Ventana máxima* (m) y *Pendiente* del terreno que tolera. |
| SMRF | *Celda*, *Ventana máxima (radio)* (mayor que el edificio más grande), *Pendiente máxima del terreno*, *Umbral de altura* y *Factor por pendiente* (lo que se suma al umbral por unidad de pendiente). |
| Axelsson | *Celda de las semillas* (mayor que el edificio más grande), *Ángulo de iteración (°)*, *Distancia de iteración (m)* y *Tolerancia llana (m)* (cerca del plano de un triángulo es suelo sea cual sea el ángulo). |
| Edificios: *Clasificar edificios (6) y vegetación alta (5)* | Quita los tejados del suelo y clasifica lo que está sobre él: edificios (6) y vegetación alta (5). |
| Edificios: *Altura mínima* | Altura sobre el terreno a partir de la cual un punto es edificio o árbol (2,5 m). |
| Edificios: *Edificio más ancho* | El mayor edificio esperado (60 m); fija la ventana con la que se separa el suelo de los tejados. |
| Edificios: *Área mínima* | La menor planta, en unidades cuadradas del mapa, que se acepta como edificio (40). |
| Carreteras (11) | Suelo liso, llano y de intensidad baja. *Intensidad máxima* (0: relativa al suelo), *Rugosidad máxima (m)* y *Pendiente máxima (°)*. |
| Agua (9) | Superficies llanas extensas de intensidad muy baja y retorno único. *Intensidad máxima* (0: relativa al suelo), *Superficie mínima (m²)* y *Desviación máxima de la cota (m)*. |
| Vegetación por alturas | Baja (3), media (4) y alta (5) según la altura sobre el suelo. *Baja hasta (m)* y *Media hasta (m)* fijan los dos cortes. |
| Cables (14) | Líneas casi horizontales altas. *Altura mínima (m)*, *Radio del entorno (m, 0 = según la densidad)* y *Linealidad mínima (0–1)*. |
| Postes y torres (15) | Estructuras verticales estrechas y aisladas. *Altura mínima (m)*, *Distancia de unión (m)*, *Anchura máxima (m)*, *Altura mínima de la estructura (m)* y *Cabeza de apoyo: longitud máxima (m, 0 = no)*. |

##### Pestaña Reglas

Cada regla cambia la clase de los puntos que cumplen todas sus condiciones, al final y en orden, de manera que una regla ve lo que hizo la anterior. Sirve para los estratos de vegetación (una regla por altura) y para casos que los métodos no cubren. El ruido (7 y 18) no se toca salvo que se pida en *De clases*.

Cada regla lleva una casilla *Regla N* que la activa o desactiva sin borrarla. En *Ángulo*, *Altura sobre el suelo*, *Intensidad* y cada medida de *Forma del entorno*, la casilla del nombre activa la condición; entonces se escriben el mínimo y el máximo, y las casillas *sin mínimo* y *sin máximo* dejan abierto el extremo que se marque. Una condición sin activar no filtra nada.

| Control | Qué hace |
|---|---|
| Regla N | Casilla que activa o desactiva la regla. |
| De clases | Clases de partida: una lista (1,2) o, con «~», todas menos esas (~7). Vacío: todas menos ruido. |
| Eco: *Único*, *Primero*, *Intermedio*, *Último* | Número de retorno de los puntos afectados. |
| Ángulo \|a\| de | Rango del ángulo de escaneo absoluto. |
| Altura sobre el suelo | Rango de altura de los puntos afectados (m). |
| Intensidad | Rango de intensidad. |
| Forma del entorno | Rangos de *Pendiente*, *Planaridad*, *Linealidad*, *Esfericidad*, *Rugosidad* y *Vecinos*, calculados con los vecinos que caen dentro del *Radio*. |
| A la clase | Clase que reciben los puntos que cumplen todo. |
| Añadir regla, Quitar la última | Añade o quita una regla; las reglas se ejecutan en el orden de la lista. |

##### Pestaña Teselas y rendimiento

| Control | Qué hace |
|---|---|
| Tamaño de tesela | Lado (m) de las teselas en que se divide cada hoja para clasificarla en paralelo (250 por defecto). |
| Búfer | Margen (m) que se lee alrededor de cada tesela para que sus bordes salgan como saldrían de toda la hoja (30 m). |
| Hilos (0 = todos) | Núcleos que se usan; 0 es todos. |

##### Receta y formato

*Guardar receta…* escribe esta clasificación en un archivo de texto (se aplica otra vez con *Cargar receta…* o con `hipso classify --recipe`); si la ventana tiene algún parámetro sin opción equivalente en la línea de comandos, el programa lo avisa y ese parámetro vuelve a su valor por defecto al cargarla. *Formato de salida* ofrece LAS o LAZ, y la variante «más rápido y ligero en procesos muy grandes».

Todas las opciones equivalentes de la línea de comandos, con sus valores por defecto, están en *Referencia de herramientas*, orden `hipso classify`.

##### Asignar proyección

Da a una nube sin sistema de coordenadas el de otra nube o un código EPSG, sin tocar los puntos, solo la cabecera. Se usa cuando el archivo no declara el suyo (el aviso aparece en *Información*). Método: apartado 7.1, *Asignar proyección*.

| Control | Qué hace |
|---|---|
| Lista de nubes | Indica con ✔ las nubes cargadas que ya tienen sistema de coordenadas y con ✖ las que no. |
| Copiar de otra nube | Toma el sistema de coordenadas de una nube que lo tiene. |
| Código EPSG | Escribe el código de un sistema, por ejemplo 25830. |
| Reemplazar también el de las nubes que ya lo tienen | Por defecto solo se asigna a las nubes sin sistema; marcada, sustituye también el existente. |

Se escribe una copia nueva (`…_crs`) y los puntos no cambian: solo cambia la cabecera. La orden es `hipso crs`.

##### Exportar puntos

Saca los puntos a otro formato: LAZ (por defecto), LAS, texto con las columnas que se elijan, shapefile 3D, COPC o escena de Gaussian Splatting, con filtro por clases, uno de cada *n* puntos y, si se marca *Normalizar*, alturas sobre el suelo. Con puntos seleccionados, exporta solo la selección. Método: apartado 7.1, *Exportar puntos*.

| Control | Qué hace |
|---|---|
| Formato | *LAZ*, *LAS*, *Texto (ASCII)*, *Shapefile 3D*, *COPC* o *Gaussian Splatting* (apartado *Convertir una nube de puntos en escena*, capítulo 5). |
| Salida | Nombre del archivo (o carpeta, con varias nubes); vacío, junto a cada nube. |
| Normalizar | Exporta alturas sobre el suelo: a la cota de cada punto se le resta la del MDT de su nube. Sin MDT elegido, se usa el último calculado para cada nube, y los puntos fuera del MDT no se exportan. |
| Columnas | En el texto, qué columnas se escriben y en qué orden (x, y, z, intensidad, retorno, número de retornos, clase, fuente, rojo, verde y azul). |
| Separador | Coma, tabulador, espacio o punto y coma. |
| Línea de cabecera | Escribe los nombres de las columnas en la primera línea. |
| Decimales | Decimales de las coordenadas del texto. |
| Un punto de cada | Conserva un punto de cada tantos. |
| Clases | Qué clases se exportan (2,5 o ~7,18); vacío, todas. La ventana no ofrece filtro por retorno ni por cota: están en la orden `hipso export` (`--returns`, `--zmin`, `--zmax`). |

La orden es `hipso export` (y `hipso copc` para el formato COPC); con la extensión `.splat` en la salida escribe una escena de Gaussian Splatting.

##### Recortar con polígonos

Recorta las nubes con una capa de polígonos: una nube por polígono, o una sola ajustada al perímetro de todos, con búfer opcional. Método: apartado 7.1, *Recortar con polígonos*.

| Control | Qué hace |
|---|---|
| Capa de polígonos | Un archivo, o una de las capas ya cargadas. |
| Una nube por cada polígono | Escribe un archivo por polígono. |
| Una sola nube ajustada al perímetro de todos | Escribe un archivo con los puntos de todos los polígonos. |
| Campo con el nombre de cada archivo | Campo cuyo valor nombra el archivo de cada polígono; vacío, el número del polígono. |
| Búfer sobre el perímetro (m) | Zona de seguridad alrededor del borde; con un valor negativo, estrecha el recorte. |
| Un punto va solo al primer polígono que lo contiene | Evita que un punto se repita cuando los polígonos se solapan. |

Se escribe una copia nueva (`…_recorte…`) y la original no cambia. La orden es `hipso clip`.

##### Adelgazar nube

Reduce la densidad sin cambiar la extensión, para igualar nubes de coberturas distintas o aligerar las demasiado densas. Método: apartado 7.1, *Adelgazar nube*.

| Control | Qué hace |
|---|---|
| Método | *Densidad objetivo* (al azar hasta unos puntos por m²), *Un punto por celda* (el más cercano al centro, el más bajo, el más alto o el de un percentil de la elevación), *Celdas 3D* (conserva paredes y pendientes), *Conservar un punto de cada n*, *Eliminar un punto de cada n* o *Muestreo al azar (fracción)*. |
| Puntos por m² que quedan | Con la densidad objetivo. Una nube que ya es menos densa se deja como está. |
| Celda (m) | Lado de la celda en los métodos por celda. |
| Percentil | Del 0 al 100 (50 es la mediana) en el método por percentil. |
| Celda horizontal y vertical (m) | Tamaño del vóxel en las celdas 3D. |
| n | Cada cuántos puntos se conserva o se quita uno. |
| Fracción que se conserva (0–1) | En el muestreo al azar. |
| Semilla | Misma semilla, mismo resultado, en los métodos al azar. |

Se escribe una copia nueva por hoja (`…_delgada_…`). La orden es `hipso thin`.

##### Alturas sobre suelo

Calcula la altura de cada punto sobre el suelo. Método: apartado 7.1, *Alturas sobre suelo*.

| Control | Qué hace |
|---|---|
| Guardar la altura como atributo «HeightAboveGround» y conservar las cotas | La nube sigue con sus cotas y gana un atributo con la altura sobre el suelo. |
| Poner la altura en lugar de la cota (nube normalizada) | Sustituye la cota por la altura sobre el suelo. |
| Celda del suelo (m) | Tamaño de la superficie de suelo (0,5 m por defecto). |
| Clase del suelo | Clase de los puntos que forman el suelo (2). |

Un TIN de los puntos de suelo da el suelo bajo cada punto, de modo que no hace falta un MDT aparte. La orden es `hipso hag`. El informe dice cuántos puntos han quedado sin altura y si ha sido necesario agrandar la celda.

El informe dice cuántos puntos se han quedado sin altura por no tener suelo debajo y, si la superficie de suelo no cabía en memoria con la celda pedida, la celda que se ha usado en su lugar.

##### Propagar clase

Copia la clase de una nube de referencia, ya clasificada, a los puntos de otra más densa. Método: apartado 7.1, *Propagar clase*.

| Control | Qué hace |
|---|---|
| Nube de referencia | La nube clasificada de la que se toma la clase. |
| Radio de búsqueda (m) | Distancia máxima a la que un punto de referencia da su clase (1 m por defecto). |
| Clases que se propagan | Clases de la referencia que cuentan, por ejemplo `2,5-6`. Vacío: todas. |
| Medir solo en planta (sin la cota) | Mide la distancia solo con X e Y. |

Escribe una copia nueva (`…_propagada`). La orden es `hipso propagate-class`.

##### Editar con capas

Borra, retiene o reclasifica los puntos que caen dentro de polígonos o cerca de líneas de una capa. Método: apartado 7.1, *Editar con capas*.

| Control | Qué hace |
|---|---|
| Región | De dónde salen los puntos que se editan: *A menos de una distancia de unas líneas*, *Dentro de unos polígonos (o parcelas)* o *En toda la nube (solo por clase y cota)*. |
| Capa | La capa vectorial (de un archivo o de las capas cargadas). |
| Distancia a cada lado (m) | Con líneas, el ancho de la banda a cada lado. |
| Radio si son puntos de parcela (m) | Con puntos, el radio del círculo que se toma alrededor de cada uno. |
| Elegir en cambio lo que queda fuera | Invierte la región. |
| Solo estas clases | Clases que se editan, por ejemplo `2,5` o `~7,18` (todas menos la 7 y la 18). Vacío: todas. |
| Limitar por cota | Cota mínima y máxima (m) de los puntos que se editan. |
| Acción | Pasar los puntos elegidos a una clase, borrarlos o retenerlos (siguen en el archivo, marcados como *withheld*). |

Escribe una copia nueva (`…_editada`). La orden es `hipso edit`.

##### Quitar duplicados

Elimina los puntos repetidos y escribe una nube nueva. Método: apartado 7.1, *Quitar duplicados*.

Quita los puntos que están en el mismo sitio (X, Y y Z iguales). Las casillas añaden atributos que también deben coincidir para que dos puntos cuenten como repetidos.

| Control | Qué hace |
|---|---|
| Misma clase, Mismo tiempo GPS, Misma intensidad | Exigen que coincidan además esos atributos. |
| Mismo número de retorno, Mismo número de retornos | Exigen que coincida el retorno y el total de retornos. |
| Mismo ID de fuente (pasada) | Exige que sean de la misma pasada. |
| Quitar todas las copias | Sin marcar, se deja un punto de cada grupo; marcada, se quitan todos. |

La orden es `hipso dedup`.

##### Colorear con imagen

Da a cada punto el color del píxel de una imagen del mismo sitio, normalmente una ortofoto. Método: apartado 7.1, *Colorear con imagen*.

| Control | Qué hace |
|---|---|
| Imagen | Ortofoto (`.tif` o `.jp2`), en el mismo sistema de coordenadas que la nube. |
| Bandas: rojo, verde y azul | Qué banda de la imagen da cada color (1, 2 y 3 por defecto). |
| Los puntos fuera de la imagen conservan su color | Si no se marca, quedan en negro. |

Los valores de la imagen se escalan a los de la nube también cuando van de 0 a 1 (números decimales) o de 0 a 255, que de otro modo dejarían los puntos prácticamente negros, y el informe dice la escala aplicada.

Una nube sin color (formatos 0, 1 y 6) se guarda en formato 7. Si la nube es de formato 8 y la imagen tiene banda de infrarrojo cercano, también se asigna. La orden es `hipso colorize`.

##### Normalizar intensidad

Corrige la intensidad por la distancia al escáner (Höfle y Pfeifer, 2007), de manera que la misma superficie tenga el mismo valor en el borde de una pasada que en el centro. Método: apartado 7.1, *Normalizar intensidad*.

| Control | Qué hace |
|---|---|
| Trayectoria del vuelo | Archivo de texto («tiempo x y z», con el tiempo GPS de la nube): es lo más exacto, porque da la distancia real al escáner de cada punto. |
| Altura de vuelo constante y ángulo de escaneo | Alternativa cuando no hay trayectoria: se estima la distancia con la altitud del vuelo y el ángulo de cada punto. |
| Altitud del vuelo (m) | Con la alternativa anterior, en el mismo sistema de alturas que la nube. |
| Exponente a | 2 para suelo y copas, en torno a 3 para cables y bordes. |
| Distancia de referencia R_ref (m) | Distancia a la que se normaliza; 0 es la media de la nube. |

Cada intensidad se multiplica por (R / R_ref)^a (Höfle y Pfeifer, 2007). La orden es `hipso intensity`.

##### Imagen de intensidad

Genera, por cada nube, un GeoTIFF en tonos de gris con la intensidad media por celda, útil como fondo para digitalizar. Método: apartado 7.1, *Imagen de intensidad*.

| Control | Qué hace |
|---|---|
| Celda de la imagen (m) | Tamaño del píxel; el botón *Celda automática* pone tres veces la separación media de los puntos. Entre 2 y 4 veces deja pocas celdas vacías y conserva el detalle. |
| Rellenar huecos de hasta (celdas) | Las celdas sin puntos se rellenan con la media de sus vecinas hasta ese número de celdas; los huecos mayores quedan vacíos y transparentes. |
| Retornos | Un campo de texto (F primeros y únicos, L últimos, A todos, o números como 1,2) con los atajos *Primeros*, *Últimos* y *Todos*. |
| Clases | Un campo de texto (2,5 o ~7,18; vacío, todas menos el ruido) con los atajos *Todas*, *Suelo*, *Vegetación* y *Edificios*. |
| Unir las hojas en un mosaico | Escribe además un mosaico con todas las hojas. |

Se escribe un GeoTIFF por nube con la intensidad media por celda, en el sistema de la nube y como imagen de 8 bits. La intensidad se corrige antes por el ángulo de escaneo (la señal cae con el cuadrado de la distancia al sensor, de modo que los bordes de pasada salen oscuros), y una sola escala de tonos (del percentil 2 al 98) sirve a todas las hojas, de modo que se unen sin saltos. La imagen se recorta a los datos y los huecos mayores quedan transparentes.

#### LiDAR → Calidad

El grupo reúne *Comparar nubes* y *Ajustar nubes*, y a continuación *Entre pasadas*, *Líneas de vuelo*, *Densidad de Voronoi*, *Unir nubes* y *Validar MDT*.

##### Comparar nubes

Escribe los puntos de una nube que están a más de una distancia de todos los de otra de referencia, y da la distancia media, el RMS y la compleción. Detecta cambios de toda índole o crecimiento de la vegetación entre dos vuelos. Método: apartado 7.3, *Comparar nubes*.

| Control | Qué hace |
|---|---|
| Nube de referencia | La nube con la que se compara la cargada. |
| Distancia mínima de cambio (m) | Un punto cuenta como cambiado si está a más de esta distancia de todos los de la referencia (0,5). |
| Vecinos cambiados que necesita un punto | Los puntos de cambio aislados se descartan: cada uno necesita este número de vecinos también cambiados (3). |

Escribe los puntos que han cambiado y da la distancia media, el RMS y la compleción. La orden es `hipso compare`.

##### Ajustar nubes

Mueve una nube para que encaje con otra de referencia mediante el punto más cercano iterativo (ICP), solo desplazando o desplazando y girando. Resuelve vuelos del mismo sitio con un desfase sistemático. Método: apartado 7.3, *Ajustar nubes*.

| Control | Qué hace |
|---|---|
| Nube de referencia | La nube sobre la que se ajusta la cargada. Puede quedar vacía si se dan puntos de control. |
| Puntos de control (tabla) | Tabla (*CSV*, *TXT* o *XLSX*) con las columnas `x`, `y`, `z` (donde están los puntos en la nube cargada) y `x_ref`, `y_ref`, `z_ref` (donde deben quedar). Hacen falta al menos tres, no alineados. |
| Ajustar también la escala con los puntos de control | Además del giro y el desplazamiento, calcula un factor de escala único. |
| Adelgazar para calcular (m) | Separación de los puntos que se usan para hallar el movimiento (1 m por defecto); más grande es más rápido. |
| Distancia horizontal máxima (m) y vertical máxima (m) | Un punto solo se empareja con otro de la referencia dentro de estas distancias. |
| Iteraciones máximas | Tope de iteraciones del ajuste. |
| Parar con distancia media menor de (m) | El ajuste termina cuando el movimiento baja de este valor. |
| Solo desplazar (sin girar) | El ajuste solo traslada. |
| Punto a plano | Mide la distancia al plano tangente del punto de referencia: mejor en superficies y converge antes. |
| Pares que se usan, los más cercanos (%) | Descarta los pares más lejanos para que los valores atípicos no desvíen el ajuste. |

Usa los últimos retornos de ambas nubes y escribe una copia (`…_ajustada`). Con puntos de control y sin nube de referencia, solo aplica el movimiento que dan los puntos: sirve para georreferenciar una nube local. La orden es `hipso fit`.

##### Entre pasadas

Produce un ráster con la diferencia de altura entre pasadas de vuelo y el porcentaje de celdas por encima de 8 y 16 cm. Es un control de calidad que debe hacerse antes de modelar. Método: apartado 7.3, *Entre pasadas*.

| Control | Qué hace |
|---|---|
| Celda (m) | Tamaño de la celda en la que se comparan las pasadas. |
| Retornos | *Últimos y únicos* (por defecto), *Todos* o *Solo únicos*. |
| Cada nube cargada es una pasada | Usa cada archivo como una pasada, en lugar del ID de fuente. |
| Las pasadas salen de los huecos en el tiempo GPS, mayores de (s) | Útil cuando el ID de fuente no distingue las pasadas (todos los puntos con el mismo valor). |

Guarda un ráster (`…_pasadas`) con la mayor diferencia de elevación media entre las pasadas que cubren cada celda, y da el porcentaje de celdas por encima de 8 y 16 cm. La orden es `hipso swath`.

##### Líneas de vuelo

Encuentra las líneas de vuelo de una nube aérea a partir de los huecos del tiempo GPS, y escribe una tabla y los contornos de cada una. Método: apartado 7.3, *Líneas de vuelo*.

| Control | Qué hace |
|---|---|
| Hueco que separa dos líneas (s) | El tiempo GPS sin puntos a partir del cual se corta una línea (30 s por defecto). |
| Puntos mínimos de una línea | Un tramo con menos puntos no es una línea (1 000). |
| Escribir el número de línea en | *ninguna parte*, *ID de fuente* (hasta 65 535) o *dato de usuario* (hasta 255). |
| Capa de polígonos con el contorno de cada línea | Escribe una capa con la huella de cada línea. |
| Tabla de las líneas (CSV) | Escribe la tabla con inicio, fin, duración, puntos, caja y ángulo medio de cada línea. |

La orden es `hipso flightlines`.

##### Densidad de Voronoi

Densidad de puntos por celda de Voronoi en lugar de por cuadrícula. Método: apartado 7.3, *Densidad de Voronoi*.

| Control | Qué hace |
|---|---|
| Celda del ráster (m) | Tamaño del ráster de salida (5 m por defecto). |
| Umbral (puntos/m²) | Densidad mínima que debe tener una celda para cumplir (8 por defecto). |
| Hueco de datos: celda de Voronoi mayor que (m²) | Una celda de Voronoi mayor que esta superficie se considera un hueco de datos (agua, tejados sin retorno) y no cuenta para la densidad; su área se da aparte (100 por defecto). |
| Retornos | Un campo de texto con F primeros y únicos (los pulsos, por defecto), L últimos, A todos o los números de retorno, y los atajos *Primeros*, *Últimos*, *Todos* y *1.° y 2.°*. |
| Clases | Un campo de texto con una lista como 2,5 o, con «~», todas menos esas; vacío deja fuera el ruido (7 y 18) y los puntos retenidos. Atajos: *Todas*, *Suelo*, *Vegetación* y *Edificios*. |
| Ráster de cumple / no cumple | Escribe el ráster que marca qué celdas alcanzan el umbral. |
| Tabla (CSV) | Escribe la tabla de resultados. |

La orden es `hipso voronoi-density`.

##### Unir nubes

Une dos o más nubes en una nueva (`…_unida`) y decide qué hacer con los puntos duplicados. Método: apartado 7.3, *Unir nubes*.

| Control | Qué hace |
|---|---|
| Lista de nubes | Una casilla por cada nube cargada; se unen las marcadas. Hacen falta dos o más: con menos, *Ejecutar* queda desactivado. |
| Puntos duplicados | *Mantenerlos* (no se buscan), *Marcarlos como retenidos* (queda uno de cada grupo sin marcar) o *Eliminarlos* (queda un punto de cada grupo). |
| También deben coincidir | Casillas de clase, tiempo GPS, intensidad, número de retorno, número de retornos e ID de fuente, además de x, y, z iguales. |

La orden es `hipso merge-clouds`.

##### Validar MDT

Mide la exactitud vertical de un MDT con puntos de control del suelo. Método: apartado 7.3, *Validar MDT*.

| Control | Qué hace |
|---|---|
| MDT | El modelo que se valida, de un archivo o de las capas cargadas. |
| Puntos de control | Una nube (se usan sus puntos de la clase de suelo), una capa de puntos con un campo de cota o una tabla con las columnas X, Y y Z. |
| Clase de suelo | La clase de la nube que hace de referencia (2 por defecto). |
| Campo de la cota, Columna X, Columna Y | Los campos de una capa o de una tabla; si no se eligen, se buscan los llamados z, cota o elev, y x, y. |
| Lectura del MDT | *bilinear* (por defecto, interpola entre las cuatro celdas más cercanas) o *nearest* (la celda que contiene el punto). |
| Error máximo (m) | Descarta los puntos con un error absoluto mayor, que suelen ser puntos de control mal puestos. |
| Errores como capa de puntos | Escribe también una capa con el error de cada punto, para verlo en el mapa. |

La orden es `hipso dtm-validate`.

#### LiDAR → Superficies

##### MDT

Calcula el modelo digital del terreno a partir de los puntos de suelo, por promedio de las celdas, TIN o ponderación por el inverso de la distancia. Método: apartado 7.4, *MDT*.

| Control | Qué hace |
|---|---|
| Resultado | Nombre del archivo que se escribe; por defecto lleva la celda, el método y el método de suelo. |
| Celda | Tamaño de celda del MDT (m; 1 por defecto). |
| Método | *Triangulación (TIN)*: superficie continua, el mejor equilibrio; *Ponderado por distancia (IDW)*: suave y rápido; *Media por celda*: la más rápida, en una sola pasada. |
| Suelo | *Clase 2 que trae la nube* (por defecto), o un método que vuelve a buscar el suelo solo para este MDT (*Kraus y Pfeifer*, *MCC*, *CSF*, *PMF*, *SMRF* o *Axelsson*), con los mismos parámetros que *Clasificar*. Sirve para probar varios modelos con distinta clasificación; no modifica la nube. |
| Suavizado (m, 0 = sin suavizar) | Ventana con la que se suaviza el MDT, con *Media*, *Mediana* o *Gauss*. |
| Líneas de rotura | Capa de líneas (bordes de camino, taludes, cunetas, orillas) que el MDT sigue en lugar de redondear. Con cotas (PolylineZ) fijan la altura; sin cotas, toman el suelo más bajo junto a ellas. Solo con TIN o IDW. |
| Hojas vecinas hasta (m, 0 = cada hoja sola) | Calcula cada hoja con las que tiene a esa distancia y se queda solo con lo suyo: sin costura en los bordes, a costa de leer también las vecinas. |
| Hacer además un mosaico con todas las hojas | Escribe también un mosaico de los MDT de las hojas. |

La orden es `hipso dtm`.

##### MDS / CHM

Calcula el modelo digital de superficie y el modelo de alturas de la vegetación (el CHM, la altura de lo más alto sobre el terreno en cada celda, tanto de árboles como de arbustos o cultivos), con el método del punto más alto o la pila de TIN sin picos. Método: apartado 7.4, *MDS / CHM*.

| Control | Qué hace |
|---|---|
| Restar el MDT (altura sobre el suelo, CHM) | Marcada, resta el MDT y sale la altura sobre el suelo (CHM); sin marcar, la elevación absoluta (MDS). Cada hoja usa el último MDT hecho con ella, y si falta, se hace el MDS y el programa avisa de que hay que calcular antes el MDT. |
| Celda | Tamaño de celda (m; 1 por defecto). |
| Método | *Triangulación (TIN) de los puntos más altos*: superficie continua; *Máximo por celda*: el más rápido, en una sola pasada; *Ponderado por distancia (IDW) de los puntos más altos*; *Sin huecos (pit-free, Khosravipour et al., 2014)*, que trabaja con alturas sobre el suelo y por eso necesita el MDT. |
| Arista máxima | Con el método sin huecos, el mayor lado de triángulo que se admite. |
| Rellenar celdas vacías | Rellena las celdas sin puntos con las vecinas. |
| Suavizado (m) | Ventana de suavizado, con *Media*, *Mediana* o *Gauss*. |
| Hacer además un mosaico con todas las hojas | Escribe también un mosaico de las hojas. |

Las órdenes son `hipso chm` y `hipso dsm`.

##### Cambio de la cubierta vegetal

Compara los CHM de dos fechas y mide la pérdida y la ganancia de altura y de cubierta vegetal. Método: apartado 7.4, *Cambio de la cubierta vegetal*.

| Control | Qué hace |
|---|---|
| CHM de la primera y de la segunda fecha | Los dos modelos de alturas, que deben coincidir celda a celda (*Ráster → Igualar rásteres*). |
| Años entre fechas | Opcional, para las tasas anuales. |
| Cambio mínimo | Un cambio de altura menor que este valor es ruido (1 m). |
| Cubierta desde | Altura a partir de la cual una celda cuenta como cubierta vegetal (2 m). |
| Mancha mínima de pérdida (celdas) | Las manchas de cubierta perdida menores no se comunican (10). |
| Unidades de gestión | Opcional: capa para resumir por unidad, con *Campo del nombre*. |
| Emparejar los individuos de las dos fechas y medir su crecimiento | Detecta los árboles de las dos fechas y los empareja; con *Altura mínima*, *Ventana a + b·h*, *Suavizar* y *Mismo individuo si dista menos de*. |
| Salida | Manchas (shp), manchas (csv) y base del nombre. |

La orden es `hipso change`.

#### LiDAR → ALS

##### Extraer muestras

Corta las nubes por unidades de muestreo (generadas, dibujadas o de un archivo) y calcula sus métricas. Método: apartado 7.5, *Extraer muestras*.

La ventana se divide en dos partes, *1 · De dónde salen las unidades de muestreo* y *2 · Qué se obtiene*.

##### De dónde salen las unidades de muestreo

| Control | Qué hace |
|---|---|
| Archivo vectorial | Usa un archivo: polígonos (se usan tal cual) o puntos con el centro de cada unidad, cuya forma y tamaño se dan abajo. |
| Generarlas (muestreo) | Las crea el programa, al azar o en malla, y guarda su ubicación como capa vectorial. |
| AOI dibujadas | Usa los polígonos de las capas vectoriales de polígonos que están visibles (el número entre paréntesis dice cuántos hay), por ejemplo una capa creada con *Nueva capa* y dibujada con *Dibujar* en el panel *Edición*. |
| Forma | *Circular* o *Cuadrada / rectangular*. |
| Campo con el número de unidad de muestreo | Campo que nombra cada unidad. |
| Campo con el lado X, lado Y, o lado fijo (m) | Cómo se da el tamaño de las unidades cuadradas o rectangulares cuando las regiones son puntos. |
| Campo con el radio, o radio fijo (m) | Ídem para las circulares. |
| Solo las unidades de muestreo con CAMPO=VALOR | Filtra las regiones por el valor de un campo. |
| Partir las multipartes | Una unidad por cada parte, nombradas nombre_p1, nombre_p2… |
| Lado (m), Radio (m) | Tamaño de las unidades generadas (el radio fijo parte de 11,28 m, un círculo de 400 m²). |
| Aleatorio | Número de unidades, *Distancia mínima entre centros* (0: el doble del tamaño) y *Semilla* (la misma semilla da las mismas unidades). |
| Sistemático (malla regular) | *Separación en X* y *en Y* (m) entre centros. |
| Limitar a los polígonos de | Las unidades generadas se quedan dentro de estos polígonos (un rodal, por ejemplo). |

Con varias hojas, las unidades generadas solo se colocan donde hay hojas, porque el rectángulo que las envuelve tiene huecos y una unidad caída en ellos saldría sin puntos y sin métricas. Una unidad se admite cuando sus cuatro esquinas caen dentro de alguna hoja.

*Archivo vectorial* admite también una lista de texto (`.csv` o `.txt`) con una unidad por línea, en una de estas formas: `x y`, `x y radio` o `minx miny maxx maxy`, con un nombre delante si se quiere. Los campos se separan con comas, puntos y comas, tabuladores o espacios. Una primera línea sin ningún número se toma como cabecera, y las líneas que empiezan por `#` son comentarios. La coma decimal solo se admite cuando los campos se separan con punto y coma o con tabulador, ya que en los demás casos no se puede saber si la coma es decimal o separa campos. Cualquier línea que no se entienda es un error que dice su número, y lo es precisamente porque saltarla recortaría menos zonas de las pedidas sin que nadie lo viera.

##### Qué se obtiene

| Control | Qué hace |
|---|---|
| Capa vectorial con las unidades de muestreo y sus métricas | Escribe la capa de unidades con sus métricas, en el *Formato de salida* *Vectorial (GeoPackage)* y/o *CSV*. |
| Nubes recortadas | *ninguna*, *una por unidad de muestreo* o *una con todas*. |
| Opciones de métricas | Qué puntos cuentan, sobre qué alturas se miden y qué grupos de métricas se calculan. Son las mismas que las de *Métricas por celda* y se describen en el apartado *Opciones de métricas* de más abajo. |
| Filtros y opciones | Sección plegable con la opción siguiente. |
| Puntos en el solape de dos unidades | Se cuentan en todas las que los contienen, o se asignan solo a la primera. |
| Zonas sin puntos | El informe avisa de las unidades en las que no ha caído ningún punto, que por ello no tienen estadísticos, y nombra las diez primeras. |
| Métricas: todas | Sección plegable. Todas, o las que se marquen en el selector (con buscador, *Marcar las visibles* y *Quitar todas*). El selector ofrece las métricas de los grupos activados en *Opciones de métricas*. La tabla lleva solo las columnas marcadas en el orden en que se marcaron; el nombre, el área y la fecha de captura van siempre. |

La orden es `hipso clip`.

##### Opciones de métricas

Bloque común de *Métricas por celda* y de *Extraer muestras*. Las muestras con que se ajusta un modelo de transición y las celdas con que se hace su mapa tienen que medirse igual, y por eso las dos herramientas ofrecen estas opciones y las comparten.

| Control | Qué hace |
|---|---|
| Copiar opciones de… | Rellena todo el bloque con las opciones de otra salida de métricas (una tabla de muestras o de celdas, una capa o un ráster). Sirve para calcular las celdas igual que unas muestras ya hechas, o al revés. La orden equivalente es `--same-as SALIDA`. |
| Clases, Retornos | Qué puntos cuentan (2,5 o ~7,18; F, L, A o números). |
| Z mín, Z máx | Rango de elevación (o de altura, si se normaliza) de los puntos que cuentan. |
| Altura mínima | Solo cuentan los puntos por encima de esta altura. Vacío: todos, suelo incluido, en las celdas y en las muestras. |
| Contar también el ruido | Por defecto el ruido (clases 7 y 18) y los puntos retenidos no cuentan, ni en las celdas ni en las muestras. |
| Alturas | *Sobre el suelo* (cada nube menos su MDT, recomendado), *La nube ya trae alturas sobre el suelo* o *Cotas originales*. Solo con la primera hace falta el MDT de cada nube. |
| Altura de corte (cobertura) | Altura a partir de la cual un retorno cuenta para las métricas de cobertura (2 m). |
| Intensidad (_intensity) | Solo en *Métricas por celda*: escribe además un archivo con las métricas de la intensidad. Las muestras llevan siempre las de intensidad. |
| Estratos de altura y de intensidad (_strata) | Escribe además las métricas por estratos. Desactivado por defecto. |
| Estructura (_estructura) | Escribe además la fracción de huecos, el índice de área foliar, la diversidad de alturas del follaje, la complejidad vertical y la altura de la base de la copa. Desactivado por defecto. |
| Capa del perfil, Altura del perfil, Hueco bajo, Extinción k, Base de copa sobre, proporción | Parámetros de las métricas de estructura: el grosor de las capas del perfil, la altura bajo la que se cuenta como hueco (1 m), el coeficiente de extinción del índice foliar (0,5) y el suelo (2 m) y la proporción (10 %) con los que se busca la base de la copa. |
| Vóxeles (_voxel) | Escribe además las métricas de *Métricas de vóxeles* (relleno, altura máxima y media, entropía, huecos y LAI), calculadas por celda o por muestra con las capas de altura que se indiquen: *Grosor de capa*, *Altura máxima*, *Suelo bajo* y *Extinción k*. Desactivado por defecto. |
| Árboles (tabla de «Métricas por árbol») | Añade la densidad de árboles, las alturas media, dominante y máxima, la base, la proporción y el área de copa, la cobertura de copa, el volumen de copa por hectárea y el DAP medio de los árboles cuya cima cae en cada celda o muestra. Se usa la misma tabla en las dos herramientas. |

Cada salida de métricas guarda su *receta*, las opciones con que se calculó. Va dentro del archivo en un GeoPackage (en los metadatos de la capa) y en un GeoTIFF (como metadato del conjunto de datos, con el nombre `HIPSO_RECETA`), y en un archivo `<salida>_receta.json` al lado en una tabla CSV o un shapefile. Las tablas de un grupo (`_strata`, `_estructura`, `_voxel`…) comparten la de su tabla de elevación.

##### Métricas por celda

Métricas de altura y densidad de la vegetación por celda. Método: apartado 7.5, *Métricas por celda*.

| Control | Qué hace |
|---|---|
| Formato de salida | *Ráster multibanda (GeoTIFF)* (una banda por métrica, para llevarlas a un modelo de aprendizaje automático), *Vectorial (GeoPackage)* (marcado por defecto) y *CSV*. Se pueden marcar los que se quiera y salen todos de una sola lectura de la nube. |
| Celda | Lado de las celdas en las que se calculan las métricas (15 m por defecto). |
| Opciones de métricas | Qué puntos cuentan, sobre qué alturas se miden y qué grupos de métricas se calculan. Son las mismas que las de *Extraer muestras* y se describen en el apartado *Opciones de métricas* de más abajo. |
| Memoria máxima (MB) | Memoria que se dedica a las alturas de los puntos (512 MB por defecto); las nubes mayores requieren más pasadas. |

Con alturas sobre el suelo y sin MDT para las hojas, el programa avisa de que hay que calcularlo antes. La orden es `hipso metrics`.

Con *Ráster multibanda (GeoTIFF)*, o con `--raster` (también basta una salida `.tif`; con `--format` se escriben además la capa o la tabla), se escribe un GeoTIFF de celdas del tamaño elegido en el que cada píxel es una celda y cada banda una métrica. El nombre de la métrica es la descripción de la banda, de modo que GDAL, QGIS o `rasterio` lo muestran sin tablas aparte, y las celdas sin métricas valen −9999 (el valor de «sin datos» del archivo). Como con la capa vectorial, cada grupo va en su propio archivo: `<nombre>.tif` para la elevación y, si se piden, `<nombre>_intensity.tif`, `<nombre>_strata.tif` y `<nombre>_estructura.tif`. Así ninguno lleva demasiadas bandas (con los valores por defecto, la elevación tiene 67, la intensidad 34, los estratos 110 y la estructura 6), y cada uno entra en un modelo por separado o se apila con los demás. Es el formato que espera un modelo de aprendizaje automático: se apila con otros rásteres alineados (el CHM, el terreno, una imagen) y se lee como una matriz de celdas por variables. Con muchas métricas y celdas pequeñas el archivo crece deprisa: una celda de 15 m sobre una hoja de 2 × 2 km da unos 18 000 píxeles y, con las 67 métricas de elevación, unos 5 MB antes de comprimir.

##### Modelos de transición

Relaciona una variable medida en campo (volumen, biomasa, área basimétrica…) con las métricas LiDAR de las mismas unidades de muestreo, para estimarla en toda la superficie, y valida el modelo por validación cruzada. Método: apartado 7.5, *Modelos de transición*.

| Control | Qué hace |
|---|---|
| Capa o tabla de unidades de muestreo | La capa que da *Extraer muestras* (modo solo métricas): un polígono por unidad con sus métricas. Puede estar ya cargada. |
| Datos de campo | Excel o CSV con una fila por unidad de muestreo; su nombre debe coincidir con el de la unidad. |
| Muestra en métricas, en campo | Columnas que nombran la unidad en cada tabla. |
| Variable a estimar | Columna de la tabla de campo que se estima. |
| Tipo de modelo | *Lineal* (por defecto), *Bosque aleatorio* o *Boosting*. Los dos últimos son una alternativa de ajuste: usan las mismas métricas y dan el mismo informe, la misma tabla de unidades y el mismo mapa, pero sin intervalos ni coeficientes. Con ellos desaparecen la transformación y la elección de variables. |
| Transformación | Ninguna, logaritmo de la respuesta, o logaritmo de la respuesta y de las métricas (solo en el modelo lineal). |
| Variables del modelo | *Automático* (el programa elige las métricas) o *Elegir variables* (se marcan en una tabla). |
| Criterio | BIC (por defecto) o AICc para la elección automática. |
| Variables como mucho | Máximo de métricas del modelo (0: una por cada diez unidades, entre dos y cinco). |
| Colinealidad máxima \|r\| | Correlación máxima entre dos métricas (0,80); si se supera, se deja la más relacionada con la variable. |
| VIF máximo | Factor de inflación de la varianza máximo que se admite (5). |
| Probar también las métricas de intensidad | Las incluye entre las candidatas; la intensidad de casi todos los vuelos no está calibrada entre pasadas. |
| Elegir variables… | Analiza la normalidad de la variable y de las métricas y las muestra para marcarlas (*Sugeridas*, *Ninguna*). |
| Hacer el mapa de la variable | Estima la variable en todas las celdas, con las salidas de *Métricas por celda*: las tablas de texto (formato *CSV*) o los rásteres multibanda (*.tif*). Se da la de elevación de cada hoja, y las de intensidad, estratos, estructura y vóxel que haya junto a ella (`_intensity`, `_strata`, `_estructura`, `_voxel`) se unen solas, de modo que el modelo puede usar una métrica de cualquier grupo. Antes de ajustar se comparan las recetas de las celdas y de las unidades de muestreo: si no se calcularon igual (otras clases o retornos, otras alturas, otro corte), el proceso se detiene y dice en qué difieren. |
| Guardar también el intervalo de predicción del 95 % | Escribe la semianchura del intervalo. |
| Estimar también las celdas fuera del rango | Por defecto esas celdas quedan vacías. |
| Ajustar y validar, Gráficas | Ajusta el modelo y lo valida dejando fuera una unidad cada vez; las gráficas de diagnóstico muestran lo ajustado y los residuos. |

La orden es `hipso model`.

El botón es un menú con dos opciones: *Modelos de transición* y *Comparar modelos*.

###### Aplicación de modelos

Aplica el modelo a cada celda. Las celdas con alguna métrica fuera del rango de las unidades de muestreo quedan vacías (el modelo no ha visto nada similar; se puede desactivar), y el informe dice qué porcentaje y por qué métrica. Una variable que no puede ser negativa se deja en 0 si el modelo da un valor negativo. Opcionalmente se guarda el intervalo de predicción del 95 % (semiancho, en las unidades de la variable) en otro ráster. La suma que da el informe es una estimación con el error indicado, no un inventario. Si ninguna celda tiene todas sus métricas dentro del rango, el informe lo dice con el número de celdas que se salen por cada métrica y no escribe un mapa vacío; la causa más frecuente es que las métricas de las celdas y las de las parcelas se hayan calculado de distinta manera (véase *Puntos por encima de una altura*), y se puede forzar el cálculo con *Estimar también las celdas fuera del rango*. Si un modelo se queda sin ninguna métrica porque ninguna de las elegidas aparece en las celdas, el error lo explica y propone usar las celdas correctas o fijar las métricas.

Se usa después de *Extraer muestras* y *Métricas por celda*, con unas 30 o más unidades de muestreo medidas en campo. Con 20 unidades de muestreo o menos, la validación cruzada es muy variable y la elección automática casi siempre sobreajusta, y da mejor resultado elegir pocas métricas con sentido físico. El modelo solo vale para bosques como los de las unidades de muestreo, con el mismo tamaño de unidad de muestreo y celda, la misma densidad de puntos y fechas próximas entre el campo y el vuelo. Una posición de unidad de muestreo con errores de GPS de varios metros limita lo que cualquier modelo puede explicar.

#### Comparar modelos

Ajusta con las mismas unidades de muestreo un modelo lineal, un bosque aleatorio y un boosting, los valida igual y los ordena por error en una tabla, para decidir con cuál hacer el mapa. No hace mapa. Método: apartado 7.5, *Comparar modelos*.

| Control | Qué hace |
|---|---|
| Capa o tabla de unidades de muestreo, Datos de campo, Muestra en métricas, en campo, Variable a estimar | Como en *Modelos de transición*. |
| Comparar | Escribe la tabla (`…_comparacion.txt`) y la enseña en el registro. |

La orden es `hipso model --compare`.

##### Segmentar con CHM

Detecta los individuos y sus copas en un modelo de alturas. Método: apartado 7.5, *Segmentar con CHM*.

La ventana se organiza en cinco pasos.

| Control | Qué hace |
|---|---|
| CHM | El modelo de alturas que se segmenta, con un botón *…* para elegirlo; si la nube no tiene CHM, la ventana avisa de que hay que generarlo antes o elegir uno a mano. Con varias nubes cargadas, se segmenta el de cada una y cada hoja da su resultado. |
| Individuos (base del nombre) | Nombre de los archivos de salida. |
| Formato de salida | *Vectorial (GeoPackage)* y/o *CSV*. |
| 1 · Ventana del suavizado (m, 0 = sin suavizar) | Suaviza el CHM antes de buscar cimas, con *Media*, *Mediana* o *Gauss*. |
| 2 · Origen | *Buscar en el CHM* (máximos locales) o *Archivo de ápices (x,y)…* (cimas dadas a mano). |
| Altura mínima | Altura mínima de una cima para contarla como árbol (2 m). |
| Ventana (diámetro) = a + b·h + c·h² | Diámetro de la ventana de búsqueda de cimas como función de la altura (b = c = 0: fija); *Circular* o *Cuadrada*. |
| 3 · Copas: método | *Dalponte y Coomes 2016* (crecimiento de regiones), *Silva et al. 2016* (Voronoi acotado por altura) o *Cuencas (watershed)*. |
| th_seed, th_cr, max_cr | Dalponte: proporción de la altura de la cima y de la altura media de la copa por encima de la cual un píxel se une, y alcance de la copa en píxeles. |
| max_cr_factor, exclusión | Silva: radio de la copa como proporción de la altura, y proporción de la altura por debajo de la cual se descartan los píxeles. |
| tolerancia (m), ext (píxeles) | Cuenca: escalón mínimo de altura entre copas y radio de búsqueda de picos. |
| 4 · Resultados | Marca qué se escribe además de las cimas: *Ráster de copas*, *Polígonos de copa*, *Ápices (puntos 3D)*, *GeoPackage: ápices y copas en un solo archivo*, *Métricas de la nube en cada copa* (más lento, con alturas normalizadas) y *Nube LAS/LAZ con atributo treeID por punto*. |
| Margen hacia las vecinas (m) | Con varias hojas, cada árbol una sola vez: se busca con lo que tienen las vecinas y se deja a la hoja de su cima. |
| 5 · Inventario de campo | Archivo con X_arbol, Y_arbol, Ht, Muestra, X_Muestra e Y_Muestra, para comprobar la detección; con *Radio de la unidad de muestreo (m)* y *Distancia de emparejado (m)* (una detección coincide con un árbol de campo a esa distancia como máximo). |

La orden es `hipso trees`.

##### Análisis por objetos

Agrupa el modelo de alturas en objetos y los clasifica (OBIA). Método: apartado 7.5, *Análisis por objetos*.

| Control | Qué hace |
|---|---|
| Ráster (CHM) | El CHM, de un archivo o de las capas cargadas. Todas las capas deben coincidir celda a celda. |
| Otras capas ráster | Capas adicionales (intensidad, retornos, rugosidad…) con las que describir los objetos. |
| 1 · Capas de la nube | Casillas con las capas que se derivan de la nube y se suman al CHM: *Intensidad media*, *Retornos por pulso*, *Proporción de suelo* y *Densidad de puntos*. La nube se lee una sola vez. |
| 1 · Rellenar celdas sin puntos hasta (celdas) | Evita huecos entre objetos (0: no; 3 por defecto). |
| 1 · Suavizar con radio (celdas) | Reduce el ruido de sal y pimienta (0: no; 1 por defecto). |
| 1 · Rugosidad del CHM (radio, celdas) | Añade la rugosidad local del CHM como capa (0: no; 2 por defecto). |
| 2 · Fusión de regiones | Crea los objetos fusionando manchas mientras el coste sea menor que la escala al cuadrado. |
| Escala | Mayor, objetos más grandes (conviene probar entre 5 y 15). |
| Peso de la forma, compacidad | Peso de la forma frente al valor (0 a 0,9) y de la compacidad frente a la suavidad dentro de la forma (0 a 1). |
| Peso de la rugosidad | 1 pesa como las demás capas; 0 la deja fuera. |
| 2 · Rango de valores del CHM | Alternativa a la fusión: un objeto es el conjunto de celdas contiguas del CHM entre dos valores (*Entre*), con *unir en diagonal*. |
| Objeto mínimo (celdas) | Los objetos menores se unen a un vecino. |
| 3 · Clasificación | *Solo describir*, *Con reglas* (archivo de texto), *Con muestras (bosque aleatorio)* (capa de polígonos con el campo de la clase) o *Agrupar por similitud* (con *Número de estratos*; el estrato 1 es el más bajo). |
| Campo de la clase | Campo de la capa de muestras que nombra la clase. Un objeto cuenta como muestra si los polígonos cubren al menos la mitad de sus celdas. |
| 4 · Unir los objetos vecinos de la misma clase en estratos | Estratos homogéneos. *Estrato mínimo (celdas)*: los menores toman la clase de sus vecinos. |
| Unidades de muestreo a repartir | Reparto de unidades por estrato (asignación de Neyman); 0 no reparte. |
| Cobertura desde | Altura a partir de la cual una celda cuenta como cubierta vegetal. |
| Salida | *polígonos*, *tabla (csv)* y *objetos y estratos en un solo GeoPackage*, con *Simplificar* y la base del nombre. |

La orden es `hipso obia`.

##### Segmentar con puntos

Segmenta los árboles directamente sobre los puntos, de arriba abajo, sin pasar por el CHM. Método: apartado 7.5, *Segmentar con puntos*.

| Control | Qué hace |
|---|---|
| Nubes | Las nubes de las que se sacan los árboles. |
| MDT | Con el que se normalizan las alturas; sin él se usa un TIN de los puntos de suelo de la propia nube y, si no los hay, la elevación se toma como altura. |
| Altura mínima (m) | Los puntos más bajos no entran (2 por defecto). |
| Separación bajo la altura Zu, sobre la altura Zu (m) | Cuánto puede distar un punto de un árbol para unirse a él: 1,5 m por debajo de la altura Zu y 2 m por encima. |
| Altura Zu (m) | A partir de qué altura se usa la segunda separación (15 por defecto). |
| Radio de unión (m) | Un punto que no está a la separación de ningún árbol, pero sí a este radio, se une al más cercano en lugar de ser una cima nueva (3 por defecto; 0 lo desactiva). |
| Puntos mínimos por árbol | Los árboles con menos puntos se disuelven (10 por defecto). |
| Clases | Las clases que entran; por defecto todas menos el ruido. El suelo nunca forma parte de un árbol. |
| Lado de las teselas, Margen de las teselas (m) | Las teselas en que se corta la nube (250 y 25 m por defecto). |
| Sin nube con treeID, Sin tabla de cimas, Sin capa de cimas | Dejan de escribir esa salida. |

La orden es `hipso trees3d`.

##### Métricas por árbol

Mide cada árbol de una nube que ya lleva el atributo treeID. Método: apartado 7.5, *Métricas por árbol*.

| Control | Qué hace |
|---|---|
| Nube con treeID | La que escriben *Segmentar con CHM* (con la nube de salida) o *Segmentar con puntos*. |
| MDT | Para las alturas; por defecto, el más reciente hecho con la nube. |
| Las alturas ya son sobre el suelo | Para una nube normalizada, que no necesita MDT. |
| Salto que cierra la copa (m) | El salto vertical entre dos puntos del árbol, al bajar desde la cima, que se toma como el final de la copa (2 por defecto). |
| Altura mínima de copa (m) | Los puntos por debajo no cuentan para la base de la copa (1,3 por defecto). |
| Radio alfa (m) | El radio de la forma alfa: menor sigue más el contorno de la copa, y uno muy grande da la envolvente convexa (2 por defecto). |
| Puntos mínimos por árbol | Los árboles con menos puntos no se miden (20 por defecto). |
| Sin capa de cimas | Escribe solo la tabla. |

La orden es `hipso tree-metrics`.

##### Huecos del dosel

Encuentra y mide los huecos de un CHM. Método: apartado 7.5, *Huecos del dosel*.

| Control | Qué hace |
|---|---|
| CHM | El modelo de alturas, de un archivo o de las capas cargadas. |
| Altura del hueco (m) | Una celda por debajo de esta altura está en un hueco (5 por defecto). |
| Área mínima, Área máxima (m²) | Los huecos fuera de este intervalo se descartan (1 y 10 000 por defecto). |
| Conservar los cortados por el borde | Conserva los huecos que tocan el borde del ráster o una celda sin dato. |
| Escribir el ráster de huecos | Escribe también el número de hueco de cada celda. |
| Escribir GeoPackage | Los huecos salen en GeoPackage de todos modos; marcada, la tabla se llama `huecos`. |

La orden es `hipso canopy-gaps`.

##### Métricas de vóxeles



Describe la estructura vertical del dosel con un ráster por métrica. Método: apartado 7.5, *Métricas de vóxeles*.

| Control | Qué hace |
|---|---|
| Nubes | Las nubes que se miden. |
| MDT | Con el que se normalizan las alturas; sin él, la nube debe traer alturas sobre el suelo. |
| Lado de la columna (m), Grosor de capa (m) | El tamaño del vóxel (2 m y 1 m por defecto). |
| Altura máxima (m) | Los puntos más altos no cuentan (60 por defecto). |
| Puntos por vóxel ocupado | Cuántos puntos hacen falta para que un vóxel cuente como ocupado (1). |
| Altura de suelo (m), Coeficiente de extinción | Para la fracción de huecos y el LAI (1 m y 0,5, como en las métricas de estructura de *Métricas por celda*). |
| Métricas | Cuáles se escriben; por defecto, todas. |
| Retornos, Clases | Qué puntos entran (por defecto todos los retornos y todas las clases menos el ruido). |

La orden es `hipso voxel-metrics`.

#### LiDAR → TLS

##### Clasificar árboles y suelo

Separa en una nube de escáner terrestre o móvil el suelo, el ruido bajo el suelo, la madera y la hoja, y añade a cada punto su altura sobre el suelo como atributo `altura`, sin tocar la Z. Método: apartado 7.6, *Clasificar árboles y suelo*.

| Control | Qué hace |
|---|---|
| Detalle (m) | Tamaño con que se trabaja: 0,02 m para escáner estático y 0,03 m para escáner móvil, que trae más ruido. |
| Solo suelo | Deja el suelo, el ruido y la altura, y no separa madera de hoja. Es mucho más rápido. |
| Respetar la clase 2 | Conserva el suelo que ya trae la nube en vez de recalcularlo. |

El resultado es `<nombre>_clases.laz`. La orden es `hipso tls-classify`.

##### Separar árboles

Da a cada punto el número de su árbol (atributo `treeID`) y escribe una capa con un punto en la base de cada árbol. Método: apartado 7.6, *Separar árboles*.

| Control | Qué hace |
|---|---|
| Detalle (m) | Tamaño del vóxel de la madera (0,03 m). La hoja se aclara más, a 0,08 m. |
| Franja: desde, hasta (m sobre el suelo) | Franja donde se buscan los troncos (0,7 a 3,5 m). |
| No numerar los árboles pequeños | Deja sin número lo que no tiene tronco en la franja (matorral, regenerado). |
| Alcance de la copa sin tronco (m) | Hasta dónde un punto de hoja sin árbol toma el del punto con árbol más cercano (6 m). Con 0, la copa alta queda sin número. |
| Lado de la tesela (m) y margen (m) | Cómo se trocean las nubes que no caben en memoria (30 m y 12 m). No cambian el resultado. |

El resultado es `<nombre>_arboles.laz` y la capa `<nombre>_arboles.gpkg`, con el diámetro a 1,30 m, la altura, el diámetro de copa y los avisos de cada árbol. La orden es `hipso tls-trees`.

##### Cubicar árboles

Mide el esqueleto de cada árbol, el radio de cada tramo y el volumen del tronco y de las ramas. Método: apartado 7.6, *Cubicar árboles*.

| Control | Qué hace |
|---|---|
| Formato de salida | *Vectorial (GeoPackage)* y/o *CSV*. |
| Altura de la base sobre el suelo (cm) | Donde empieza la primera troza (10 cm). |
| Diámetro en punta delgada (cm) | Donde termina el fuste comercial (7 cm). |
| Longitud de la troza (m) | Distancia entre los diámetros de las trozas (0,5 m). |
| Diámetro desde el que la madera es gruesa (cm) | Umbral para separar el volumen grueso del fino (7 cm). |
| Altura del diámetro (m) | Los troncos separados a esta altura son brotes de una cepa, cada uno un árbol; los que son uno a esa altura y se bifurcan por encima son un solo árbol (1,30 m). |
| Distancia entre los troncos de una cepa (m) | Distancia máxima entre los troncos de una misma cepa (0,6 m). |
| Toda la nube es un solo árbol | No exige `treeID`. |
| Guardar ejes y cilindros | Líneas 3D del esqueleto y cilindros del modelo. |
| Guardar nube del modelo | Puntos cada 2 cm sobre los cilindros. |
| Guardar la nube con troncos (clase 64) y ramas (clase 65) | Para editar a mano. |

El resultado son los árboles (`.gpkg` o `.csv`), con un punto en la base de cada uno, y `<nombre>_trozas.csv`. La orden es `hipso tls-volume`.

#### LiDAR → Infraestructuras

##### Corredores eléctricos

Mide el peligro de la vegetación bajo una línea eléctrica cuyos cables y postes ya están clasificados. Método: apartado 7.7, *Corredores eléctricos*.

| Control | Qué hace |
|---|---|
| MDT | Modelo del suelo (archivo o capa cargada); por defecto, el último MDT hecho con la primera nube. |
| Distancia de seguridad | Dentro de esta distancia de un conductor hay invasión (3 m). Depende de la tensión de la línea y de la normativa aplicable. |
| Margen de caída | Un árbol cuya altura más este margen alcanza la posición del conductor podría golpearlo (1 m). |
| Franja a cada lado | La vegetación a más de esta distancia de todo conductor no se mira (30 m). |
| Altura mínima de la vegetación | La vegetación más baja sobre el suelo se ignora (2 m). |
| Unir puntos de cable a menos de | Los puntos de cable más cercanos que esto son un solo conductor (2,5 m). |
| Rellenar huecos de hasta | Mayor hueco de puntos de cable que se rellena (30 m). |
| Clases de vegetación | 3, 4 y 5 por defecto. |
| Salida | Capas (shp) y base del nombre. |

Las opciones que la ventana no muestra (clases de cable y de poste, longitud y número de puntos mínimos de un conductor, altura mínima y alcance de un poste, celda de agrupación) están en la orden `hipso corridor`.

### 4.6 Herramientas vectoriales

La familia *Vectorial* del panel de herramientas (apartado 4.1) reúne lo que opera sobre capas de puntos, líneas y polígonos (shapefile, GeoPackage, GeoJSON, KML y GML). La edición de elementos (dibujar, mover vértices, seleccionar, copiar) no está en el panel de herramientas, porque depende de la capa elegida: está en el panel lateral *Edición* (apartado 4.9). La familia tiene cuatro grupos: *Geometría* (comprobar y reparar la forma de los elementos, simplificarlos y suavizarlos, trazar paralelas, recortar, medir su forma, envolverlos, dividir polígonos con líneas, quitar huecos y crear mallas y puntos), *Conversión* (pasar polígonos a líneas y al revés, celdas y vértices a puntos o polígonos, y dividir una capa por los valores de un campo), *Tabla* (abrir la tabla de atributos, unirle tablas u otras capas, consultarla con SQL, estadísticas por grupos y tablas dinámicas, quitar o renombrar campos y relacionar tablas) y *Geoprocesos* (los procesos entre capas y los que cruzan una capa con un ráster). La creación de una capa y los servicios web están en la pestaña *Mapa* (grupo *Archivos*).

Varias de estas ventanas se generan a partir de la orden de la línea de comandos y siguen la forma común descrita en el apartado 4.1. Su tabla de opciones da, en la primera columna, el rótulo que se lee en la ventana y, en la segunda, el nombre de la opción en la terminal y en los flujos.

#### Vectorial → Geometría

El grupo reúne *Reparar geometrías* y *Simplificar*, que son lo más habitual, y a continuación *Comprobar validez*, *Reparar topología*, *Suavizar líneas*, *Paralela*, *Quitar huecos*, *Dividir polígonos con líneas*, *Recortar capa*, *Poner altura*, *Métricas de forma*, *Envolvente mínima*, *Casco cóncavo*, *Crear malla*, *Tabla a puntos*, *Puntos aleatorios* y *Puntos regulares*.

##### Crear malla

Crea una malla de rectángulos o de hexágonos que cubre una capa, un ráster o una extensión escrita, con el centro de cada celda en su tabla. Sirve para unidades de muestreo, teselas de trabajo y mapas de densidad. Método: apartado 9.1, *Crear malla*.

Opciones de la ventana (orden `hipso grid`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa o ráster que cubre | `INPUT` | archivo | ninguno | Su extensión es la que cubre la malla; sin él hay que dar la extensión a mano. |
| O una extensión | `--extent` | cuatro números | ninguno | X mínima, Y mínima, X máxima e Y máxima. |
| Lado de la celda | `--cell` | número | ninguno | Lado del rectángulo o distancia entre los centros de hexágonos vecinos, en unidades del mapa. **Obligatoria.** |
| Altura (si no es igual al lado) | `--cell-y` | número | el lado | Altura del rectángulo; no cuenta en los hexágonos. |
| Celdas hexagonales | `--hexagons` | casilla | desactivada | Hexágonos con una punta al norte, sin huecos entre ellos. |
| Hexágonos con el lado plano arriba | `--flat-top` | casilla | desactivada | Hexágonos con el lado plano al norte, como los de QGIS (implica hexágonos): `--cell` es su altura, las columnas impares bajan media celda y la malla da las mismas celdas que `Create grid` de QGIS. |
| Solo donde hay estos polígonos | `--clip` | archivo | ninguno | Se queda con las celdas cuyo centro cae dentro de algún polígono. |
| Conservar las que tocan los polígonos | `--touch` | casilla | desactivada | Con el recorte, también las celdas que solo tocan un polígono. |
| Código EPSG | `--epsg` | número | el de la entrada | El sistema de coordenadas de la malla, si la entrada no lo declara. |

##### Tabla a puntos

Convierte una tabla (CSV, texto o Excel) con columnas de coordenadas en una capa de puntos, con todas las columnas como atributos. Sirve para cargar el GPS de campo o un inventario con coordenadas. Método: apartado 9.1, *Tabla a puntos*.

Opciones de la ventana (orden `hipso table-to-points`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Tabla | `INPUT` | archivo | ninguno | La tabla. **Obligatoria.** |
| Columna X | `--x` | columna | se busca | La columna de la X; por omisión, la primera entre `x`, `este`, `lon`… |
| Columna Y | `--y` | columna | se busca | La columna de la Y; por omisión, la primera entre `y`, `norte`, `lat`… |
| Código EPSG de las coordenadas | `--epsg` | número | ninguno | La tabla no dice su sistema de coordenadas: sin este código, la capa queda sin él. |

##### Puntos aleatorios

Reparte puntos al azar a partir de una capa: dentro de sus polígonos, a lo largo de sus líneas o en la caja de sus puntos. Método: apartado 9.1, *Puntos aleatorios*.

Opciones de la ventana (orden `hipso random-points`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa que da dónde caen los puntos. **Obligatoria.** |
| Número de puntos | `--count` | número | ninguno | Los puntos que se reparten, en total (según el área o la longitud de cada elemento) o por elemento. **Obligatorio.** |
| Por elemento | `--per-feature` | casilla | no | Pone `--count` puntos en cada elemento en lugar de repartirlos. |
| Distancia mínima | `--min-distance` | número | 0 | Dos puntos nunca quedan más cerca que esto. |
| Semilla | `--seed` | número | 1 | Con la misma semilla salen los mismos puntos. |

##### Puntos regulares

Reparte puntos a intervalos regulares: una cuadrícula dentro de los polígonos, un punto cada cierta distancia a lo largo de las líneas o la cuadrícula en la caja de unos puntos. Método: apartado 9.1, *Puntos regulares*.

Opciones de la ventana (orden `hipso regular-points`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa que da dónde caen los puntos. **Obligatoria.** |
| Separación | `--spacing` | número | ninguno | Distancia entre puntos, en las unidades de la capa (metros si está en grados). **Obligatoria.** |
| Separación en Y | `--spacing-y` | número | la misma | Otra separación en el eje Y. |
| Centrar | `--centered` | casilla | no | Medio paso más allá: los puntos quedan en el centro de las celdas. |

##### Comprobar validez

Busca polígonos con anillos sin cerrar, autointersecciones y otros defectos que hacen fallar las operaciones posteriores, y lista dónde están. Método: apartado 9.4, *Comprobar validez*.

Elige la capa de polígonos y busca anillos sin cerrar, autointersecciones, huecos fuera del polígono y partes solapadas, y lista cada uno. No modifica la capa. La orden es `hipso is-valid`.

##### Reparar geometrías

Repara los polígonos no válidos y escribe una capa nueva, conservando los atributos. Método: apartado 9.4, *Reparar geometrías*.

Elige la capa de polígonos y repara los no válidos con la regla par-impar: un lazo se convierte en dos partes y los bordes repetidos se cancelan. Los válidos no se tocan y la tabla de atributos se conserva. La orden es `hipso make-valid`.

##### Reparar topología

Arregla directamente los defectos de una capa: ajusta los vértices cercanos de polígonos vecinos para que sus bordes coincidan, quita los solapes, rellena los huecos pequeños entre polígonos y, en líneas, une los extremos que se quedan cortos. Método: apartado 9.4, *Reparar topología*.

Opciones de la ventana (orden `hipso fix-topology`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa de polígonos o de líneas. **Obligatoria.** |
| Distancia de ajuste | `--snap` | número | `0` | Distancia, en las unidades de la capa (metros si está en grados): los vértices (en líneas, los extremos) más cercanos se unen y los que quedan cerca del borde de otro elemento se apoyan en él. 0 no ajusta. |
| Rellenar huecos hasta | `--max-gap` | número | `0` | Superficie máxima de un hueco entre polígonos que se rellena con el vecino con el que comparte más borde. 0 no rellena huecos. |
| Solapes | `--overlaps` | una de las opciones | `larger` | A quién se queda la superficie que comparten dos polígonos: `larger` (el mayor), `smaller` (el menor), `first` (el primero de la tabla) o `none` (no se tocan). |

El resultado es una capa nueva (`…_reparada`) con los atributos de siempre. La misma reparación se hace sobre la capa activa desde el panel lateral *Edición* (apartado 4.9). Para saber antes qué hay que arreglar, *Comprobar topología* del mismo panel lista los incumplimientos sin cambiar nada.

##### Simplificar

Quita vértices de las líneas y de los contornos de una capa con el método de Douglas y Peucker: el borde que comparten dos polígonos se simplifica una sola vez para los dos, de modo que no se abren huecos entre vecinos. Método: apartado 9.4, *Simplificar*.

Opciones de la ventana (orden `hipso simplify`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa de líneas o de polígonos. **Obligatoria.** |
| Tolerancia | `--tolerance` | número | ninguno | En las unidades de la capa (metros si está en grados): un vértice se queda si se aleja de la recta entre sus vecinos más de esta distancia. **Obligatoria.** |
| Cada contorno por separado | `--independent` | casilla | desactivada | Simplifica cada contorno sin cuidar que los bordes comunes sigan coincidiendo. |

El resultado es una capa nueva (`…_simplificada`). Las esquinas donde se juntan tres o más polígonos no se mueven.

##### Envolvente mínima

Calcula la envolvente mínima de una capa de puntos, líneas o polígonos: el polígono convexo que contiene todos los vértices, el rectángulo girado de menor área, el círculo más pequeño o la caja alineada con los ejes. Método: apartado 9.4, *Envolvente mínima*.

Opciones de la ventana (orden `hipso bounding`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa. **Obligatoria.** |
| Envolvente | `--shape` | una de las opciones | `hull` | `hull` (convexa), `rectangle` (rectángulo girado), `circle` (círculo) o `envelope` (caja). |
| Una por elemento | `--by-feature` | casilla | desactivada | Una envolvente por elemento, con sus atributos, en lugar de una para toda la capa. |

##### Dividir polígonos con líneas

Divide los polígonos de una capa por donde los cruzan las líneas de otra; cada trozo conserva los atributos del polígono y gana un campo `PARTE`. Método: apartado 9.4, *Dividir polígonos con líneas*.

Opciones de la ventana (orden `hipso split-polygons`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Polígonos | `INPUT` | archivo | ninguno | La capa de polígonos que se divide. **Obligatoria.** |
| Líneas con las que dividir | `--lines` | archivo | ninguno | La capa de líneas. **Obligatoria.** |
| Tolerancia | `--tolerance` | número | 1 mm | Dos puntos, o un punto y una línea, a menos de esta distancia son lo mismo En metros si la capa está en grados. |

##### Quitar huecos

Quita los huecos de los polígonos: todos o solo los pequeños. Método: apartado 9.4, *Quitar huecos*.

Opciones de la ventana (orden `hipso remove-holes`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa de polígonos | `INPUT` | archivo | ninguno | La capa. **Obligatoria.** |
| Área máxima del hueco (0: todos) | `--max-area` | número | `0` | Quita los huecos de esta área, en unidades del mapa al cuadrado, o menos; 0 los quita todos. |

##### Suavizar líneas

Suaviza líneas y contornos de polígonos cortando esquinas. Método: apartado 9.4, *Suavizar líneas*.

Opciones de la ventana (orden `hipso smooth`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa de líneas o de polígonos. **Obligatoria.** |
| Pasadas | `--iterations` | número | `2` | De 1 a 8; cada pasada casi duplica los vértices. |

##### Métricas de forma

Añade a cada polígono de una capa sus índices de forma (área, perímetro, perímetro entre área, compacidad, dimensión fractal, ejes del rectángulo mínimo, elongación y radio de giro), con los que se comparan rodales, manchas de vegetación o parcelas. Método: apartado 9.4, *Métricas de forma*.

Opciones de la ventana (orden `hipso shape-metrics`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa de polígonos | `INPUT` | archivo | ninguno | La capa de polígonos. **Obligatoria.** |

El resultado es una capa nueva (`…_forma`) con los atributos de siempre y los diez campos nuevos.

##### Paralela

Traza la paralela de cada línea a una distancia: positiva, a su izquierda según se recorre, y negativa, a su derecha. Método: apartado 9.4, *Paralela*.

Opciones de la ventana (orden `hipso parallel`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa de líneas. **Obligatoria.** |
| Distancia | `--distance` | número | ninguno | En las unidades de la capa (metros si está en grados); el signo elige el lado. **Obligatoria.** |
| Límite de la inglete | `--miter` | número | `2` | Las esquinas exteriores llevan inglete hasta este múltiplo de la distancia; más allá se cortan con un bisel. |

Los lazos que se forman en las esquinas interiores se recortan. El resultado es una capa nueva (`…_paralela`) con los atributos de cada línea.

##### Recortar capa

Recorta una capa de puntos, líneas o polígonos con los polígonos de otra, o borra de ella lo que cubren. Método: apartado 9.4, *Recortar capa*.

Opciones de la ventana (orden `hipso clip-vector`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Entrada | `INPUT` | archivo o carpeta | ninguno | La capa que recortar. **Obligatoria.** |
| Polígonos | `--mask` | archivo o carpeta | ninguno | Los polígonos con los que recortar. **Obligatoria.** |
| Borrar lo que cubren | `--erase` | casilla | desactivada | Borra lo que cubren los polígonos en lugar de conservarlo. |

##### Poner altura

Da a cada vértice de una capa de puntos, líneas o polígonos la altura de un ráster (un MDT, por ejemplo) y la escribe como una capa en 3D. Sirve para llevar a 3D tendidos, troncos o parcelas. Método: apartado 9.4, *Poner altura*.

Opciones de la ventana (orden `hipso drape`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa, en el sistema del ráster. **Obligatoria.** |
| Ráster | `--raster` | archivo | ninguno | El ráster del que sale la altura. **Obligatorio.** |
| Sumar a la altura | `--offset` | número | `0` | Se suma a la altura de cada vértice (la de un cable sobre el suelo, por ejemplo); admite valores negativos. |
| Celda que contiene el vértice | `--nearest` | casilla | desactivada | Toma el valor de la celda en lugar de interpolar entre las cuatro más próximas; es lo que hace *Set Z value from raster* de QGIS. |

##### Casco cóncavo

Calcula el contorno de los vértices de una capa metiéndose en las entrantes, a diferencia del casco convexo (*Envolvente mínima*). Da la huella real de una nube de árboles, de una copa o de una parcela. Método: apartado 9.4, *Casco cóncavo*.

Opciones de la ventana (orden `hipso concave-hull`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | Puntos, líneas o polígonos: se usan sus vértices. **Obligatoria.** |
| Razón | `--ratio` | número | `0,3` | De 0 a 1: con 1 sale el casco convexo y cuanto menor, más se ciñe a los puntos. |
| Un casco por cada valor de | `--by` | campo | ninguno | Con un campo, un casco para cada valor distinto. |

El resultado es una capa de polígonos con el valor del campo, el área (`area`) y los vértices usados (`points`).

#### Vectorial → Conversión

El grupo reúne *Polígonos a líneas*, *Líneas a polígonos*, *Dividir por campo*, *Vértices a puntos*, *Celdas a puntos* y *Celdas a polígonos*.

##### Polígonos a líneas

Convierte los contornos de una capa de polígonos en líneas: cada anillo es una línea cerrada con los atributos de su polígono y un campo `HUECO`. Método: apartado 9.7, *Polígonos a líneas*.

Opciones de la ventana (orden `hipso polygons-to-lines`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa de polígonos | `INPUT` | archivo | ninguno | La capa. **Obligatoria.** |

##### Líneas a polígonos

Forma polígonos con las líneas de una capa. Método: apartado 9.7, *Líneas a polígonos*.

Opciones de la ventana (orden `hipso lines-to-polygons`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa de líneas | `INPUT` | archivo | ninguno | La capa. **Obligatoria.** |
| Tolerancia | `--tolerance` | número | 1 mm | Dos puntos, o un punto y una línea, a menos de esta distancia son lo mismo En metros si la capa está en grados. |

##### Dividir por campo

Escribe una capa por cada valor distinto de un campo (un archivo por rodal, por especie…). Método: apartado 9.7, *Dividir por campo*.

Opciones de la ventana (orden `hipso split`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Entrada | `INPUT` | archivo o carpeta | ninguno | La capa que se divide (.shp, .gpkg o .geojson) **Obligatoria.** |
| Campo de división | `--field` | texto o número | ninguno | El campo por el que dividir. **Obligatoria.** |

##### Vértices a puntos

Convierte los vértices de una capa de líneas o de polígonos en puntos. Método: apartado 9.7, *Vértices a puntos*.

Opciones de la ventana (orden `hipso vertices`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo | ninguno | La capa de líneas o de polígonos. **Obligatoria.** |
| Solo los extremos | `--ends-only` | casilla | desactivada | Solo el primer y el último vértice de cada línea. |

##### Celdas a puntos

Convierte las celdas de un ráster en puntos: uno en el centro de cada celda con valor. Cada punto lleva el valor (`value`) y la columna y la fila de su celda (`col` y `row`, desde la esquina superior izquierda y empezando en 0). Sirve para muestrear en parcelas o llevar un ráster a otro programa. Método: apartado 9.7, *Celdas a puntos*.

Opciones de la ventana (orden `hipso cells-to-points`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Ráster | `INPUT` | archivo | ninguno | El ráster (banda 1). **Obligatorio.** |
| Valor mínimo | `--min` | número | ninguno | Solo las celdas con este valor o más. |
| Valor máximo | `--max` | número | ninguno | Solo las celdas con este valor o menos. |

##### Celdas a polígonos

Convierte las celdas de un ráster en polígonos: un cuadrado por cada celda con valor, con los mismos campos que *Celdas a puntos*. Para juntar las celdas contiguas de una misma clase en un solo polígono, *Vectorizar*. Método: apartado 9.7, *Celdas a polígonos*.

Opciones de la ventana (orden `hipso cells-to-polygons`): las mismas que *Celdas a puntos*.

#### Vectorial → Tabla

El grupo reúne *Tabla de atributos*, *Unir tabla*, *Consultas*, *Quitar y renombrar campos* y *Relaciones*.

##### Tabla de atributos

Abre la tabla de atributos de la capa vectorial elegida, acoplada bajo las vistas. Permite seleccionar, filtrar, ordenar y editar los elementos, y añadir, renombrar o eliminar campos. Método: apartado 9.2.

##### Unir tabla

Une a una capa las columnas de una tabla (csv, texto o Excel) o de otra capa vectorial por un campo clave, como el inventario de campo a las parcelas, o los datos de cada monte a sus rodales. Método: apartado 9.5, *Unir tabla*.

Opciones de la ventana (orden `hipso join-table`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `LAYER` | archivo o carpeta | ninguno | La capa a la que se añaden las columnas (.shp, .gpkg o .geojson) **Obligatoria.** |
| Tabla o capa | `TABLE` | archivo o carpeta | ninguno | La tabla (.csv, texto o .xlsx) o la capa (.shp, .gpkg, .geojson, .kml o .gml) de la que salen las columnas. **Obligatoria.** |
| Campo clave | `--layer-key` | texto o número | ninguno | Campo clave de la capa. **Obligatoria.** |
| Columna clave | `--table-key` | texto o número | ninguno | Columna clave de la tabla (por defecto, el mismo nombre) |
| Prefijo de los campos | `--prefix` | texto | ninguno | Prefijo de los campos nuevos. |

##### Quitar y renombrar campos

Quita y renombra campos de la tabla de una capa y conserva los demás con sus tipos. Método: apartado 9.5, *Quitar y renombrar campos*.

Opciones de la ventana (orden `hipso fields`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa. **Obligatoria.** |
| Quitar | `--drop` | lista de campos | ninguno | Los campos que se quitan, elegidos en una lista con casillas. |
| Renombrar | `--rename` | `viejo=nuevo` | ninguno | Por cada renombrado, el campo en una lista y el nombre nuevo escrito. Se puede repetir. |

Un mismo campo no puede quitarse y renombrarse a la vez, y el nombre nuevo no puede repetir el de otro campo. El resultado es una capa nueva (`…_campos`). Sobre la capa abierta, lo mismo se hace desde el menú de la cabecera de cada columna de la tabla de atributos.

##### Relaciones

Una relación de uno a muchos une cada elemento de una capa, el padre, con las filas de otra, los hijos, que tienen su mismo valor en un campo (las parcelas y los árboles medidos en ellas, por ejemplo). Los valores se comparan sin distinguir mayúsculas y los números como números, de modo que `1` y `1.0` coinciden. Se guardan en el proyecto.

| Control | Qué hace |
|---|---|
| Lista de relaciones | Nombre, campo del padre y campo de los hijos. *Explorar* muestra las filas hijas de un elemento padre, que se elige por su número; × quita la relación. |
| Nueva relación | Capa y campo del padre, capa y campo de los hijos y un nombre. |

Una relación se usa en las expresiones de la calculadora de campos, en la selección por expresión, en las etiquetas y en las consultas, con las funciones `rel_count`, `rel_sum`, `rel_mean`, `rel_min`, `rel_max`, `rel_concat`, `parent` y `lookup` (apartado 9.3).

##### Consultas

El botón *Consultas* abre una ventana con tres pestañas, *Consulta SQL*, *Estadísticas por grupos* y *Tabla dinámica*. Trabaja sobre las capas vectoriales abiertas (con sus ediciones sin guardar) y devuelve una tabla. La tabla se guarda como CSV y, si trae geometría, se añade al mapa como capa. Método: apartado 9.8.

##### Consulta SQL

Ejecuta un `SELECT` sobre las capas abiertas. A la derecha de la consulta están las capas con sus campos: un clic en un nombre lo escribe en la consulta. Se ejecuta con *Ejecutar* o con Ctrl + Intro.

| Control | Qué hace |
|---|---|
| Consulta | El texto SQL: `SELECT … FROM "capa" [JOIN … ON a.x = b.y] [WHERE …] [GROUP BY …] [HAVING …] [ORDER BY …] [LIMIT n]`. |
| *Guardar CSV…* | Guarda el resultado completo como CSV. |
| *Añadir al mapa* | Con `*` o `geometry` en la consulta, el resultado lleva la geometría de la primera tabla y se añade como capa nueva. |

##### Estadísticas por grupos

Resume campos numéricos para cada valor, o combinación de valores, de otros campos: número, suma, media, mínimo, máximo, desviación típica, mediana y varianza. Escribe la consulta equivalente en la pestaña *Consulta SQL*, para que se pueda retocar.

| Control | Qué hace |
|---|---|
| Capa | La capa que se resume. |
| Agrupar por | Los campos que definen cada grupo. Sin ninguno, se resume la capa entera. |
| Resumir | Los campos numéricos que se resumen. |
| Estadísticas | Las que se calculan para cada campo. |

##### Tabla dinámica

Cruza dos campos: una fila por cada valor de los campos de las filas, una columna por cada valor distinto del campo de columnas, y en cada celda un cálculo de un campo (o el número de elementos). Añade una columna *Total* por fila. Un campo de columnas con más de 200 valores distintos se rechaza.

| Control | Qué hace |
|---|---|
| Filas | Uno o más campos; cada combinación de valores es una fila. |
| Columnas | El campo cuyos valores forman las columnas. |
| Cálculo de cada celda | Número, suma, media, mínimo, máximo, mediana, desviación típica, varianza o lista de valores. |
| Campo | El campo sobre el que se calcula. El número admite *Todos los elementos* o cualquier campo; la suma, la media, la mediana, la desviación y la varianza, solo campos numéricos; el mínimo, el máximo y la lista, cualquiera. |

#### Vectorial → Geoprocesos

El grupo reúne *Búfer*, y a continuación *Estadística zonal*, *Extraer valores*, *Unión*, *Intersección*, *Diferencia*, *Diferencia simétrica*, *Disolver*, *Combinar capas*, *Unir por localización*, *Cercanía*, *Centroides*, *Puntos en superficie* y *Voronoi*.

##### Estadística zonal

Para cada polígono resume las celdas de un ráster cuyo centro cae dentro de él (recuento, mínimo, máximo, media, suma, desviación típica y mediana), como el CHM medio de cada rodal. Método: apartado 9.6, *Estadística zonal*.

| Control | Qué hace |
|---|---|
| Ráster | El ráster cuyas celdas se resumen, de un archivo o de las capas cargadas. |
| Banda | Con un ráster de varias bandas, la que se resume, elegida por su número y su nombre. |
| Capa | La capa de polígonos. |
| Prefijo de los campos nuevos | Por ejemplo, `chm_` da `chm_mean`; un campo de shapefile tiene 10 caracteres como máximo. |
| Añadir dónde están la celda más baja y la más alta | Cuatro campos más con las coordenadas del centro de cada una (`min_x`, `min_y`, `max_x`, `max_y`): la posición de la cima de cada copa, por ejemplo. |

El resultado es una capa nueva con los campos originales y un campo más por estadístico (`count`, `min`, `max`, `mean`, `sum`, `stddev` y `median`). La orden es `hipso zonal` (`--positions` añade las posiciones).

##### Extraer valores

Añade a una capa un campo por banda de uno o varios rásteres, con el valor bajo cada elemento (el CHM en cada parcela o árbol). Método: apartado 9.6, *Extraer valores*.

Opciones de la ventana (orden `hipso extract`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `LAYER` | archivo o carpeta | ninguno | La capa (puntos, líneas o polígonos), en el mismo sistema que los rásteres. **Obligatoria.** |
| Ráster | `--raster` | archivo o carpeta | ninguno | Un ráster (se repite para varios) **Obligatoria.** Se puede repetir. |
| Bandas | `--bands` | texto o número | ninguno | Bandas que extraer, contando desde 1 (por defecto, todas) Se puede repetir. |
| Interpolación bilineal | `--bilinear` | casilla | desactivada | Interpola entre los cuatro centros de celda más cercanos en lugar de tomar la celda que contiene el punto. |
| Prefijo de los campos | `--prefix` | texto | ninguno | Prefijo de los campos nuevos. |

##### Búfer

Amplía cada elemento la distancia indicada (negativa, lo reduce), también sobre puntos y líneas. Método: apartado 9.6, *Búfer*.

| Control | Qué hace |
|---|---|
| Polígonos (o Capa) | La capa que se amplía, de un archivo o de las capas cargadas. Con puntos, da un círculo de ese radio alrededor de cada punto (la distancia debe ser mayor que 0). |
| Distancia | En las unidades de la capa; metros si está en grados (10 por defecto). Negativa, reduce el polígono. |
| Reparar antes los polígonos no válidos | Corrige los polígonos inválidos antes de operar. |

Las esquinas quedan redondeadas. La orden es `hipso buffer`.

##### Disolver

Une los polígonos que comparten el valor de un campo, o todos, en uno solo. Método: apartado 9.6, *Disolver*.

| Control | Qué hace |
|---|---|
| Capa | La capa de polígonos. |
| Campo (vacío: todos en uno) | Une los polígonos que comparten el valor de este campo; sin campo, une todos. |

El campo `n` del resultado cuenta cuántos polígonos se unieron. La orden es `hipso dissolve`.

##### Unión

Superpone dos capas y da las piezas que están en las dos y las que están solo en una. Método: apartado 9.6, *Unión*.

| Control | Qué hace |
|---|---|
| Primera capa, Segunda capa | Las dos capas de polígonos. |
| Reparar antes los polígonos no válidos | Corrige los polígonos inválidos antes de operar. |

Da las piezas que están en las dos capas (con los campos de ambas, los de la segunda precedidos por `b_`), solo en la primera y solo en la segunda. La orden es `hipso union`.

##### Intersección

Se queda solo con las piezas que están en las dos capas, con los atributos de ambas. Método: apartado 9.6, *Intersección*.

| Control | Qué hace |
|---|---|
| Primera capa, Segunda capa | Las dos capas de polígonos. |
| Reparar antes los polígonos no válidos | Corrige los polígonos inválidos antes de operar. |

Se queda solo con las piezas que están en las dos capas, con los campos de ambas (los de la segunda con el prefijo `b_`). Lo que solo está en una se descarta. La orden es `hipso intersect`.

##### Diferencia

A la primera capa le quita lo que cubre la segunda. Método: apartado 9.6, *Diferencia*.

| Control | Qué hace |
|---|---|
| Primera capa, Segunda capa | Las dos capas de polígonos. |
| Reparar antes los polígonos no válidos | Corrige los polígonos inválidos antes de operar. |

A la primera capa le quita lo que cubre la segunda; cada pieza que queda conserva los campos de la primera, y los polígonos cubiertos del todo desaparecen. La orden es `hipso difference`.

##### Diferencia simétrica

Se queda con lo que está solo en una de las dos capas. Método: apartado 9.6, *Diferencia simétrica*.

| Control | Qué hace |
|---|---|
| Primera capa, Segunda capa | Las dos capas de polígonos. |
| Reparar antes los polígonos no válidos | Corrige los polígonos inválidos antes de operar. |

Se queda con lo que está solo en una de las dos capas: lo de la primera con sus campos y lo de la segunda con los suyos precedidos por `b_`. Lo que está en las dos se descarta. La orden es `hipso sym-difference`.

##### Centroides

Una capa de puntos con el centroide de cada elemento. Método: apartado 9.6, *Centroides*.

Elige la capa (de polígonos o de líneas) y escribe una capa de puntos con el centroide de cada elemento y sus mismos atributos. En un polígono cóncavo o con huecos el centroide puede caer fuera de él: para eso están los *Puntos en superficie*. La orden es `hipso centroids`.

##### Puntos en superficie

Una capa de puntos con un punto que cae siempre dentro de cada polígono, a diferencia del centroide, que puede caer fuera en formas cóncavas. Método: apartado 9.6, *Puntos en superficie*.

Elige la capa y escribe una capa de puntos con un punto que cae siempre dentro de cada polígono (o sobre cada línea), aunque sea cóncavo o tenga huecos, con los mismos atributos. Sirve para etiquetar o para extraer valores de un ráster. La orden es `hipso surface-points`.

##### Unir por localización

Copia a cada elemento de la primera capa los atributos del elemento de la segunda con el que se relaciona espacialmente. Método: apartado 9.6, *Unir por localización*.

| Control | Qué hace |
|---|---|
| Primera capa, Segunda capa | La capa que recibe los campos y la que los da. |
| Un elemento de la primera capa cumple si… | La relación espacial con la segunda: que intersecte, esté dentro de, contenga, toque, cruce o no toque («…de la segunda»). |
| Campos | *Los del primer coincidente* o *Suma y media de los numéricos* de todos los que coinciden. |
| Prefijo de los campos nuevos | Prefijo con el que se copian los campos de la segunda capa. |

Añade siempre `n_coinc` con cuántos elementos coinciden. La orden es `hipso spatial-join`.

##### Voronoi

Un polígono de Voronoi por cada punto de una capa (la zona más cercana a él), con los atributos del punto. Sirve para repartir el territorio entre estaciones o medir el área que le toca a cada árbol. Método: apartado 9.6, *Voronoi*.

| Control | Qué hace |
|---|---|
| Capa | Una capa de puntos. |
| Recorte | *Sin recorte* (las celdas de los puntos del borde, que no tienen fin, se dejan fuera), *Una caja algo mayor que los puntos* o *Una capa de polígonos* (*Polígonos de recorte*). |
| Guardar también las aristas de Delaunay | Escribe además una capa con las líneas entre los puntos vecinos. |

Da la celda de Voronoi de cada punto (el área que está más cerca de él que de ningún otro), con los atributos del punto. La orden es `hipso voronoi`.

##### Grupos por densidad

Agrupa los puntos de una capa por densidad (DBSCAN): los que tienen vecinos suficientes a una distancia dada forman grupos de cualquier forma, y el resto es ruido. A diferencia de las k-medias, no hay que decir cuántos grupos son. Método: apartado 9.6, *Grupos por densidad*.

Opciones de la ventana (orden `hipso dbscan`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa de puntos o una nube LAS/LAZ. **Obligatoria.** |
| Clase | `--class` | número | todas | Con una nube, agrupa solo los puntos de esa clase. |
| Distancia | `--eps` | número | ninguno | Distancia máxima entre vecinos, en las unidades de la capa. **Obligatoria.** |
| Puntos mínimos | `--min-points` | número | 4 | Vecinos que hacen falta, el punto incluido, para que un punto sea núcleo de un grupo. |
| Polígonos de los grupos | `--hulls` | casilla | apagada | Escribe además `<capa>_dbscan_cascos` con el casco cóncavo de cada grupo. |
| Razón del casco | `--hull-ratio` | número | 0,3 | De 0 (el más ceñido) a 1 (el convexo). |

Escribe `<capa>_dbscan` con todos los campos y un campo `cluster` (0, 1, 2…; −1 es ruido); con una nube, una capa de puntos con `cluster` y `clase`. La original no se toca.

#### Combinar capas

Junta varias capas del mismo tipo de geometría en una; los campos son la unión de los de todas. Método: apartado 9.6, *Combinar capas*.

Opciones de la ventana (orden `hipso merge`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capas | `INPUTS` | archivo o carpeta | ninguno | Las capas que combinar. **Obligatoria.** Se puede repetir. |
| Campo de origen | `--origin` | texto o número | ninguno | Añade un campo con el nombre del archivo de origen de cada elemento. |

##### Cercanía

Añade a cada elemento la distancia al elemento más cercano de otra capa, su número de orden y, si se pide, uno de sus campos. Método: apartado 9.6, *Cercanía*.

Opciones de la ventana (orden `hipso near`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Entrada | `INPUT` | archivo o carpeta | ninguno | La capa. **Obligatoria.** |
| Capa destino | `--to` | archivo o carpeta | ninguno | La capa de la que se busca el elemento más cercano. **Obligatoria.** |
| Campo a copiar | `--carry` | texto o número | ninguno | Campo de la otra capa que se copia del elemento más cercano. |
| Distancia máxima | `--max` | texto o número | ninguno | Distancia máxima: los más lejanos quedan sin valor. |

### 4.7 Herramientas ráster

La familia *Ráster* del panel de herramientas (apartado 4.1) tiene cuatro grupos. *Imagen* trabaja con bandas, *Geoprocesos* con los valores y la geometría de los rásteres, *Análisis del terreno* con los modelos de elevación y *Aprendizaje automático* con la agrupación de píxeles y los modelos que clasifican o estiman a partir de muestras. Todas las operaciones aceptan rásteres en otros sistemas de coordenadas y los pasan al de destino (apartado 4.10).

#### Ráster → Imagen

##### Composición de bandas

Elige qué bandas de una imagen multibanda se muestran como rojo, verde y azul (color natural, falso color infrarrojo y otras combinaciones), con estirado del contraste, brillo y gamma. Método: apartado 8.1, *Composición de bandas*.

En el mapa, las bandas se eligen en la pestaña *Simbología* de la imagen, con un desplegable para el rojo, otro para el verde y otro para el azul, o uno solo si se pinta una única banda con una rampa. Con *Estirado* se reparte el contraste (*Sin estirar*, *Mínimo–máximo*, *Percentiles 2–98 %*, *±2 desviaciones*, *Ecualizado* o *Cortes manuales*, con el mínimo y el máximo que se pintan, iguales para las tres bandas). *Balance de blancos* corrige el tinte del compuesto de tres bandas, y *Brillo*, *Contraste* y *Gamma* los ajustan; *Restablecer* los devuelve a sus valores iniciales. Véase el apartado 4.9, *Simbología de una imagen*.

##### Índices espectrales

Calcula índices como NDVI, GNDVI, NDWI, EVI, SAVI, NDMI, NBR, VARI o ExG a partir de las bandas, o una expresión propia, y los guarda como GeoTIFF. Con un grupo o una selección de imágenes, *Aplicar a* permite calcular el índice en todas ellas (apartado *Procesar por lotes*). Método: apartado 8.1, *Índices espectrales*.

| Control | Qué hace |
|---|---|
| Imagen | La imagen multibanda; si es muy grande, el índice se calcula con 1 de cada n píxeles. |
| ¿Qué banda es cada una? | Asigna a cada banda su papel (rojo, verde, azul, infrarrojo cercano, SWIR1, SWIR2). |
| Índice | NDVI, GNDVI, NDWI, EVI, SAVI, NDMI, NBR, VARI, ExG o una *Expresión* propia con RED, GREEN, BLUE, NIR, SWIR1, SWIR2 o B1…Bn, con + − × ÷ y paréntesis. |
| Calcular índice | Calcula el índice y lo añade como capa. |
| Guardar como GeoTIFF… | Guarda el último índice calculado. |

##### Mosaico

Une varios rásteres en uno, eligiendo qué hacer donde se solapan (primero, último, media, mínimo, máximo, mediana, suma o número de capas). Método: apartado 8.1, *Mosaico*.

| Control | Qué hace |
|---|---|
| Rásteres | Lista de rásteres con el mismo número de bandas (se pueden subir, bajar o quitar). |
| Donde se solapan | Qué valor queda donde hay píxeles de varios rásteres: *primero*, *último*, *media*, *mínimo*, *máximo*, *mediana*, *suma* o *número de capas*. |
| Zona que cubre | *Unión de todos*, *Solo donde coinciden todos* o *La del primero*. |
| Remuestreo | *Vecino más cercano*, *Bilineal*, *Media (para reducir)*, *Cúbico* o *Moda (clases, para reducir)*. |
| Tipo de dato | *Como el primero*, *8 bits*, *16 bits* o *Decimal de 32 bits*. |
| Tamaño de píxel | El menor de los rásteres, o uno propio. |
| Sin datos en la entrada, en la salida | Valor de las entradas que significa «sin datos» y valor que se escribe donde no hay datos. |
| Salida | GeoTIFF. |

La salida se escribe por franjas comprimidas, sin cargar las imágenes enteras. La orden es `hipso mosaic`.

##### Mosaico virtual

Junta varios rásteres en un archivo `.vrt`, que no copia sus píxeles, sino que anota qué parte de cada archivo ocupa cada parte del conjunto. Se crea al instante y apenas ocupa. Método: apartado 8.1, *Mosaico virtual*.

| Control | Qué hace |
|---|---|
| Rásteres | Lista de rásteres (archivos o capas cargadas), que se pueden subir, bajar o quitar. Sin apilar hacen falta al menos dos, con el mismo número de bandas. |
| Cada ráster en su banda | Apila los rásteres como bandas distintas, en el orden de la lista. Desmarcada, se unen en un mosaico, y donde se solapan queda el primero de la lista. |
| Salida | Archivo `.vrt`; por defecto, `<primer ráster>_virtual.vrt`. |

La orden es `hipso vrt`, con `--separate` para apilar.

##### Crear multibanda

Une varias imágenes de una banda en una sola multibanda, en el orden de la lista. Método: apartado 8.1, *Crear multibanda*.

| Control | Qué hace |
|---|---|
| Rásteres | Lista de rásteres, con los botones *Añadir archivos…*, *De las capas cargadas* y *Vaciar lista*; cada fila se puede subir (▲), bajar (▼) o quitar (🗑). El orden de la lista es el de las bandas. |
| Bandas (en cada fila) | Qué bandas de ese ráster pasan a la imagen nueva (por ejemplo 1,3); vacío, todas. Admite hasta 64 bandas en total. |
| Zona que cubre | *Unión de todos*, *Solo donde coinciden todos* o *La del primero*. |
| Remuestreo | *Vecino más cercano*, *Bilineal*, *Media (para reducir)*, *Cúbico* o *Moda (clases, para reducir)*, para los rásteres con otra celda o sistema de celdas. |
| Tipo de dato | *Como el primero*, *8 bits*, *16 bits* o *Decimal de 32 bits*. |
| Tamaño de píxel | El menor de los rásteres si se deja vacío, o uno propio. |
| Sin datos en la entrada, en la salida | Valor de las entradas que significa «sin datos» (ninguno por defecto) y valor que se escribe donde no hay datos (0 por defecto). |
| Resultado | GeoTIFF en *Guardar en* (por defecto, junto al primer ráster), con el nombre de la herramienta. |

Cada banda de cada ráster de la lista pasa a ser una banda de la imagen nueva, como al apilar canales sueltos R, G, B y NIR en un solo archivo. La salida se escribe por franjas comprimidas (deflate), sin cargar las imágenes enteras. La orden es `hipso stack`.

##### Igualar rásteres

Reproyecta, recorta a la extensión y remuestrea varios rásteres sobre las celdas de uno de referencia, de modo que coincidan celda a celda y se puedan apilar. Método: apartado 8.1, *Igualar rásteres*.

| Control | Qué hace |
|---|---|
| Referencia | El ráster cuyas celdas se copian (origen, tamaño de celda y dimensiones), de un archivo o de las capas cargadas. |
| Rásteres a igualar | Lista de rásteres (se añaden archivos o capas, y se vacía o se quita uno). Debajo de cada uno la ventana avisa de si ya coincide con la referencia o si está en otro sistema, en cuyo caso se reproyecta. |
| Remuestreo | *Automático* (con clases, es decir, rásteres de 8 bits o de números enteros guardados en decimales, conserva los valores; si no, media al reducir y bilineal en los demás casos, también con los enteros de 16 bits), *Vecino más cercano*, *Bilineal*, *Media*, *Cúbico* o *Moda*. |
| Valor de «sin datos» en la salida | Lo que contienen las celdas que quedan fuera de un ráster (-9999 por defecto). |

Cada resultado se guarda junto al original como `<nombre>_alineado.tif`, sin pisar nunca uno anterior. La orden es `hipso align`.

#### Ráster → Geoprocesos

El grupo reúne *Reproyectar*, *Calculadora* y *Cortar por máscara*, y a continuación *Reclasificar*, *Tamizar*, *Rellenar huecos*, *Filtro focal*, *Vectorizar*, *Rasterizar*, *Proximidad* y *Tabular áreas*.

##### Reproyectar

Pasa nubes y rásteres a otro sistema de coordenadas y, si se pide, cambia también la referencia vertical de las alturas. Método: apartado 8.2, *Reproyectar*.

| Control | Qué hace |
|---|---|
| Archivos | Nubes y rásteres, de archivos o de las capas cargadas. Junto a cada uno se ve su sistema y su referencia vertical. |
| Destino: *Código EPSG* | Escribe el código del sistema de destino. |
| Destino: *Sistema de un ráster* | Toma solo el sistema de un ráster de referencia. |
| Destino: *Celdas de un ráster* | El resultado coincide celda a celda con el ráster de referencia: los rásteres toman su sistema, extensión, origen y celda, y las nubes solo su sistema. |
| Origen, si el archivo no lo declara | Sistema (EPSG) de los archivos sin sistema declarado. |
| Celda del resultado | Tamaño de celda de los rásteres (por defecto, el de cada entrada o su equivalente en el sistema nuevo). |
| Remuestreo | Método con el que se calculan los valores de los rásteres. |
| Alturas de entrada | *Las del archivo*, *Elipsoidal* o un *Código EPSG vertical*. |
| Alturas de salida | *No cambiar las alturas*, *Elipsoidal* o un *Código EPSG vertical*. Pasar de elipsoidales (las que da el GNSS) a ortométricas exige un modelo de geoide. |
| Aceptar aproximaciones | Sin ajuste de datum, o con la altura sin corregir donde no hay geoide. |
| Aceptar una transformación menos precisa si falta la mejor | Por ejemplo, si falta una rejilla. Sin marcar, una transformación imprecisa se rechaza con un error. |

Las rejillas de geoide y de datum se buscan en `HIPSO_GRID_DIR`, `PROJ_DATA` y `PROJ_LIB`, en la carpeta de PROJ del usuario, en la caché de descargas y en los datos de PROJ de otros programas instalados (QGIS, Homebrew, los paquetes del sistema), que HIPSO encuentra solo; las de España vienen incluidas. Con `HIPSO_NETWORK=ON` (o en *Ajustes → Rejillas de transformación*), la que falta se descarga de la CDN de PROJ a la caché la primera vez que hace falta. `hipso grids --from 27700 --to 4326` dice qué transformaciones se consideran para el par, qué rejillas necesita cada una y cuáles faltan, y con `--fetch` descarga las que faltan; sin argumentos lista las carpetas de rejillas. Cada resultado se guarda junto al original como `<nombre>_epsg<código>`. La orden es `hipso reproject`.

##### Calculadora

Calcula una expresión celda a celda con varios rásteres (`A`, `B`, `C`… o las bandas `B1`…`Bn`). Método: apartado 8.2, *Calculadora*.

| Control | Qué hace |
|---|---|
| Rásteres | Lista de rásteres, que se llaman A, B, C… en el orden de la lista; una banda concreta es `A.2`. |
| Expresión | Operaciones, comparaciones, funciones y condiciones, por ejemplo `if(A > 0, A - B, 0)`. Funciones: abs, sqrt, ln, log10, exp, pow, min, max, floor, ceil, round, sin, cos, tan, atan2, clamp, if e isnan; para una pila de rásteres, sum, mean, median, range, std, percentile y count (apartado 8.2); comparaciones, and, or, not, % y ^. Una celda vacía da vacío, salvo dentro de isnan() y de las funciones con `nan`. |
| Ejemplos | Carga una expresión de muestra: diferencia, máscara, quitar negativos, reescalar a 0–255, rellenar vacíos o NDVI de una imagen de cuatro bandas. |
| Resultado | *Decimales*, *Enteros 0-255* o *Enteros 0-65535*. |
| Es un ráster de clases | Las vistas reducidas no promedian. |
| Si las celdas de los rásteres difieren, poner los demás sobre las del primero | También reproyecta los que estén en otro sistema. |

La orden es `hipso calc`.

##### Cortar por máscara

Vacía lo que queda fuera de una capa de polígonos o de otro ráster y, si se quiere, corta el ráster a su caja. Método: apartado 8.2, *Cortar por máscara*.

| Control | Qué hace |
|---|---|
| Ráster | Ráster que se recorta, de un archivo o de las capas cargadas. |
| Máscara | Una capa de polígonos o un ráster (se conservan las celdas donde tiene datos distintos de cero), de un archivo o de las capas cargadas. |
| Cortar el ráster a la caja de la máscara | Si no, conserva su tamaño. |
| Conservar lo que queda fuera de la máscara | Invierte la máscara: vacía lo de dentro. |
| Valor de las celdas vacías | El del archivo, o 0 / -9999 según el tipo. |

Las celdas son las del ráster original: no se remuestrea nada. La orden es `hipso clip-raster`.

##### Reclasificar

Cambia los valores de un ráster con una tabla de reglas (intervalos, comparaciones o valores). Método: apartado 8.2, *Reclasificar*.

| Control | Qué hace |
|---|---|
| Ráster, Banda | Ráster y banda que se reclasifican. |
| Reglas | Una regla por línea: «valor = nuevo», «a..b = nuevo» (ambos extremos incluidos), «< b», «<= b», «> a», «>= a» o «nodata»; como resultado, un número o «nodata». «else = …» da el valor de las demás celdas. Manda la primera regla que vale para una celda. |
| Ejemplos | Unir clases, intervalos a clases, valores negativos a «sin datos», máscara 1/0 o rellenar vacíos con 0. |
| Una regla por clase | Rellena una regla «valor = valor» por cada clase del ráster, para cambiar solo las que se quieran. |
| Las celdas que ninguna regla recoge | *Conservan su valor*, *Quedan vacías* o *Pasan a* un valor. |

El resultado usa el tipo entero más pequeño que cabe. La orden es `hipso reclass`.

##### Tamizar

Quita los parches pequeños de un ráster de clases: toman el valor de su vecino mayor. Método: apartado 8.2, *Tamizar*.

| Control | Qué hace |
|---|---|
| Ráster | Ráster de clases, de un archivo o de las capas cargadas. |
| Umbral (celdas) | Los parches conexos del mismo valor con menos celdas que el umbral toman el valor del parche vecino más grande. |
| Las celdas se tocan también por las esquinas (8 vecinas) | Cuenta también las conexiones diagonales. |

Las celdas vacías no se tocan. La orden es `hipso sieve`.

##### Proximidad

Calcula para cada celda la distancia a la celda más cercana de un valor dado. Método: apartado 8.2, *Proximidad*.

| Control | Qué hace |
|---|---|
| Ráster | Ráster de entrada. |
| Valores objetivo | Valores de los que se mide la distancia (2, 5…); vacío, toda celda distinta de 0. Las celdas objetivo valen 0. |
| Distancia máxima | Hasta dónde se calcula; sin límite por defecto. |
| Distancias en celdas | Si no, las distancias salen en unidades del mapa. |

La distancia es euclídea exacta. La orden es `hipso proximity`.

##### Rellenar huecos

Rellena las celdas vacías de un ráster con las de su entorno. Método: apartado 8.2, *Rellenar huecos*.

| Control | Qué hace |
|---|---|
| Ráster | Ráster con celdas vacías. |
| Alcance (celdas) | Hasta qué distancia se buscan celdas con valor a su alrededor (100 por defecto). |
| Pasadas de suavizado | Pasadas de una media 3×3 sobre las celdas rellenadas (0: ninguna). |

Rellena ponderando por el inverso del cuadrado de la distancia en ocho direcciones; lo que no tiene ninguna celda a su alcance sigue vacío. La orden es `hipso fill-nodata`.

##### Vectorizar

Convierte un ráster en polígonos con el valor como atributo. Método: apartado 8.2, *Vectorizar*.

| Control | Qué hace |
|---|---|
| Agrupar | *Por clase (mismo valor)*: un polígono por conjunto de celdas contiguas con el mismo valor. *Rango de valores*: las celdas entre *Desde* y *hasta*. *Intervalos entre cortes*: un polígono por intervalo definido por los *Cortes*. |
| Celdas mínimas por polígono | Los polígonos menores se descartan. |
| Simplificar | En unidades del mapa; 0 sigue las celdas. |
| Las celdas se tocan también por las esquinas (8 vecinas) | Cuenta también las conexiones diagonales. |

Los polígonos llevan el valor, el área y las celdas como atributos. La orden es `hipso vectorize`.

##### Rasterizar

Convierte una capa vectorial en ráster: cada celda recibe el valor de un campo del último elemento que la cubre. Método: apartado 8.2, *Rasterizar*.

Opciones de la ventana (orden `hipso rasterize`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `LAYER` | archivo o carpeta | ninguno | La capa. **Obligatoria.** |
| Ráster de referencia | `--reference` | archivo o carpeta | ninguno | Ráster de referencia: toma sus celdas. |
| Tamaño de celda | `--cell` | texto o número | ninguno | Tamaño de celda cuando no hay referencia. |
| Campo del valor | `--field` | texto o número | ninguno | Campo con el valor que se pinta (sin él, 1) |

##### Filtro focal

Media, mediana, mínimo, máximo, suma, rango, desviación, mayoría o suavizado gaussiano de cada celda sobre una ventana a su alrededor. Método: apartado 8.2, *Filtro focal*.

Opciones de la ventana (orden `hipso focal`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Entrada | `INPUT` | archivo o carpeta | ninguno | El ráster (GeoTIFF) **Obligatoria.** |
| Estadístico | `--stat` | texto | `mean` | mean, median, min, max, sum, range, std, majority o gaussian. |
| Radio (celdas) | `--radius` | número | `1` | Radio de la ventana en celdas. |
| Ventana circular | `--circle` | casilla | desactivada | Ventana circular en lugar de cuadrada. |
| Sigma (celdas) | `--sigma` | texto o número | ninguno | Desviación típica del filtro gaussiano, en celdas (por defecto, la mitad del radio) |
| Mínimo de celdas | `--min-valid` | número | `1` | Menos celdas con valor que esto dejan la celda vacía. |

##### Tabular áreas

Área de cada clase de un ráster dentro de cada zona de otro, como tabla CSV. Método: apartado 8.2, *Tabular áreas*.

Opciones de la ventana (orden `hipso tabulate`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Ráster de zonas | `ZONES` | archivo o carpeta | ninguno | El ráster de zonas (clases enteras) **Obligatoria.** |
| Ráster de clases | `--values` | archivo o carpeta | ninguno | El ráster de clases que se mide dentro de cada zona. **Obligatoria.** |

##### Densidad de núcleo

Convierte una capa de puntos en un mapa de calor: cada punto reparte su peso en un disco y el ráster suma lo que aporta cada uno. El valor es peso por unidad de área. Método: apartado 8.2, *Densidad de núcleo*.

Opciones de la ventana (orden `hipso kernel-density`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Capa | `INPUT` | archivo o carpeta | ninguno | La capa de puntos o una nube LAS/LAZ. **Obligatoria.** |
| Clase | `--class` | número | todas | Con una nube, cuenta solo los puntos de esa clase. |
| Radio | `--radius` | número | regla de Scott | Radio del núcleo, en las unidades de la capa. |
| Celda | `--cell` | número | radio / 10 | Tamaño de celda del ráster. |
| Núcleo | `--kernel` | texto | quartic | `quartic`, `triweight`, `epanechnikov`, `triangular` o `uniform`. |
| Campo de peso | `--weight` | texto | ninguno | Campo numérico con el peso de cada punto; sin él, todos pesan 1. |

Escribe `<capa>_densidad.tif`.

#### Ráster → Análisis del terreno

Los productos que se derivan de un MDT (o de cualquier ráster de alturas en metros). Todos funcionan igual: se elige el MDT (un archivo o una capa cargada) y la salida, un GeoTIFF del mismo tamaño, y las celdas sin dato siguen sin dato.  La posición del ráster se toma de su cabecera, incluidos los GeoTIFF de tipo punto (aquellos cuyo anclaje es el centro del primer píxel y no su esquina), que de otro modo quedarían desplazados media celda.

Los menús de *Análisis del terreno* abren una ventana con los mismos controles de fondo. Cada ventana pide un MDT (archivo o capa cargada), la carpeta de resultados y los siguientes ajustes, según el producto.

| Control | Productos | Qué hace |
|---|---|---|
| Grados, Porcentaje | Pendiente | Unidad de la pendiente. |
| Dirección de la luz, Altura de la luz | Sombreado | Azimut en grados desde el norte en sentido horario (315 por defecto) y altura sobre el horizonte (45). |
| Radio | Posición topográfica (TPI), Apertura positiva, Apertura negativa, Factor de visión del cielo | Radio del entorno en unidades del mapa (10 en el TPI y 50 en el horizonte). |
| Direcciones | Apertura positiva, Apertura negativa, Factor de visión del cielo | En cuántas direcciones mira cada celda: 8 (por defecto), 16 o 32. |
| Superficie mínima que vierte | Red de drenaje, Subcuencas, Altura sobre el cauce | Superficie drenada (m²) que forma un cauce (10 000). |
| Flujo multidireccional (Freeman), Exponente | Acumulación de flujo, Índice de humedad (TWI) | Reparte el agua de cada celda entre todas las vecinas más bajas, en proporción a la pendiente elevada al exponente (1,1 por defecto), en lugar de dársela toda a una (D8). |
| Desbastar las depresiones con salida cerca, Profundidad máxima, Longitud máxima | Acumulación de flujo, TWI, Red de drenaje, Subcuencas, Altura sobre el cauce, MDT sin depresiones | Antes de rellenar, cada depresión de una celda se une con un canal mínimo a la primera celda más baja que encuentre a menos de la longitud máxima (100 m) sin rebajar nada más que la profundidad máxima (5 m). En *MDT sin depresiones (desbaste)* va siempre activado. |
| Observador X / Y, Altura de los ojos, Altura a ver, Alcance | Cuenca visual | Posición del observador en coordenadas del mapa, altura del ojo (1,7 m), altura sobre el suelo que debe verse (0 m) y hasta dónde mira (1000). |
| Bordes y huecos | Productos de ventana 3×3 | *Sin dato* (por defecto), *Repetir el borde* (da valor a las del borde) o *Rellenar con la celda central* (también a las vecinas de un hueco, aplanando la superficie ahí). |
| Factor Z | Todos | Multiplica las alturas cuando no están en las unidades de la celda; 1 si están en metros. |

La orden es `hipso terrain`, con `--product` para elegir el producto.

##### Relieve

Menú con *Pendiente* (inclinación en grados o porcentaje), *Orientación* (hacia dónde mira la ladera, en grados desde el norte), *Sombreado* (iluminación con la dirección y la altura de luz que se elijan), *Apertura positiva* (cuánto cielo ve cada celda, alta en cumbres), *Apertura negativa* (cuánto terreno la rodea por encima, alta en vaguadas) y *Factor de visión del cielo* (la fracción de cielo visible, de 0 a 1). Método: apartado 8.3, *Relieve*.

##### Forma del terreno

Menú con *Curvatura en planta*, *Curvatura de perfil* y *Curvatura total* (positivas en cumbres y lomas, negativas en vaguadas), *Rugosidad* (diferencia entre la celda más alta y la más baja de la ventana de 3×3), *Índice de rugosidad (TRI)* (media de las diferencias con las ocho vecinas), *Posición topográfica (TPI)* (altura menos la media del círculo de radio dado), *Crestas y drenaje* (traza las líneas de cresta o de drenaje) y *Curva hipsométrica* (qué fracción del área queda por encima de cada altura, de todo el MDT o de cada polígono). Método: apartado 8.3, *Forma del terreno*.

###### Crestas y drenaje

| Control | Qué hace |
|---|---|
| Líneas de | *Cresta* o *Drenaje*. |
| Superficie mínima que recoge | Una línea nace donde se recoge esta superficie (1000 m² por defecto). |
| Longitud mínima | Los tramos más cortos se descartan (30 m). |
| Suavizado | Pasadas de Chaikin; 0 sigue las celdas. |

Traza líneas 3D con el orden de Strahler (las cabeceras son 1; dos tramos del mismo orden que se juntan dan el siguiente), la longitud y la pendiente media de cada tramo. La orden es `hipso ridges`.

##### Hidrología

Menú con *Profundidad de depresiones* (cuánto hay que rellenar cada depresión para que el agua salga), *Acumulación de flujo* (superficie que vierte a cada celda), *Índice de humedad (TWI)*, *Red de drenaje* (celdas por las que vierte al menos la superficie mínima indicada), *Subcuencas*, *MDT sin depresiones (desbaste)* (el modelo con las depresiones desbastadas y rellenadas), *Altura sobre el cauce (HAND)* (lo que sube cada celda sobre el cauce al que drena), *Zonas encharcadas* (cada charco con su área, profundidad, volumen y cota de desborde) e *Inundación* (simula el agua de uno o varios niveles sobre el modelo). Método: apartado 8.3, *Hidrología*.

###### Zonas encharcadas

| Control | Qué hace |
|---|---|
| MDT | El modelo del terreno (archivo o capa cargada), en metros y en un sistema métrico (UTM). |
| Terreno | *Nivelado (cultivo)*: 5 cm de profundidad y 1 m² de área mínimos. *Irregular (monte)*: pide 15 cm, 4 m² y que el suelo bajo el charco sea casi llano, porque un MDT de monte tiene hoyos que no son charcos. *A medida*: valores propios. Son puntos de partida que conviene ajustar al MDT. |
| Profundidad mínima | Una mancha de agua menos honda que esto no es un charco. |
| Área mínima | Una mancha menor que esto no es un charco. |
| Suelo casi llano: pendiente media máxima | El suelo bajo el charco debe ser casi llano. |
| Descartar balsas y zanjas: área máxima, profundidad máxima | Quita las masas de agua mayores o más hondas, que son balsas o zanjas. |
| Suavizar el MDT antes | 0: no. En campos con caballones no conviene suavizar, porque borra las calles. |
| Resultados | *Ráster de charcos*, *Profundidad del agua*, *Polígonos (shp)* y *GeoPackage*. |

Se rellenan las depresiones hasta su punto de desborde, y cada mancha de agua más honda que el mínimo es un charco, con su área, profundidad, volumen y cota de desborde. La orden es `hipso ponds`.

###### Inundación

| Control | Qué hace |
|---|---|
| Origen del agua | *Uno o varios puntos* (un río, una rotura, el mar; un punto por línea, «x y» con coordenadas del mapa), *El borde del modelo* o *Bañera: sin conectividad* (se inunda todo lo que está bajo el nivel, llegue o no el agua). |
| Niveles | *Nivel* único o *Una serie* (*Desde*, *hasta*, *cada*; de menor a mayor, con paso positivo y 1000 niveles como máximo). |
| Medidos como | *Cota*, *Altura sobre la celda más baja* o *Altura sobre el origen*. |
| El agua pasa también por las esquinas de las celdas (8 vecinas) | Conectividad de 8 vecinos en lugar de 4. |
| Resultados | *Profundidad por nivel*, *Polígonos de la extensión* y *Tabla (CSV)*. Se guarda también el ráster de alcance, la cota mínima del agua que llega a cada celda, útil como mapa de peligro. |

El agua solo llena lo que puede alcanzar pasando por celdas que no superan el nivel: un hoyo detrás de una loma queda seco. La orden es `hipso flood`.

##### Visibilidad y rutas

Menú con *Cuenca visual* (qué celdas ve un observador a una altura y con un alcance dados) y *Ruta de menor coste* (el camino más barato entre puntos por pendiente, tiempo de marcha o un ráster de costes). Método: apartado 8.3, *Visibilidad y rutas*.

###### Ruta de menor coste

| Control | Qué hace |
|---|---|
| Origen, «x y» | Punto de partida, en coordenadas del mapa. |
| Paradas intermedias | Una por línea, opcional, en orden. |
| Varios destinos: ir al más barato | Con varios destinos, la ruta va al más barato. |
| Destino(s) | Uno por línea. |
| Qué cuesta | *La pendiente* (1 + (pendiente / referencia) ^ potencia por metro), *Tiempo de marcha a pie* (función de Tobler, que distingue subida y bajada), *Nada: la ruta más corta* o *Un ráster de costes por metro*. |
| Potencia, Pendiente de referencia | Con el modelo de la pendiente: exponente (2) y pendiente (10 %) a la que el coste por metro se duplica. |
| No cruzar pendientes mayores de | Las celdas más empinadas que esto (%) no se pueden cruzar. |
| Barreras | Polígonos que no se pueden cruzar. |
| Zonas preferidas | Polígonos donde el coste se multiplica por el factor indicado. |
| Guardar también el ráster de coste acumulado desde el origen | Escribe el coste de llegar a cada celda. |

Se mueve por las ocho celdas vecinas, de modo que la ruta puede ser hasta un 8 % más larga que la recta. Da una línea 3D con su longitud, pendientes, subida y bajada. La orden es `hipso leastcost`.

##### Sol y viento

Menú con *Radiación solar* (la energía que recibe cada celda de un MDT o de un modelo de superficie en un periodo, con las sombras del relieve y de lo que lo rodea), *Tejados solares* (los planos de los tejados de una nube clasificada y la energía solar de cada uno) y *Exposición al viento* (el índice de barlovento de Winstral). Método: apartado 8.3, *Sol y viento*.

###### Radiación solar

Calcula la irradiación de cada celda en kWh/m² con cielo despejado: la directa, la difusa, la reflejada o la suma de las tres, las horas de sol directo y, sin sombras, el índice de carga de calor de McCune y Keon. La latitud y la longitud salen del sistema de coordenadas del ráster (que ha de ser métrico), y el periodo se da en días del año.

Opciones de la ventana (orden `hipso solar`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| MDT o MDS | `INPUT` | archivo | ninguno | El modelo de alturas, en un sistema proyectado. Con un MDS las sombras incluyen edificios y árboles. **Obligatorio.** |
| Producto | `--product` | `total`, `direct`, `diffuse`, `reflected`, `hours`, `heat-load` | `total` | Qué se calcula: irradiación total, directa, difusa o reflejada (kWh/m²), horas de sol directo o índice de carga de calor. |
| Primer día del periodo (1–365) | `--from` | 1 a 365 | `1` | El 1 de enero es el 1 y el 21 de junio el 172. |
| Último día del periodo (1–365) | `--to` | 1 a 365 | `365` | Si es menor que el primero, el periodo cruza el fin de año. |
| Un día calculado de cada (días) | `--day-step` | 1 a 366 | `10` | Cada día calculado representa a los de su intervalo. |
| Paso del día (minutos) | `--step-min` | 1 a 240 | `30` | Separación de los instantes de cada día. |
| Latitud (°, vacío: la del ráster) | `--latitude` | grados | la del centro | Positiva al norte. |
| Longitud (°, vacío: la del ráster) | `--longitude` | grados | la del centro | Positiva al este. |
| Turbidez de Linke | `--linke` | 1 a 10 | `3` | 3 es un cielo limpio de zona templada; 5 o más, una atmósfera cargada. |
| Cielo despejado medio (0–1) | `--clear` | 0 a 1 | `1` | Multiplica la irradiancia: es la nubosidad media del periodo. |
| Albedo del entorno (0–1) | `--albedo` | 0 a 1 | `0,2` | Solo para la irradiación reflejada y el total. |
| Alcance de la sombra (m) | `--radius` | metros | `1000` | Hasta dónde se busca lo que da sombra. |
| Direcciones del horizonte | `--directions` | 8 a 180 | `36` | En cuántas direcciones se mide el horizonte de cada celda. |
| Factor Z | `--z-factor` | número positivo | `1` | Multiplica las alturas cuando no están en metros. |

El resultado es un GeoTIFF (`…_solar.tif` para el total) del tamaño de la entrada. Una celda vacía sigue vacía.

###### Tejados solares

Busca los planos de los tejados de una nube con los edificios clasificados (clase 6) y calcula, para cada uno, su pendiente, su orientación, su superficie real y la energía solar que recibe, con las sombras de los edificios y de los árboles de la propia nube. Es un estudio previo de potencial fotovoltaico.

Opciones de la ventana (orden `hipso solar-roofs`; las del Sol son las de *Radiación solar*):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| Nube con edificios clasificados | `INPUT` | archivo | ninguno | LAS, LAZ o COPC. **Obligatoria.** |
| Clase de edificio | `--class` | 0 a 255 | `6` | Clase de los puntos que forman los tejados. |
| Entorno de la normal (m) | `--neighbourhood` | metros | `1` | Radio con el que se estima la normal de cada punto. |
| Giro máximo de la normal (°) | `--angle` | 0 a 45 | `10` | Lo que puede girar la normal de un punto respecto de la del plano para unirse a él. |
| Distancia máxima al plano (m) | `--distance` | metros | `0,12` | Lo que puede alejarse un punto del plano. |
| Puntos mínimos por plano | `--min-points` | entero | `30` | Menos puntos que estos no forman un plano. |
| Superficie mínima del plano (m²) | `--min-area` | m² | `4` | Los planos menores se descartan. |
| Celda del modelo de superficie (m) | `--cell` | metros | `0,5` | Celda del modelo sobre el que se calcula la sombra. |
| Irradiación mínima útil (kWh/m²) | `--min-kwh` | número | `1000` | Una celda es útil si llega a esta irradiación en el periodo. |
| Rendimiento del panel (0–1) | `--efficiency` | 0 a 1 | `0,20` | Para la energía eléctrica estimada. |
| Pérdidas del sistema (0–1) | `--losses` | 0 a menos de 1 | `0,14` | Cables, inversor y suciedad. |
| Alcance de la sombra (m) | `--radius` | metros | `150` | Hasta dónde se busca lo que da sombra. |

Escribe una capa con un polígono por plano (`area_m2`, `pend_gr`, `orient_gr`, `puntos`, `kwh_m2`, `util_m2` y `kwh_pv`) y, junto a él, `…_kwh.tif` con la irradiación de las celdas de tejado.

###### Exposición al viento

Calcula el índice de pendiente de barlovento de Winstral para un viento que sopla de una dirección: positivo donde algo más alto protege del viento, y negativo donde todo lo que hay a barlovento es más bajo.

Opciones de la ventana (orden `hipso wind-exposure`):

| En la ventana | Opción | Valor | Por defecto | Qué hace |
|---|---|---|---|---|
| MDT o MDS | `INPUT` | archivo | ninguno | **Obligatorio.** |
| De dónde sopla (° desde el norte) | `--direction` | grados | `270` | 270 es un viento del oeste. |
| Medio ancho del sector (°) | `--window` | 0 a 45 | `15` | Se promedian rayos repartidos a cada lado de la dirección. |
| Distancia de búsqueda (m) | `--radius` | metros | `300` | Hasta dónde se busca a barlovento. |
| Factor Z | `--z-factor` | número positivo | `1` | Multiplica las alturas cuando no están en metros. |

El resultado es un GeoTIFF (`…_viento.tif`) con el índice en grados.

##### Volúmenes

Menú con *Volumen sobre MDT* (volumen entre una superficie y el terreno, celda a celda), *Cubicación de pilas* (volumen de cada pila de material) y *Desmonte y terraplén* (la tierra a quitar y a añadir para llegar a una cota o a una superficie de proyecto). Método: apartado 8.3, *Volúmenes*.

###### Volumen sobre MDT

| Control | Qué hace |
|---|---|
| Fuente | Un desplegable: *CHM de cada nube* (alturas sobre el suelo), *MDS menos MDT (de cada nube)* o *MDS sobre una cota horizontal* (*Cota de referencia*). Con un CHM las alturas ya son sobre el suelo y no hace falta MDT. Esta ventana trabaja con las nubes abiertas: cada una busca sus rásteres (CHM, MDS, MDT) en su carpeta de resultados, y si se prefiere otro, el campo *CHM* (o el que corresponda) permite elegirlo a mano. Sin nubes cargadas pide abrir una. |
| Altura mínima que cuenta (m) | Las celdas más cerca del MDT que esto no suman: quita el ruido del terreno. |
| Zonas | *Todo el ráster*, *AOI dibujadas* (los polígonos de las capas de polígonos visibles, un volumen por cada uno) o *Polígonos de un archivo vectorial* (el resultado es la capa con los volúmenes en su tabla). |

El volumen es V = Σ (altura de la superficie − MDT) · celda². Las celdas por encima del MDT suman al volumen sobre él y las que quedan por debajo, al volumen bajo él (vaciados). Todas las hojas dan una sola tabla (`.csv`); con polígonos de un archivo, una copia de la capa con `Area_m2`, `Vol_sobre`, `Vol_bajo`, `Vol_neto`, `H_media`, `H_max` y `Sin_MDT`.

###### Cubicación de pilas

| Control | Qué hace |
|---|---|
| Modelo de superficie | El MDS, en un sistema métrico. |
| Contornos de las pilas | Capa de polígonos, uno por pila. El contorno debe rodear el pie de la pila: lo que mida a lo largo de él se toma como suelo. |
| Superficie base | *Plano ajustado al contorno (mínimos cuadrados)*, *Cota más baja del contorno*, *Cota mediana del contorno*, *Superficie interpolada desde el contorno*, *Cota fija* o *MDT del terreno de partida*. |
| Altura mínima | Las celdas más bajas que esto sobre la base no cuentan. |
| Densidad del material | Casilla con un valor: con ella marcada, la tabla da también la masa de cada pila. |
| Resultados | *Tabla (CSV)*, *Superficie base* y *Altura sobre la base*. |

Mide por pila el volumen, el área en planta y sobre la pendiente, y la altura media y máxima. El volumen se decide por el centro de cada celda: el error es del orden del perímetro por media celda por la altura del borde, y baja con celdas más finas. La orden es `hipso piles`.

###### Desmonte y terraplén

| Control | Qué hace |
|---|---|
| Terreno existente | El MDT de partida. |
| Diseño | *Otro modelo (un MDT de diseño)*, *Plano horizontal a una cota* o *Plano inclinado*. |
| Cota | Cota del plano horizontal. |
| Cota en el origen, Pendiente, Hacia, Origen X / Y | Plano inclinado: cota en un punto, pendiente y orientación hacia la que baja (grados desde el norte, en sentido horario, como correría el agua), con las coordenadas del mapa del punto de origen. |
| Polígonos | Opcional: un resultado por polígono. |
| Tolerancia | Las diferencias de hasta esta cantidad cuentan como sin cambio (0,05 m). |
| Resultados | *Tabla (CSV)* y *Ráster de clases*. |

La diferencia es diseño menos terreno: positiva es terraplén y negativa es desmonte. La orden es `hipso cutfill`.

#### Ráster → Aprendizaje automático

Cuatro herramientas, en este orden: *Comprobar datos*, *Agrupación*, *Clasificación/regresión* y *Aplicar modelos*. *Agrupación* no necesita muestras; *Clasificación/regresión* sí. *Aplicar modelos* sirve para los modelos de los dos.

##### Comprobar datos

Revisa las muestras y los rásteres antes de entrenar: celdas vacías, equilibrio de clases, normalidad, correlación entre variables, colinealidad y autocorrelación espacial, y dice qué le importa a cada método. Método: apartado 8.4, *Comprobar datos*.

| Control | Qué hace |
|---|---|
| Rásteres | Los rásteres con las variables; cada banda es una variable. |
| Capa de muestras | Capa de puntos o polígonos con la respuesta. |
| Campo de la respuesta | Campo de la capa con la clase o el valor, y si es una *clase* o un *valor* numérico. |

El informe sale en el registro. No escribe ningún archivo.

##### Agrupación

Agrupa los píxeles de unos rásteres sin necesidad de muestras. Se pueden dar rásteres con otra celda, otra extensión y otro sistema de coordenadas: antes de leerlos se igualan a una rejilla común (apartado 8.4).

Agrupa los píxeles con *k-medias* o con *ISODATA* y escribe un ráster de grupos. Los grupos se aprenden con una muestra de píxeles y se asignan a todo el ráster por franjas. Antes de agrupar, el registro da la comprobación de los datos (normalidad y colinealidad), que importa aquí porque estos métodos son sensibles a la escala y a las variables repetidas. Método: apartado 8.4, *Agrupación*.

| Control | Qué hace |
|---|---|
| Rásteres | Los rásteres con las variables; cada banda es una variable. |
| Celda | *Fina* (la del ráster de celda más pequeña), *gruesa* (la del de celda más grande) o un número en las unidades del sistema. |
| Método | *k-medias*, con un número fijo de grupos, o *ISODATA*, que parte de ese número y divide o une grupos. |
| Grupos | Número de grupos (de partida en ISODATA). |
| Guardar el modelo | Guarda los grupos como modelo (JSON) para asignarlos a otros rásteres con *Aplicar modelos*. |
| Comprobar variables y rejilla | Abre las cabeceras de los rásteres, sin leer píxeles, y enseña la rejilla común (tamaño y celda), las notas sobre lo que se ha remuestreado y una tabla con cada variable, el ráster y la banda de donde sale. Si cambias los rásteres o los ajustes, la tabla avisa de que ya no corresponde. |
| Ajustes avanzados | Plegados por defecto: zona que cubre, sistema de coordenadas, valor sin datos, semilla, mínimo y máximo de grupos, tamaño mínimo, dispersión para dividir y distancia para unir (ISODATA), sembrados (k-medias) y píxeles de muestra. |
| Salida | GeoTIFF de grupos (`…_grupos.tif`). |

Los tres últimos botones comparten los controles de la rejilla común de *Agrupación* y la tabla de variables. *Clasificación/regresión* usa muestras de puntos o de polígonos y aplicar lo lleva a rásteres enteros.

##### Clasificación/regresión

Entrena un *bosque aleatorio* o un *boosting* de árboles (como XGBoost) con muestras de puntos o de polígonos, para clases o para valores continuos. Reserva una parte de las muestras para probar el modelo y escribe las métricas en el registro. Guarda el modelo como JSON. Método: apartado 8.4, *Clasificación/regresión*.

| Control | Qué hace |
|---|---|
| Rásteres, celda y tabla de variables | Como en *Agrupación*. |
| Capa de muestras y campo | La capa de entrenamiento y el campo con la clase o el valor; *clase* o *valor* según lo que se estime. |
| Método | *Bosque aleatorio* o *Boosting*. |
| Parte para la prueba | Fracción de las muestras que no se usa para entrenar (30 % por defecto). |
| Importancia que se conserva | Se conservan las variables que suman este porcentaje de la importancia por permutación; 100 las conserva todas. |
| Ajustes avanzados | Plegados por defecto. El reparto entre entrenamiento y prueba (*por elemento*, el valor por defecto, en el que todos los píxeles de un polígono van al mismo lado; *por bloques* o *por celda*), los topes de muestras por clase y por polígono, y los parámetros del método elegido: del bosque (árboles, profundidad, muestras mínimas por hoja, variables por división y muestras por árbol) o del boosting (rondas, tasa de aprendizaje, profundidad, regularización, ganancia mínima, submuestreo de filas y de variables, y parada temprana). Solo se ven los del método elegido. |
| Salida | Modelo (JSON). |

##### Aplicar modelos

Aplica un modelo guardado, de *Clasificación/regresión* o de *Agrupación*, a otros rásteres. Escribe un ráster de clases, de valores o de grupos. Método: apartado 8.4, *Aplicar modelos*.

| Control | Qué hace |
|---|---|
| Modelo | El archivo JSON. |
| Rásteres | Las mismas variables que en el entrenamiento, en el mismo orden; si los nombres de banda coinciden se unen por nombre. |
| Confianza | Escribe también la probabilidad de la clase elegida. |
| Comprobar variables y rejilla | Como en *Agrupación*, y además dice si las variables se unen por nombre o por posición, avisa si la celda no es la del entrenamiento y marca cuáles usa el modelo. |
| Salida | GeoTIFF (`…_modelo.tif`). |

### 4.8 Pestaña Flujos

La pestaña *Flujos* abre el constructor de flujos, un lienzo donde cada herramienta es un nodo y cada archivo que una produce y otra consume es un hilo. Sustituye el área de vistas mientras está activa, y los trabajos en marcha siguen al cambiar de pestaña. El funcionamiento del lienzo (paleta, puertos, estrellas, problemas y ejecución) está en el apartado 13, *El constructor de flujos*; aquí se explican sus botones.

#### Flujos → Flujo

##### Nuevo flujo

Vacía el lienzo para empezar otro flujo.

##### Abrir flujo

Abre un archivo `.model.json` guardado.

##### Guardar flujo

Guarda el flujo en su archivo, o pide uno si aún no lo tiene.

##### Ejemplos

Botón con menú. Carga uno de los dieciocho flujos que trae el programa. Los seis primeros son *MDT, CHM y árboles*, *MDT y derivados del terreno*, *Volumen de acopios*, *Inventario por área*, *Cambio entre dos fechas* y *Estadística por rodales*; los doce siguientes, *Clasificar y modelos de superficie*, *Entrega de la nube*, *Control de calidad del MDT*, *Estructura del dosel*, *Huecos del dosel*, *Árboles en 3D*, *Rodalización por objetos*, *Afección sobre rodales*, *Aptitud por pendientes*, *Hidrología*, *Inventario TLS* y *Desmonte y terraplén*. Son el mejor punto de partida porque se ven funcionar enseguida; los de los dos primeros grupos están en `docs/recetas/flujos` y `docs/recetas/flujos-extra`.

##### Guardar flujo como…

Guarda el flujo con otro nombre.

#### Flujos → Ejecución

##### Ejecutar

Ejecuta el flujo en segundo plano. No empieza mientras la lista de problemas bajo el lienzo no esté vacía. Cada nodo muestra su estado (en curso, hecho o con error), y lo que falla se anota y lo demás sigue (véase *Cortes, fallos y archivos en mal estado*, capítulo 13).

##### Cancelar

Detiene el proceso en marcha y borra lo escrito a medias.

#### Flujos → Edición

##### Deshacer y Rehacer

Deshacen y rehacen los cambios en el lienzo (Ctrl+Z y Ctrl+Y).

##### Duplicar

Duplica los nodos seleccionados (Ctrl+D).

##### Quitar nodos

Quita los nodos seleccionados (Supr).

#### Flujos → Vista

##### Ordenar

Coloca los nodos en columnas según su distancia a las entradas.

##### Encuadrar

Pone todos los nodos a la vista.

### 4.9 El panel lateral

El panel lateral tiene cinco pestañas (*Contenido*, *Catálogo*, *Información*, *Edición* y *Simbología*) que se eligen con cinco iconos en lo alto del panel (capas, carpeta, información, lápiz y paleta, por ese orden), con su nombre al pasar el ratón y a la derecha del icono de la pestaña abierta, y que se pueden usar a la vez que la cinta, de manera que *Ver* y las herramientas de edición están abiertas simultáneamente. Lo que muestran *Edición* y *Simbología* depende de la capa elegida en *Contenido*.

#### Panel → Contenido

*Contenido* funciona como la tabla de contenidos de un SIG y su árbol es el orden de dibujo: lo de arriba se dibuja encima.

##### Buscar en el contenido

Filtra el árbol por nombre.

##### Abrir, plegar leyendas y Mostrar todo

Los botones de la cabecera del panel, junto al buscador. *Abrir* añade archivos, y *Mostrar todo* enciende todas las capas. El par *−* y *+* pliega o despliega las leyendas de golpe, sin ir de una en una: con varias capas seleccionadas actúa sobre ellas y, si no, sobre todas las capas (la ayuda del botón lo dice). Es el único par de botones de plegado, tanto con selección como sin ella.

##### El árbol

El árbol tiene tres raíces: *Mapa* (su casilla muestra u oculta todo), las capas (vectoriales, rásteres e imágenes) y el grupo *Nubes de puntos*. El grupo de nubes se comporta como un elemento más y se sube o se baja entero por encima o por debajo de las capas, arrastrándolo o con el menú *…* de su fila. Dentro del grupo, cada nube se arrastra a otro puesto: donde dos nubes se solapan se ve la que está más arriba, y los proyectos guardan ese orden. Los rásteres e imágenes nuevos se colocan bajo las nubes, y las capas vectoriales sobre ellas. Las capas de servicios web y, la última, el mapa base, si se ha cargado, van al final del árbol (apartado 4.10). Cada fila tiene su flecha de despliegue (las capas con simbología por valores muestran sus clases debajo), su casilla de visibilidad, su símbolo y su nombre. Una casilla a medias en un grupo indica que solo algunos de sus elementos se ven. Además de los de nubes, hay grupos de capas con nombre propio (apartado *Grupos*), que cuelgan de una fila con su flecha y su casilla. Las casillas de las nubes valen para cualquier número de ellas: cada una se enciende y se apaga por separado hasta la 255, y de la 255 en adelante todas comparten casilla.

En una capa con *Valores únicos*, cada clase de la leyenda desplegada lleva su propia casilla, que la oculta o la muestra en el mapa, y un doble clic sobre ella abre la ventana de categorías (apartado *Categorías*) con esa clase elegida.

##### Acciones de una fila

Un clic selecciona la fila y un doble clic hace zoom a ella. Con el ratón encima aparecen sus acciones como iconos: en una capa, *Tabla de atributos* (si es vectorial), *Zoom a la capa* y *Quitar la capa*; en una nube, *Zoom a esta tesela* y *Cerrar esta nube*; en el grupo de nubes, *Zoom a todas las nubes* y *Cerrar todas las nubes*. El botón derecho sobre una fila abre su menú, que depende de ella.

| Fila | Opciones del botón derecho |
|---|---|
| Capa vectorial | *Zoom a la capa*, *Tabla de atributos*, *Filtrar…* (apartado 9.1), *Tablas del GeoPackage…* (en una capa de GeoPackage), *Editar* o *Parar edición*, *Guardar cambios*, *Guardar como…*, *Copiar simbología*, las dos formas de *Pegar simbología*, *Cambiar el nombre…*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Quitar*. |
| Imagen | *Zoom a la capa*, *Bandas e índices…*, *Copiar simbología*, las dos formas de *Pegar simbología*, *Cambiar el nombre…*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Quitar*. |
| Ráster de una banda | *Zoom a la capa*, *Copiar simbología*, las dos formas de *Pegar simbología*, *Cambiar el nombre…*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Quitar*. |
| Escena de Gaussian Splatting | *Abrir el visor*, *Cambiar el nombre…*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Quitar*. |
| Grupo de nubes (*Nubes de puntos*) | *Subir en el orden de dibujo*, *Bajar en el orden de dibujo*, *Ver todas*, *Zoom a todas las nubes*, *Procesar por lotes todas las nubes…*, *Agrupar todas las nubes* y *Cerrar todas las nubes*. Los dos del medio solo salen con más de una nube. |
| Grupo de capas | *Cambiar el nombre…*, *Procesar por lotes…*, *Mostrar el grupo*, *Ocultar el grupo*, *Zoom al grupo*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Deshacer el grupo* (las capas se quedan abiertas, sin agrupar). |
| Grupo de nubes con nombre | *Cambiar el nombre…*, *Procesar por lotes…*, *Ver solo este grupo* y *Cerrar las nubes del grupo*. |
| Una nube | *Zoom a esta tesela*, *Ver solo esta nube*, *Sacar del grupo* (si está en uno), *Ver en el visor de splats*, *Cambiar el nombre…*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo* y *Cerrar esta nube*. |
| Varias capas seleccionadas | *Agrupar las n capas*, *Procesar por lotes las n capas…*, *Sacar las n capas de su grupo*, *Mostrar*, *Ocultar*, *Zoom a las capas*, *Subir en el orden de dibujo*, *Bajar en el orden de dibujo*, *Quitar* y las dos formas de *Pegar simbología*, sobre todas a la vez. |
| Varias nubes seleccionadas | *Agrupar las n nubes* y *Procesar por lotes las n nubes…*. |

Un aviso (⚠) delante del nombre indica que la capa o la nube está en otro sistema de coordenadas, y al dejar el ratón encima se dice cuál. Un lápiz (✎) marca la capa que se está editando, y cambia a un tono anaranjado cuando quedan cambios sin guardar.

##### Copiar y pegar la simbología

El estilo de una capa se lleva a otras con el botón derecho: *Copiar simbología* en la capa de origen y, en la de destino (o sobre varias capas seleccionadas), una de las dos formas de pegarla. La diferencia entre ambas está en los valores. Con *Pegar simbología (mismos valores)* la capa recibe los cortes, el mínimo y el máximo de la de origen, de manera que un mismo color significa lo mismo en las dos, que es lo que se necesita para comparar hojas contiguas o dos fechas. Con *Pegar simbología (rango propio)* recibe el estilo, pero los valores se calculan sobre sus datos.

Las bandas de una imagen y los campos de una capa vectorial se emparejan por su nombre, aunque estén en otro orden, y si alguno falta se avisa en el Registro. Entre un ráster de una banda y una imagen pintada con una sola banda pasan la rampa, su inversión y el rango. Entre una capa vectorial y un ráster no pasa nada, porque no hay estilo común que trasladar.

##### Cambiar el nombre

*Cambiar el nombre…* renombra una capa, un ráster o una nube; en un grupo cambia solo su nombre en el panel (también con el lápiz de su fila), sin tocar ningún archivo. El nombre es el del fichero, de modo que el cambio se hace en el disco, junto con los archivos que lo acompañan (el `.shx`, el `.dbf` y el `.prj` de un shapefile, o el `.aux.xml` y el archivo de coordenadas de un ráster). La ventana lo advierte antes de actuar, porque el cambio es irreversible, y los proyectos u otros programas que usaran el nombre anterior dejan de encontrar el archivo. El proyecto abierto se pone al día, pero hay que guardarlo. Nunca se sobrescribe un archivo existente. No se puede renombrar mientras corre un proceso, ni una nube con ediciones de puntos sin guardar, que quedarían ligadas al nombre anterior. Una capa que solo está en memoria cambia únicamente de nombre.

##### Selección de varias capas

Con Ctrl (o Cmd) y clic se añade o se quita una capa de la selección, y con Mayús y clic se marca el rango entre la última seleccionada y la pulsada. Con dos o más aparece sobre el árbol una barra con los botones para agruparlas, procesarlas por lotes, mostrarlas, ocultarlas, hacer zoom a todas, subirlas, bajarlas y quitarlas, y el menú *…* de cualquiera de ellas ofrece lo mismo. La casilla de visibilidad de una capa de la selección enciende o apaga toda la selección, y arrastrar una de ellas mueve el bloque entero conservando el orden entre sí. Las nubes tienen su propia selección múltiple, con las mismas teclas: la barra que aparece con dos o más nubes seleccionadas solo ofrece agruparlas y procesarlas por lotes, y el resto de acciones sobre una nube se hacen una a una o con las del grupo.

##### Grupos

Un grupo reúne capas (o nubes) que se tratan igual, como las hojas de una misma zona o las escenas de un mismo satélite. Se crea seleccionando dos o más y pulsando *Agrupar* en la barra de selección, o con el menú *…* (*Agrupar las n capas*, *Agrupar las n nubes*, o *Agrupar todas las nubes* en la fila *Nubes de puntos*). El grupo recibe un nombre por defecto (*Grupo 1*, *Grupo 2*…) que se cambia con el lápiz de su fila o con *Cambiar el nombre…*, y el panel lo muestra como una fila desplegable con las capas dentro. Una capa pertenece como mucho a un grupo. Con *Sacar del grupo* sale una, y con *Deshacer el grupo* se disuelve entero sin cerrar nada. Un grupo de capas se sube, se baja, se muestra, se oculta y se enfoca en bloque; arrastrarlo mueve todas sus capas a la vez. Un grupo de nubes se comporta igual, y *Ver solo este grupo* deja encendidas únicamente sus nubes. Dentro de *Nubes de puntos*, las nubes de un grupo quedan juntas en el orden de dibujo. Cuando se cierra la última capa de un grupo, el grupo desaparece, y los proyectos guardan los grupos con su nombre y sus miembros.

##### Procesar por lotes

Aplica la misma herramienta, con las mismas opciones, a cada capa de un grupo o de una selección, sin abrir la ventana de la herramienta tantas veces como capas haya. Se abre desde el botón *Procesar por lotes* de la barra de selección, desde el menú *…* de un grupo, de varias capas o de varias nubes, o desde *Procesar por lotes todas las nubes…* en la fila *Nubes de puntos*.

La ventana *Procesar por lotes · nombre* sigue la forma de toda ventana de proceso (apartado 4.1). Arriba dice cuántas capas son y, plegada, la lista de ellas (*Ver las capas*). *Herramienta* es un desplegable con un filtro por nombre, que ofrece solo las herramientas que valen para ese tipo de capas (ráster, vectoriales o nubes). Al elegir una aparecen sus opciones, las mismas que en la línea de órdenes y en su propia ventana, y lo que falta por elegir lo dice el botón de abajo; las de una sola entrada se rellenan solas con cada capa. Al pie están *Guardar en* y el botón *▶ Procesar n capas*, que mientras corre muestra el avance (*k de n*, el tiempo y la última capa terminada) y permite detener el lote.

Cada capa se procesa por separado, en procesos de `hipso` simultáneos: se lanzan tantos como caben según el tamaño de las capas y los hilos del equipo, y cada uno recibe su parte de los hilos, de modo que el lote no compite consigo mismo. Si una capa falla, las demás siguen: al terminar, el lote dice cuántas se procesaron y cuántas fallaron, y el *Registro* da el motivo de cada fallo. Los resultados se abren en el mapa como un grupo nuevo, de nombre *grupo · herramienta*, que se puede procesar a su vez.

No todas las herramientas se pueden aplicar capa por capa, y eso no es un fallo de la herramienta. La sección plegable *Herramientas que no admiten lote (n)* las lista con el motivo de cada una: las que por naturaleza trabajan con todo el conjunto a la vez (unir, mosaicos, apilar, comparar dos capas…), las que necesitan una entrada de un tipo que el grupo no tiene y las que son de importación o de topología. Esas se usan desde su ventana.

###### Aplicar a

Toda ventana de proceso lleva la fila *Aplicar a*, una sola vez, siempre en el mismo sitio y con el mismo aspecto: justo bajo la descripción y los avisos, antes de cualquier entrada. Qué ofrece depende de lo que la herramienta puede hacer, pero nunca se omite, para que no parezca que falta algo.

En las herramientas que parten de una capa (rásteres, vectoriales, terreno, hidrología…), la primera opción es *Un elemento*, que es lo habitual y deja la ventana como siempre; las demás son los grupos abiertos que le sirven (*Grupo «nombre» (n)*) y la selección de varias capas del explorador (*Selección (n)*). Con una sola capa seleccionada sale *Capa seleccionada*: al elegirla, la ventana la toma como entrada principal y la fila vuelve a *Un elemento*, como lo que hace *De las capas cargadas*. En las que parten de nubes, la primera opción es *Todas las nubes abiertas*, y las demás son los grupos de nubes y la selección de nubes. Si no hay ningún grupo ni selección que valga, la fila lo dice debajo y explica cómo conseguirlos (agrupar o seleccionar con Ctrl o Cmd y clic). Debajo van siempre los nombres de las capas a las que se aplicará (las cuatro primeras y el resto contado; la lista entera aparece al pasar el ratón).

Con un grupo o una selección elegidos en una herramienta de capas, la ventana deja de pedir las entradas de un elemento y solo queda el botón principal, que pasa a ser *Procesar el grupo «nombre»* (o *Procesar la selección*) y abre el lote con la herramienta y sus ajustes fijos ya puestos (el producto de una ventana de terreno, por ejemplo); la carpeta de resultados y el resto de opciones se piden en la ventana del lote, donde cada capa hace de la primera entrada de la herramienta. Con un grupo o una selección de nubes en una herramienta de nubes no se abre ningún lote: cada nube se procesa por separado, una tras otra, en la propia ventana (en *Unir nubes*, *Separación entre pasadas* y *Densidad de Voronoi*, que trabajan con todas a la vez, las nubes elegidas se tratan juntas). *Índices espectrales* ofrece, además de *Un elemento*, los grupos de imágenes y la selección de imágenes, con el botón *Calcular índice en el lote…*, que lanza el cálculo del índice sobre todas ellas con las bandas elegidas en la primera.

Las herramientas que no se pueden aplicar capa por capa (unir, apilar, igualar, mosaicos, OBIA, los modelos de transición…) muestran la fila desactivada, con *Todas las capas a la vez* y el motivo debajo: no es un fallo de la herramienta, sino que por naturaleza trabaja con todo el conjunto.

#### Panel → Catálogo

El *Catálogo* muestra las carpetas del disco como un árbol, para encontrar los archivos y abrirlos en el mapa sin pasar por el diálogo del sistema. Solo enseña las subcarpetas y los archivos que HIPSO sabe abrir (nubes, rásteres, capas vectoriales, tablas y proyectos), cada uno con una etiqueta de su tipo (*NUBE*, *RÁST*, *VECT*, *TABL* y *PROY*). Cada carpeta se lee en segundo plano la primera vez que se despliega, de modo que un disco externo y lento no bloquea la ventana, y el botón *↻* vuelve a leer las carpetas desplegadas.

##### Carpeta de resultados

La carpeta de resultados es la que todas las ventanas de herramientas proponen en *Guardar en*, sea cual sea la herramienta. Se fija con el botón derecho sobre una carpeta (*Fijar como carpeta de resultados*), se marca con una estrella y *Quitar*, en la cabecera del catálogo, la deja sin fijar. Sin carpeta fijada, cada resultado se guarda junto a su entrada, o donde se indique en la propia herramienta, que siempre puede cambiarla.

Es una carpeta del proyecto: se guarda en el archivo `.hipso` y se recupera al abrirlo. Como los procesos escriben en ella, es también el primer sitio donde se buscan el MDT, el CHM y el MDS de cada nube (los de nombre `nube_mdt…`, `nube_chm…` y `nube_mds…`), además de junto a la nube y entre los rásteres cargados, de manera que no hace falta indicar esas carpetas aparte.

##### Favoritos

*Añadir carpeta…* fija una carpeta del disco como favorita, para tenerla siempre a mano. Los favoritos se recuerdan entre sesiones y valen para todos los proyectos; el botón derecho sobre uno ofrece *Quitar de favoritos*.

##### Carpetas recientes

Las carpetas de los últimos archivos abiertos, hasta cinco, para volver rápido a donde se estaba trabajando.

##### Abrir un archivo

Un clic en un archivo lo selecciona, y al pie del catálogo se ven su nombre, su ruta, su tamaño y su tipo. Un doble clic, *Añadir al mapa* en el botón derecho o *Abrir en el mapa* lo abren, y también se puede arrastrar hasta el mapa. El botón derecho ofrece además *Copiar la ruta*.

#### Panel → Información

Muestra el informe de los datos: puntos, extensión, densidad, clases, retornos, fechas, sistema de coordenadas y avisos, y el de los rásteres y capas cargados. Tiene dos botones.

Los avisos del informe cubren: la cabecera que declara un número de puntos distinto del leído; los datos que sobran tras los puntos declarados (un archivo pegado a otro); los números de retorno 0 o mayores que los de su pulso; las extensiones de la cabecera que no coinciden con los puntos, con el eje y las cifras (las órdenes que recortan a la cabecera perderían puntos); el sistema de coordenadas en pies, con la densidad y las áreas ya en metros; el recuento de retornos de la cabecera que no es el real; y el sistema sin declarar. Las extensiones salen en pies o metros según el sistema, y la densidad y las áreas siempre en metros.

##### Analizar de nuevo

Vuelve a calcular el informe, útil tras editar o añadir datos.

##### Copiar todo

Lleva el informe entero al portapapeles. El botón derecho sobre el texto copia lo seleccionado.

#### Panel → Edición

*Edición* reúne todas las ediciones y cambia con lo que esté elegido en *Contenido*: con una o varias nubes de puntos (o nada) muestra la edición de puntos, y con una capa vectorial, su edición. Con un ráster o una imagen avisa de que no tienen herramientas de edición. En la parte superior se lee qué se está modificando (el nombre de la capa o el de la nube, o cuántas nubes hay cargadas, porque la edición de puntos vale para todas).

##### Edición de nubes de puntos

El panel se divide en *Selección*, *Editar* e *Historial*. Las ediciones no tocan el archivo original: se guardan al escribir una nube nueva.

La **Selección** tiene doce herramientas, que se eligen por su icono: *Seleccionar con rectángulo*, *con polígono*, *con lazo* y *con círculo*, *Pincel redondo* y *Pincel cuadrado* (arrastrar para pintar, los puntos tocados se seleccionan, y las teclas [ y ] cambian el tamaño, en planta y en perfil), *Seleccionar todo lo que queda sobre* o *bajo una línea del perfil*, *Seleccionar cerca de una línea*, *Clasificar a lo largo de una línea*, *Seleccionar con plano local* y *Varita mágica* (esta última se explica en su propio apartado).

Cuando una herramienta de selección está activa, el botón izquierdo dibuja la selección y el giro de la vista 3D pasa al botón central. *Todo* (Ctrl+A) selecciona todos los puntos, *Invertir* (Ctrl+I) invierte la selección y *Quitar* (Esc) la limpia. *Combinar selección* decide qué pasa con una selección nueva: *Nueva* sustituye a la anterior, *Añadir* (Mayús) la suma, *Restar* (Alt) la quita e *Intersecar* (Ctrl) deja solo lo común.

*Rebanada en 3D ±* limita la selección en profundidad. *Aislar selección* fija un foco: deja a la vista solo lo seleccionado, con toda su densidad, y limita a ello las ediciones, sin crear ningún archivo; *Volver a la nube* lo quita. *Filtro de atributos de las selecciones* acota la selección por atributos. Las selecciones, y con ellas *Eliminar* y *Cambiar clase*, solo alcanzan los puntos que los filtros de *Ver → Visualización → Filtros* dejan ver (las clases marcadas en *Clases y colores…*, los retornos marcados y el rango de cotas): lo que está oculto no se selecciona ni se edita. El filtro por archivo no cuenta. Las ediciones también se ven al acercar la vista, donde el visor vuelve a leer la nube con todo su detalle. Debajo se indica cuántos puntos están seleccionados en pantalla y cuántos equivalen en el archivo.

###### Herramientas de línea del perfil

Las herramientas de línea trabajan en la ventana del perfil: solo están activas con el perfil abierto (*2D + perfil* o *2D + perfil + 3D* en *Ver*); si aún no hay caja, al elegirla se pasa a trazarla con tres clics en la planta y la herramienta se activa sola al terminar. En el perfil, la línea se traza arrastrando (una recta) o con un clic por vértice y doble clic, Intro o botón derecho para acabar (una línea quebrada, con los vértices marcados y una indicación en el propio perfil, que sigue por ejemplo un cable que cuelga entre dos postes); la línea se ordena por la distancia a lo largo de la caja. *Cerca* es lo que queda a no más de una tolerancia por encima (↑) y por debajo (↓) de la línea. *Clasificar a lo largo de una línea* hace de una vez lo que haría falta en tres selecciones: con un solo trazo, lo que queda sobre, cerca y bajo la línea pasa a la clase que se elija para cada tramo (cada tramo se puede dejar sin tocar). Las tres franjas no se solapan, el filtro de atributos limita qué puntos se tocan y la operación se deshace y se rehace de una vez, aunque en el historial salga como tres ediciones.

###### Plano local

*Seleccionar con plano local* (solo en la planta) hace un clic: ajusta un plano, o una curva de segundo grado, a los puntos de una clase (por defecto, el suelo) que caen en un círculo de radio elegido, y selecciona los puntos que quedan *sobre* él, *bajo* él o *cerca* de él, a más o a menos de una tolerancia en metros o en desviaciones típicas del ajuste. Sirve para quitar ruido bajo el suelo, vegetación pegada al terreno o para añadir puntos al suelo, con *Cambiar clase* o *Eliminar* después. El ajuste se hace al hacer clic con todos los puntos del círculo, aunque la vista muestre solo una muestra de la nube (véase *Varita mágica*), y lo que se guarda en la edición son sus coeficientes, no los puntos, de modo que el archivo guardado da lo mismo que se ve en pantalla y la edición se puede reaplicar con `hipso apply-edits`. Con pocos puntos en el círculo (menos de tres para el plano, de seis para la curva) o alineados, el programa lo dice en el registro y no selecciona.

###### Varita mágica

La herramienta *Varita mágica* (icono de la varita, en *Selección*) selecciona con un solo clic los puntos que están conectados con el punto pulsado y se le parecen, de modo que una cubierta, un tramo de calzada o el suelo de un claro se eligen enteros sin dibujar su contorno. Después se usa *Cambiar clase* o *Eliminar*, como con cualquier otra selección, y se combina igual: Mayús suma, Alt resta y Ctrl interseca. Funciona en la planta (todavía no en el perfil ni en la vista 3D). Mientras se pasa el cursor por la planta se dibuja un círculo con el radio máximo que puede alcanzar la región.

La región crece desde el punto pulsado, de vecino en vecino: un punto entra si está a menos de *Alcance* de otro de la región y cumple lo que pide el modo. Antes de crecer solo se leen los puntos visibles dentro del radio máximo, de modo que el tiempo no depende del tamaño de la nube.

| Control | Qué hace |
|---|---|
| Alcance | Distancia máxima (m) entre dos puntos enlazados y radio con el que se calcula el plano local de cada punto. Por defecto 0,5 m, que va bien con unos 65 puntos por metro cuadrado. Se sube si la región se queda corta en zonas poco densas (vegetación) y se baja si la nube es muy densa y la herramienta va lenta. |
| Ángulo | Cuánto puede girar el plano local de un punto al siguiente (15° por defecto): la región se detiene en una arista o en un cambio de pendiente. |
| Radio máximo | Hasta dónde puede crecer la región desde el punto pulsado, en planta (30 m por defecto). Acota el tiempo en nubes grandes. |
| Misma clase | Solo entran los puntos de la misma clase que el pulsado. Viene desactivada: así decide solo la forma, que sirve para clasificar desde cero y para corregir zonas mal clasificadas. Se activa para retocar una clasificación ya hecha. |
| Modo | *Auto*, *Superficie* o *Volumen* (véase abajo). |

El *Modo* decide cómo crece la región.

| Modo | Qué hace |
|---|---|
| Superficie | Sigue una superficie lisa (suelo, tejado, calzada, pared). Un vecino entra si su plano local gira menos del *Ángulo* respecto del punto del que se llega y menos de 25° respecto de la semilla, si está en una zona plana y si no hay un escalón de más de 0,3 m entre los dos puntos. La región se detiene en las aristas (una cumbrera, un bordillo) y en los escalones (el borde de un tejado, la base de un tronco), pero sigue una superficie curva suave, como un talud. |
| Volumen | Entra todo punto conectado a menos de *Alcance* de otro de la región, sin mirar la forma. Sirve para vegetación y cables, donde los puntos no forman un plano y el modo *Superficie* se quedaría casi sin selección. Es menos selectivo (puede arrastrar suelo pegado a la vegetación), por lo que conviene activar *Misma clase* y subir el *Alcance*. |
| Auto | Elige *Superficie* si el entorno del punto pulsado es un plano (planaridad de 0,5 o más) y *Volumen* si no. Con puntos sueltos o de borde puede equivocarse, y entonces se fuerza el modo. |

El plano local de cada punto sale de los valores propios de la covarianza de sus vecinos (Demantké et al., 2011; Weinmann et al., 2015), igual que las formas del entorno de las reglas de clasificación (apartado *Reglas*). En una prueba con una nube aérea de 8,4 millones de puntos, un clic sobre suelo, sin exigir la clase, seleccionó suelo en el 99,9 % de los casos usando solo la geometría.

La varita trabaja siempre con todos los puntos, no con la muestra que dibuja la vista. Si la nube mostrada es una muestra (uno de cada n puntos), lee de la copia COPC de la caché la zona alrededor del clic con toda su densidad, aplicándole las ediciones de la sesión y el foco para ver lo mismo que la vista. Mientras esa copia se prepara (el registro dice «Preparando el detalle al acercar») la herramienta no selecciona y lo avisa en el registro; cuando dice «Detalle al acercar listo» ya se puede usar. El *Plano local* sigue la misma regla.

Las demás regiones son reglas que cada punto del archivo cumple o no por sí solo, y así se aplican al guardar. La varita decide mirando a los vecinos, y al guardar cada punto se evalúa solo, de modo que la edición lleva ya calculado el conjunto de puntos (sus coordenadas redondeadas al centímetro, con tolerancia al redondeo con que la vista guarda las coordenadas). El archivo guardado da lo mismo que se ve en pantalla y la edición se reaplica con `hipso apply-edits`. A cambio, el archivo de ediciones crece con los puntos seleccionados (del orden de 20 bytes por punto: una región de un millón de puntos añade unos 20 MB), y dos puntos que coinciden en menos de un centímetro se seleccionan juntos.

El clic espera a que termine el cálculo, del orden de un microsegundo por punto en el modo *Volumen* y de uno a tres en el modo *Superficie* (una región de 200 000 puntos tarda entre 0,2 y 0,5 s).

###### Editar e historial

**Editar** tiene *Eliminar* (Supr) para quitar los puntos seleccionados, *Retener* para marcarlos como retenidos (*withheld*) en lugar de quitarlos (siguen en el archivo guardado, marcados, y se pueden recuperar; los procesos de HIPSO y de otros programas los ignoran, y en pantalla desaparecen como si se borraran), *Cambiar clase* con un selector de clase y atajos para las más frecuentes (*Suelo*, *Veg. baja*, *Veg. media*, *Veg. alta*, *Edificio*, *Ruido* y *Sin clasificar*), *Histogramas* (apartado 6.1). *Guardar nube editada…* escribe una nube nueva con las ediciones, y *Descartar todo* vuelve a la nube original. *Deshacer* (Ctrl+Z) y *Rehacer* (Ctrl+Y) recorren las ediciones, y el *Historial* lista las hechas. Todo el detalle de la edición está en el capítulo 6.

###### Histogramas de atributos

La ventana *Histogramas de atributos* se abre desde el botón *Histogramas* del panel *Edición*.

| Control | Qué hace |
|---|---|
| Atributo | Atributo que se cuenta: elevación, intensidad, retorno, clase, ángulo de escaneo, etc. |
| Barras | Número de intervalos del histograma. |
| Escala logarítmica | Deja ver las barras con pocos puntos, que son las de los valores raros. |
| Solo los puntos seleccionados | Cuenta únicamente la selección. |
| Marcar barras | Un clic o arrastrar marca barras. |
| Valores raros según un estadístico | Marca automáticamente las barras de los valores raros con *Tukey* (fuera de Q1 − k·RIC … Q3 + k·RIC), *Robusto* (lejos de la mediana, con MAD), *Desviaciones típicas* (media ± k·σ) o *Percentiles* (las colas más extremas), con su parámetro (k, z robusto, % en cada cola). |
| Marcar los raros de este atributo, Quitar las marcas de este atributo | Aplican el estadístico elegido o quitan las marcas. |
| Seleccionar puntos | Selecciona los puntos que caen en las barras marcadas de todos los atributos. |
| Seleccionar los raros de cualquier atributo | Selecciona los puntos que caen en las barras marcadas de cualquiera de los atributos. |
| Eliminar, Asignar clase | Elimina los puntos seleccionados o les cambia la clase. |

Debajo del gráfico se ven el número de puntos, el mínimo, el máximo, la media, la desviación típica, la mediana, los cuartiles y el MAD, y cuántas barras y puntos hay marcados. Véase el apartado 6.1.

##### Edición de capas vectoriales

Con una capa vectorial el panel tiene cuatro grupos.

*Capa* tiene *Editar* (que pasa a *Parar edición*), *Guardar cambios* (activo cuando hay cambios sin guardar), *Guardar como…* y *Nueva capa*. *Dibujar*, *Vértices*, *Mover* y *Reformar* solo se activan con la capa en edición; cualquier otro cambio (en la tabla de atributos, o en la geometría de los elementos seleccionados) la pone en edición por sí mismo. En *Contenido*, la capa en edición lleva un lápiz.

*Edición* tiene tres herramientas, *Dibujar* (traza elementos nuevos; sobre una capa de polígonos, un trazo además los adosa o los corta), *Vértices* (se arrastra un vértice, el doble clic sobre un lado crea uno nuevo y el botón derecho sobre un vértice lo quita) y *Mover* (se arrastran los elementos seleccionados, o el que está bajo el cursor). El ajuste del cursor se controla con la casilla *Ajuste* y el desplegable *A qué se ajusta* (vértices, extremos de las líneas, intersecciones, puntos medios, centros y bordes, y a qué capas: todas las visibles, solo la activa o las que se marquen), y un marcador con el nombre de a qué se ajusta sigue al cursor. *Forma* cambia lo que se dibuja con *Dibujar* en capas de líneas y de polígonos: libre, rectángulo, rectángulo girado o círculo. *Reformar*, con *Dibujar* sobre polígonos, sustituye el tramo más corto del contorno por un trazo que lo cruza dos o más veces (corta una esquina o añade un saliente). *Deshacer* y *Rehacer* recorren las ediciones de la capa.

*Selección* tiene *Seleccionar* (por rectángulo), *Seleccionar todo*, *Invertir selección*, *Limpiar selección*, *Seleccionar por localización* (los elementos que intersectan, están dentro de, contienen, tocan o cruzan a los de otra capa) y *Seleccionar por expresión* (una expresión sobre los campos).

*Geometría y atributos* tiene *Unir seleccionados* (junta los polígonos seleccionados en uno solo, con los atributos del primero), *Separar partes* (convierte cada parte de un elemento de varias partes en un elemento propio), *Agrupar en multiparte* (junta los seleccionados en uno sin unir la geometría), *Transformar selección* (mueve, gira y escala alrededor del centro de la selección), *Copiar*, *Pegar* (en la capa activa, emparejando los campos por nombre) y *Pegar como capa*, *Comprobar topología* (polígonos que se solapan, huecos entre ellos, contornos que se cruzan y, en líneas, cabos sueltos), *Reparar topología* (que los arregla), *Eliminar seleccionados*, *Tabla de atributos* y *Calculadora de campos* (rellena un campo con una expresión). Véase el apartado 9.3.

###### Calculadora de campos

| Control | Qué hace |
|---|---|
| Campo | El campo que se rellena; si no existe, se crea. *Existentes* ofrece los de la capa. |
| Expresión | Números, textos entre comillas simples, campos (`"especie"`), variables y funciones. |
| Variables | `$area` (superficie del polígono, en unidades de la capa; m² si está en grados), `$perimeter`, `$length`, `$x` y `$y` (centroide), `$id` (número de fila) y `$npoints` (número de vértices). |
| Funciones | `round(x, 2)`, `floor`, `ceil`, `sqrt`, `upper`, `lower`, `trim`, `concat`, `left`, `right`, `substr`, `replace`, `if(cond, si, no)` y `coalesce`; operaciones `+ - * / % ^`, `\|\|` para unir textos, comparaciones, `and`, `or` y `not`. |
| Solo los seleccionados | Calcula solo los elementos seleccionados. |
| Probar | Evalúa la expresión con algunas filas sin escribir nada. |
| Calcular | Escribe el resultado. |

`$area` está en las unidades de la capa (m² en un sistema proyectado o en grados; 1 ha = 10 000 m²).

###### Seleccionar por expresión

Se selecciona los elementos para los que la expresión es verdadera. Usa los campos de la capa y las variables `$area`, `$perimeter`, `$length` y `$npoints`, por ejemplo `"especie" = 'Pino'` o `"n" >= 3 and $area < 5000`. Con *Selección nueva*, *Añadir a la selección* o *Quitar de la selección* se decide cómo se combina con la selección previa.

###### Seleccionar por localización

| Control | Qué hace |
|---|---|
| Elementos de la capa activa que… | La relación: intersectan, están dentro de, contienen, tocan (solo por el borde), cruzan o no tocan. |
| …algún elemento de la capa | La otra capa cargada con la que se compara. |
| Selección nueva, Añadir a la selección, Quitar de la selección | Cómo se combina con la selección previa. |

###### Transformar selección

| Control | Qué hace |
|---|---|
| Desplazamiento en X, en Y | Traslada la selección (unidades de la capa; metros si el mapa está en grados). |
| Giro (grados, antihorario) | Gira la selección alrededor de su centro. |
| Escala | Escala la selección alrededor de su centro (1 la deja igual). |
| Aplicar | Aplica los tres a la vez. |

Se puede deshacer.

**En la línea de comandos**, lo que hace la tabla y la selección tiene orden propia: `hipso field-calc` (calculadora de campos, con `--where` para limitarla a los elementos que cumplen una expresión y `--layer` para que la expresión vea otras capas), `hipso select-expression` (escribe solo los elementos que cumplen la expresión), `hipso select-by-location` (los que cumplen una relación espacial con los de otra capa, o los que no con `--invert`), `hipso explode` (un elemento por parte) y `hipso transform-features` (mover, girar y escalar alrededor del centro del conjunto, todo o `--where`).

#### Comprobar topología

| Control | Qué hace |
|---|---|
| Tolerancia | En polígonos, superficie mínima de un solape o un hueco; en líneas, la distancia a la que dos extremos se tienen por unidos. |
| Comprobar | Lista los incumplimientos (hasta 500) y permite exportarlos; si no hay, dice «Sin incumplimientos». |

En polígonos busca solapes, huecos entre ellos y contornos que se cruzan consigo mismos; en líneas, extremos que no tocan ninguna otra línea (cabos sueltos). La orden es `hipso topology`.

###### Reparar topología

| Control | Qué hace |
|---|---|
| Distancia de ajuste | En las unidades de la capa (metros si el mapa está en grados): los vértices (en líneas, los extremos) a menos de esta distancia se unen. 0 no ajusta. |
| Rellenar huecos hasta | Superficie máxima de un hueco entre polígonos que se rellena. 0 no rellena ninguno. Solo en polígonos. |
| Solapes | *Se queda el polígono mayor*, *el menor*, *el primero de la tabla* o *Dejarlos como están*. Solo en polígonos. |
| Reparar | Arregla la capa activa y cuenta lo hecho. Se puede deshacer. |

La orden es `hipso fix-topology`, que escribe una capa nueva en lugar de cambiar la abierta.

#### Panel → Simbología

Muestra cómo se dibuja la capa elegida en *Contenido*, con una pestaña distinta según su tipo y con el nombre de la capa en la parte superior. Con una escena de Gaussian Splatting muestra los mismos controles que la barra de su ventana (eje vertical, tamaño y opacidad mínima) y el botón *Abrir el visor*.

##### Simbología de una capa vectorial

La pestaña tiene cuatro grupos. Los cambios se ven al instante y se guardan en el proyecto, no en el archivo de la capa. Cada capa nueva entra con un color elegido al azar entre doce, sin repetirse hasta agotarlos, y sin turquesas, que quedan reservados para lo seleccionado.

| Grupo | Control | Qué hace |
|---|---|---|
| Símbolo | Modo | *Símbolo único* (todos los elementos iguales), *Valores únicos* (un color por cada valor distinto de un campo), *Colores graduados* (clases numéricas con una rampa) o *Tamaño proporcional* (el radio del punto crece con el valor de un campo). |
| Símbolo | Campo… | Campo que gobierna los tres últimos modos; en los graduados y proporcionales, solo se ofrecen los numéricos. |
| Símbolo | Clases | Con *Colores graduados*, número de clases (de 2 a 12). |
| Símbolo | Método | Con *Colores graduados*, cómo se reparten las clases (apartado 9.1, *Métodos de clasificación*): *Intervalos iguales*, *Cuantiles*, *Cortes naturales (Jenks)*, *Desviación típica*, *Cabeza y cola* o *Manual*. Con *Desviación típica* aparece el *Intervalo* en desviaciones, y con *Manual* un campo con los límites separados por «;», de menor a mayor (el primero y el último son el mínimo y el máximo). |
| Colores | Color (puntos) o Trazo (líneas y polígonos), Relleno (polígonos) | Color del símbolo en el modo *Símbolo único*. La muestra abre el *Selector de color*. |
| Colores | Rampa | Paleta de los modos graduado y de valores únicos: *Azul–rojo*, *Viridis*, *Rojo–amarillo–verde*, *Amarillo–marrón*, *Blancos–azules*, *Tierra*, *Espectral*, *Grises* y las propias. Con *Valores únicos* se ofrecen además las de colores sueltos, como *Categorías*. |
| Colores | Paletas… | Abre la ventana *Paletas de color*. |
| Colores | Invertir | Invierte el sentido de la rampa. |
| Colores | Editar… | Con *Valores únicos*, abre la ventana de categorías (apartado *Categorías*), donde se dan colores, se agrupan valores y se nombra la leyenda. Junto al botón se dice cuántas categorías hay y en cuántas entradas de la leyenda quedan. |
| Colores | Radio, de … a … | Con *Tamaño proporcional*, el radio mínimo y el máximo de los puntos, en píxeles. |
| Aspecto | Opacidad | Transparencia de toda la capa. |
| Aspecto | Tamaño (puntos) | Diámetro de los puntos en píxeles. |
| Aspecto | Grosor (líneas y polígonos) | Grosor del trazo; en un polígono, 0 es sin borde. |
| Aspecto | Relleno (polígonos) | Opacidad del relleno de los polígonos. |
| Etiquetas | Campo | Campo cuyo valor se escribe sobre cada elemento; *Sin etiquetas* las quita. |
| Etiquetas | Tamaño, color y Halo | Tamaño del texto, su color y un halo oscuro alrededor que lo hace legible sobre cualquier fondo. Con el tema oscuro el texto es blanco y no lleva halo. |
| Etiquetas | Reglas | Una expresión que da el texto en lugar del campo; qué hacer cuando dos etiquetas se pisan (*Ocultar las que se pisan*, *Probar otras posiciones* o *Permitir que se pisen*); un campo que da la prioridad (se colocan antes y ganan los de mayor valor); los polígonos más grandes primero; solo si el texto cabe en el polígono; no repetir el mismo texto; y en líneas, seguir el trazo girando el texto. Las etiquetas de todas las capas comparten sitio: una capa no tapa las de otra que se dibujó antes. |

###### Categorías

La ventana *Categorías* se abre con *Editar…* en la simbología de una capa con *Valores únicos*, o con un doble clic sobre una clase de su leyenda en *Contenido*. Tiene una fila por entrada de la leyenda, con su casilla de visibilidad, su muestra de color, el valor del campo, el nombre que sale en la leyenda y el número de elementos. Los valores numéricos se ordenan por su valor (el 2 antes que el 10) y delante del texto, y un clic en la cabecera de una columna ordena por ella.

Las filas se eligen con un clic, con Ctrl (⌘ en macOS) para añadir o quitar y con Mayús para un tramo, y casi todo lo que sigue actúa sobre las elegidas.

| Control | Qué hace |
|---|---|
| Buscar… | Deja en la lista las entradas cuyo valor o nombre contienen el texto. Intro las elige todas. |
| Seleccionar todo | Elige todo lo que muestra la lista (Ctrl+A). |
| Color | Da un color a todas las categorías elegidas. |
| Copiar y Pegar | Copian el color de la categoría activa y lo pegan en las elegidas (Ctrl+C y Ctrl+V). Vale igualmente un color copiado fuera del programa en forma hexadecimal. |
| Agrupar y Separar | *Agrupar* reúne las elegidas en una sola entrada, con un solo color; el grupo se despliega para ver sus valores. *Separar* las saca de su grupo. |
| Aplicar paleta | Reparte una paleta solo entre las entradas elegidas. |
| Nombre en la leyenda | Se cambia con un doble clic sobre la fila. Dar a una entrada el nombre de otro grupo la une a él. |
| Casilla de visibilidad | Oculta o muestra la entrada en el mapa; con varias elegidas, todas a la vez. |
| Resto | Color y visibilidad de los elementos cuyo valor no está en la lista. |

El botón derecho sobre una fila ofrece las mismas acciones de color, grupo, nombre y visibilidad.

Una categoría oculta no se dibuja, no se consulta, no se selecciona, no se usa para ajustar el dibujo, no se edita y no sirve de polígono de recorte, y lo que estuviera seleccionado de ella deja de estarlo (de otro modo, Supr borraría elementos que no se ven). Es un filtro de la vista, no de los datos: la tabla de atributos, las consultas y el guardado siguen usando todos los elementos. Si un elemento recién dibujado cae en una categoría oculta, el Registro lo avisa.

Los colores, los grupos, los nombres y la visibilidad se conservan al volver a clasificar y al cambiar de rampa, y se guardan en el proyecto. Cambiar de campo o de modo empieza de nuevo. Se listan hasta 10 000 valores distintos, y los que pasen de ese tope se dibujan como resto.

Al editar una capa se dibujan los vértices de los 200 primeros elementos seleccionados, y un rótulo lo dice cuando la selección es mayor.

##### Simbología de una imagen

| Grupo | Control | Qué hace |
|---|---|---|
| Bandas | R, G y B | Qué banda de la imagen se pinta como rojo, como verde y como azul. Cada banda se muestra con su número y, si el archivo la nombra, con su nombre. |
| Bandas | Banda | Con *Una sola banda* marcada, la que se pinta con la rampa. |
| Pseudocolor | Una sola banda | Pinta una banda con una rampa de color en lugar del compuesto de tres. La rampa de partida es *Grises*. En un ráster de una banda está siempre marcada. |
| Pseudocolor | Rampa, Invertir | La rampa de color y su inversión; el estirado fija los valores que van a los extremos. |
| Estirado | Modo | *Sin estirar*, *Mínimo–máximo*, *Percentiles 2–98 %*, *±2 desviaciones*, *Ecualizado* (reparte los tonos según el histograma de cada banda) o *Cortes manuales*. |
| Estirado | Valores copiados | Modo que aparece al pegar la simbología de otra imagen con los mismos valores, con un mínimo y un máximo distintos para cada color. |
| Estirado | Mín y Máx | Con *Cortes manuales*, los valores que se pintan de negro y de blanco (los mismos para las tres bandas); lo que queda fuera se satura. Al elegirlos parten de los límites en uso. |
| Estirado | Balance de blancos | Mueve el blanco de cada canal hasta igualar las tres medias, sin tocar el negro. Solo en el compuesto de tres bandas, y no con *Ecualizado*. |
| Estirado | Brillo, Contraste, Gamma | Retoques de la imagen ya estirada. |
| Estirado | Restablecer | Devuelve brillo, contraste y gamma a sus valores iniciales. |
| Capa | Opacidad | Transparencia de la imagen. |

Los nombres de las bandas se leen de las descripciones de banda del GeoTIFF (las que escriben HIPSO, GDAL o Earth Engine). Se ven también en *Contenido*, bajo la capa, en la consulta de valores del mapa, en la información de la capa y en las ventanas que piden una banda. Al ampliar un ráster o una imagen, cada celda se dibuja con sus bordes y un solo color, sin interpolar con las vecinas.

##### Simbología de un ráster de una banda

| Grupo | Control | Qué hace |
|---|---|---|
| Representación | Modo | *Estirar* (rampa continua entre el mínimo y el máximo), *Clasificar* (un número de clases con colores discretos), *Valores únicos* (un color por cada valor distinto, para clases y grupos) o *Relieve sombreado* (iluminación del relieve). En *Valores únicos* aparece el grupo *Categorías*: cada valor tiene su casilla de visibilidad, su color y un nombre, y *Repartir colores* vuelve a dar a cada uno el color de la paleta. Los rásteres que escriben *Agrupación*, *Clasificación/regresión* y *Aplicar modelos* se abren así y toman los nombres de la tabla `valor,clase` que dejan a su lado. Con más de 500 valores distintos solo se listan 500: para un ráster continuo, usa *Estirar* o *Clasificar*. |
| Representación | Rampa | La misma lista de rampas que en las capas vectoriales. |
| Representación | Invertir | Invierte la rampa. |
| Valores | Mín y Máx | Valores entre los que se reparte la rampa. |
| Valores | Percentiles 2–98 % | Ajusta Mín y Máx a los percentiles 2 y 98, sin contar los extremos. |
| Valores | Mín–máx | Ajusta Mín y Máx al mínimo y al máximo del ráster. |
| Valores | Método | Con *Clasificar*, el mismo reparto de clases que en las capas vectoriales (*Intervalos iguales*, *Cuantiles*, *Cortes naturales (Jenks)*, *Desviación típica*, *Cabeza y cola* o *Manual*), calculado sobre una muestra de las celdas. |
| Valores | Clases | Con *Clasificar*, número de clases; en *Desviación típica* y *Cabeza y cola* lo decide el método. |
| Relieve | Azimut, Altura | Dirección y altura de la luz del sombreado, en grados. |
| Relieve | Exageración | Multiplica el relieve del sombreado. |
| Relieve | Color | Color con el que se mezcla la iluminación. |
| Capa | Opacidad | Transparencia del ráster. |

##### Selector de color

Cada muestra de color del programa (símbolos, rellenos, etiquetas, valores únicos, clases de la nube y paletas) abre el mismo selector, que se cierra con un clic fuera de él.

| Control | Qué hace |
|---|---|
| Cuadro y barra de tono | Eligen el color a la vista. |
| HEX | El color en hexadecimal. Admite `#RRGGBB` y `#RGB`, con o sin almohadilla, escritos o pegados con Ctrl+V. |
| Copiar | Copia el color al portapapeles como `#RRGGBB` y lo deja listo para *Pegar* en otro selector. |
| Pegar | Pone el último color copiado con *Copiar*. |

##### Paletas de color

La ventana se abre con *Paletas…*, junto al desplegable de paletas de la pestaña *Simbología*. Los cambios se ven al instante en las capas que usan la paleta, sin recalcular sus clases, y quedan guardados para las sesiones siguientes en `paletas.txt`, en la carpeta de configuración. El proyecto y la simbología guardada en un GeoPackage llevan la paleta entera, de modo que en un equipo que no la tenga se añade al abrirlos; si ya hay una paleta con ese nombre, manda la del equipo.

| Control | Qué hace |
|---|---|
| Paleta | Elige la paleta que se edita. |
| Nombre | Nombre de una paleta propia. Las que trae el programa no se renombran. |
| Colores sueltos (para categorías) | Los colores no se mezclan: cada categoría toma el siguiente y, al acabarse, se empieza de nuevo. Una paleta así solo se ofrece en *Valores únicos*. |
| Muestras de color | Los colores en orden, del valor bajo al alto; cada una abre el *Selector de color*. |
| × | Quita ese color. Una paleta continua conserva al menos dos. |
| Añadir color | Añade uno al final, igual que el último, hasta un máximo de 64. |
| Nueva paleta | Crea una paleta de blanco a azul para cambiarla. |
| Duplicar | Crea una copia propia de la paleta elegida. |
| Restaurar | Devuelve a una paleta del programa sus colores de partida. |
| Borrar | Borra una paleta propia, tras *Confirmar el borrado*. |

#### La barra de estado

Muestra, de izquierda a derecha, las coordenadas del cursor, el sistema de coordenadas de la vista (el de la nube o, sin nubes, el de la primera capa o el escrito en la franja *Sistema de coordenadas*; con una nube que no tiene ninguno pone «sin declarar»), cuántos puntos hay en pantalla de los del archivo (con la decimación en uso), el rango de elevación, la herramienta activa (al pasar el ratón por encima explica cómo se usa, y eso es lo único que se dice de ella: el mapa no lleva rótulos escritos), lo seleccionado cuando hay algo («Selección: 12 puntos» o «Selección: 3 elementos»), la escala con *Ir a coordenadas* a su lado y, cuando hay procesos en marcha, uno por herramienta con su avance, su tiempo y su botón ■.

*Ir a coordenadas* abre un cuadro con *X (o longitud)*, *Y (o latitud)* y *EPSG* (vacío, el sistema del mapa; con 4326 se escriben longitud y latitud). Se admiten la coma y el punto decimales, y en X se pueden pegar las dos coordenadas separadas por un espacio o un punto y coma. *Ir* centra la planta en ese punto sin cambiar la ampliación y lo marca; *Quitar la marca* la borra. Es el camino contrario a *Capturar coordenadas* (apartado 4.2).

### 4.10 Las vistas

Esta parte explica cómo se navega por el área de vistas y qué hace el programa por debajo para que la navegación sea fluida con nubes grandes. Los botones que gobiernan lo mostrado están en la pestaña *Ver* (apartado 4.4).

#### Navegar en la planta

El encuadre solo se mueve cuando se pide. Al cargar los resultados de una herramienta sobre un mapa que ya tenía datos, la planta y la vista 3D se quedan donde estaban, y para ver lo nuevo está *Zoom a la capa*. La excepción es que no hubiera nada en el mapa, o que las nubes nuevas caigan fuera de lo que se está viendo (una copia en otro sistema de coordenadas, por ejemplo), casos en los que se encuadran.

| Acción | Ratón / tecla |
|---|---|
| Acercar | Rueda, o clic con la herramienta Zoom (×2) |
| Alejar | Clic derecho con Zoom |
| Zoom a una ventana | Arrastrar con Zoom |
| Desplazar | Herramienta Desplazar (X), botón central o Espacio pulsado mientras se arrastra (sin cambiar de herramienta) |
| Zoom anterior | Botón central, o *Zoom anterior* |
| Extensión completa | *Extensión completa* |

La ampliación a la selección (*Mapa → Navegación*, *Zoom a la selección*) encuadra los puntos seleccionados o, si la capa activa es vectorial, los elementos seleccionados. En la vista 3D, *Encuadrar como la planta* (*Ver → Vista 3D*) la vuelve a encuadrar en lo que se ve en la planta. Al abrir varios archivos a la vez se cargan todas las capas juntas, y quitar una nube ya no recarga las demás.

##### Detalle al acercar

La vista dibuja una muestra uniforme de la nube, y esa muestra se queda corta cuando la ventana es pequeña. Por ese motivo el programa lee en segundo plano los puntos de la ventana a más detalle y los dibuja mientras cubran la vista, tanto en la planta como en la vista 3D (en 3D, el suelo que abarca la cámara alrededor de su objetivo, con la nube base dibujada fuera de esa zona). Funciona con cualquier LAS/LAZ, no solo con COPC: la primera vez que se abre una nube que ha habido que muestrear, el programa crea en segundo plano una copia COPC en la carpeta de caché del sistema (`~/Library/Caches/HIPSO/copc` en macOS), sin tocar el original; el registro avisa con «Preparando el detalle al acercar» y «Detalle al acercar listo». La copia se reconoce por la ruta, el tamaño y la fecha del original, y las copias hechas con versiones anteriores del programa se vuelven a crear la primera vez que se abre su nube. Se lee de ella el nivel del octree cuyo espaciado es de un punto por píxel, hasta unos 3 millones de puntos, y se vuelve a leer cuando el zoom entra al menos 1,8 veces más. Solo ocurre cuando la ventana ocupa menos de la mitad del área de la nube. Con un filtro de clase, de retorno o de cota la situación cambia, porque la muestra pierde puntos y los huecos que quedan parecen datos que faltan. En ese caso se lee un nivel más fino, hasta unos 12 millones de puntos y también en las vistas amplias, y el cursor muestra el indicador de espera mientras la lectura no ha llegado. La caché guarda hasta 20 GB: pasado ese tope se borran las copias que llevan más tiempo sin usarse, nunca las de las nubes abiertas. La carpeta y el tope se cambian en *Proyecto → Ajustes* (véase *Ajustes*, en el capítulo 4).

##### Rásteres en 3D

Un MDT, un CHM o cualquier ráster de una banda (también los grandes, con su copia reducida) se dibuja en la vista 3D como una superficie, con los colores de su simbología y, si esta no trae relieve sombreado, con una luz sencilla. Se combina con una nube de puntos en la misma vista. Se dibuja en el procesador, sin depender de la tarjeta gráfica: con una malla de 4 millones de celdas tarda unos 9 ms por imagen (1400 × 900, Mac M4). La exageración vertical se cambia en *Ver → Vista 3D*.

##### Abrir desde la copia

Cuando una nube ya tiene su copia COPC, el programa saca la muestra de pantalla de los primeros niveles del octree en vez de leer el archivo entero: por ejemplo, en un fichero de 51 millones de puntos pasa de 14 s a 0,4 s, y el TLS de 94 millones, de 4 s a 0,2 s. La primera apertura de una nube grande sigue leyéndola entera. Con nubes de más de unos 30 millones de puntos la copia se escribe en dos pasadas para gastar menos memoria (por ejemplo con una nube de 90 millones: unos 4,5 GB y 28 s), y por encima de 100 millones por celdas: el cubo de la nube se parte en las celdas de un nivel de su octree, los registros de cada celda esperan en un archivo temporal junto a la copia, y cada celda se construye y se escribe por separado, de modo que la memoria es la de una celda (una décima parte de la RAM) y no depende del tamaño de la nube. Una de las nubes de escáner terrestre de 226 millones de puntos (7,8 GB) se convierte en 5,7 minutos (casi todo es lectura del disco externo) con 1,3 GB de memoria, y da una copia de 1,9 GB que después se abre en 0,27 s y da detalle al acercar en 0,1 s. Hace falta disco libre para el archivo temporal (el registro avisa si no hay); si no hay memoria o disco suficientes, la copia no se crea y el registro lo dice. En *Proyecto → Ajustes → Borrar caché* se pueden eliminar estos temporales si se desea.

##### Rellenar huecos

Las líneas de vuelo dejan puntos muy juntos a lo largo de la pasada y muy separados entre pasadas, y la imagen se vería a rayas. Por eso el programa da a cada píxel vacío el color del punto más cercano, hasta dos veces el espaciado de los puntos en pantalla (de 2 a 8 píxeles), en la planta y en el 3D. Solo rellena entre puntos que están a la misma profundidad (un hueco entre un tronco y el follaje de detrás se respeta), solo en nubes aéreas (las que traen ángulo de escaneo: en una nube de escáner terrestre, con puntos dispersos en todas direcciones, rellenar solo forma bloques) y solo cuando la vista está quieta, y su coste es lineal en los píxeles (unos milisegundos). No tiene control en la interfaz: actúa siempre. La planta dibuja siempre lo más alto encima.

Hay dos casos en los que el relleno cambia. Muy cerca, cuando la nube está entera en memoria (sin muestrear) y sus puntos quedan separados 2,5 píxeles o más, cada punto se dibuja como tal, con un tamaño mínimo de 3 píxeles y sin rellenar, ya que rellenar a esa escala estira los puntos en barras que no están en el dato. Y con un filtro puesto, si lo que queda a la vista es al menos la mitad de los puntos, el relleno se mantiene para cerrar los huecos que abre el propio filtro; si queda la minoría, los huecos se dejan, porque dicen dónde no hay puntos de ese tipo.

#### Mapa base

Se carga desde la primera pestaña, *Mapas base*, de la ventana de servicios web (*Mapa → Archivos → Servicio web*): cada fuente tiene su botón *Cargar*, y la elegida sustituye a la anterior. Pasa a ser la última fila del panel *Contenido*, con su casilla para encenderlo y apagarlo y un botón para quitarlo. Es un mapa de fondo que queda siempre bajo todas las capas, colocado en el sistema de coordenadas de la vista, por lo que este debe estar definido: lo declara alguno de los archivos cargados o se escribe en la franja *Sistema de coordenadas*. Las fuentes que trae el programa son OpenStreetMap (mundial), la ortofoto PNOA y el mapa base del IGN (ambos de España) y las composiciones recientes de Sentinel-2 en color natural y en infrarrojo color (mundiales); para otro servidor de teselas con una dirección del tipo `https://…/{z}/{x}/{y}.png` sirve la pestaña *Teselas XYZ*, que lo añade como capa de servicio web. A continuación se listan otros ejemplos:

1. OpenStreetMap
• Estándar: http://a.tile.openstreetmap.org/{z}/{x}/{y}.png
• Mapnik / Claro: http://tile.openstreetmap.org/{z}/{x}/{y}.png

2. CARTO
• CARTO Positron (Claro): https://fastly.net{z}/{x}/{y}.png
• CARTO Dark Matter (Oscuro): https://fastly.net{z}/{x}/{y}.png

3. Google Maps
• Google Maps (Callejero): https://mt1.google.com/vt/lyrs=r&x={x}&y={y}&z={z}
• Google Satellite (Satélite): https://google.com{x}&y={y}&z={z}
• Google Hybrid (Híbrido): https://google.com{x}&y={y}&z={z}
• Google Terrain (Relieve): https://google.com{x}&y={y}&z={z}

4. ESRI
• ESRI World Street Map: https://arcgisonline.com{z}/{y}/{x}
• ESRI World Imagery (Satélite): https://arcgisonline.com{z}/{y}/{x}

Hay además dos mapas de **Sentinel-2 reciente**, de uso libre: *color natural* (bandas B04, B03 y B02) e *infrarrojo color* (B08, B04 y B03, donde la vegetación sana se ve roja). Son un mosaico de las escenas de los últimos 60 días con menos del 10 % de nubes, la más reciente encima, servido por el Microsoft Planetary Computer a partir de los datos abiertos de Copernicus Sentinel; no hace falta clave. El primer uso de cada sesión prepara el mosaico (el mapa dice «preparando el mosaico reciente de Sentinel-2…», y si falla lo reintenta a los 60 segundos), y la imagen llega hasta el nivel de zoom 15 (unos 5 m por píxel en el ecuador; los píxeles de Sentinel-2 son de 10 m), de modo que más cerca solo se amplía. La mención de Copernicus Sentinel se dibuja en el mapa.

Las teselas se descargan en segundo plano de los servidores del proveedor (con el mapa apagado no se descarga nada), con el nombre del programa en la petición y como mucho dos descargas a la vez. Se guardan una semana en la carpeta de caché del sistema (en macOS, `~/Library/Caches/HIPSO/tiles`), por lo que se reutilizan sin conexión; *Proyecto → Ajustes → Borrar caché* las elimina. El crédito del proveedor se dibuja en la esquina del mapa. Conviene respetar los términos de cada proveedor, y en particular OpenStreetMap no admite descargas masivas.

#### Servicios web

Además del mapa base hay capas de servicios de mapas en la red: WMS (imágenes de mapa pedidas por zona), WMTS (teselas ya hechas), WFS (elementos vectoriales) y teselas XYZ con una dirección propia. Se añaden con *Mapa → Archivos → Servicio web*. La ventana pide solo la dirección del servicio; HIPSO le pide sus capacidades (`GetCapabilities`), reconoce si es WMS, WMTS o WFS y lista lo que ofrece. Las normas que se siguen son el WMS 1.1.1 y 1.3.0 (OGC 06-042), el WMTS 1.0.0 (OGC 07-057r7) y el WFS 1.1.0 y 2.0 (OGC 09-025r2).

| Control | Qué hace |
|---|---|
| *WMS · WMTS · WFS* | Dirección del servicio y botón *Conectar*. Una lista con las capas, que se filtra por nombre o título; al elegir una se ven su resumen y sus opciones. |
| Estilo y formato | Los que ofrece la capa. El PNG se prefiere porque admite transparencia. |
| Teselas (WMTS) | Los conjuntos de teselas en Web Mercator con teselas de 256 píxeles, que son los que se pueden dibujar en el mapa. |
| *Añadir al mapa* | Añade la capa de teselas: aparece en *Contenido* con su casilla, su opacidad y flechas para subirla o bajarla, y se guarda en el proyecto. |
| Máximo de elementos y *Solo lo que se ve* (WFS) | Cuántos elementos se piden y si se limitan a la zona de la vista. |
| *Descargar como capa…* (WFS) | Pide los elementos, los guarda como un archivo GeoJSON y lo abre como una capa vectorial editable. |
| *Teselas XYZ* | Un nombre y una dirección con `{z}`, `{x}` y `{y}`, o con `{bbox}` para un WMS que se arma a mano. |
| *Mis servicios* | Lista de lo que se ha añadido, para reutilizarlo en otras sesiones. Se pueden tener varios servicios a la vez en el mapa; *Añadir* vuelve a poner en el mapa uno de la lista (ya puesto, el botón dice *En el mapa*) y × lo quita de la lista, sin tocar el mapa. |

Una capa WMS o WMTS se dibuja en Web Mercator (EPSG:3857) igual que el mapa base y se coloca en el sistema del mapa, por lo que este debe estar definido. Si un WMS no ofrece Web Mercator, la ventana lo dice y la capa no se puede añadir. Cada tesela de un WMS es una petición `GetMap` de 256 × 256 píxeles con la extensión de esa tesela. Las teselas se guardan una semana en la misma caché que las del mapa base, y solo una imagen entra en ella: si el servidor contesta con un aviso de error, este se muestra bajo la capa y no se guarda.

Un WFS responde en GeoJSON cuando el servicio lo ofrece y, si no, en GML, que es lo único que dan la mayoría de los servicios oficiales (los de INSPIRE). HIPSO lee GML 2 y 3 (puntos, líneas y polígonos con huecos, y sus colecciones) y respeta el orden de los ejes: con un sistema nombrado como `urn:ogc:def:crs:EPSG::4258` las coordenadas geográficas vienen en latitud y longitud, y se ponen al derecho. Los atributos anidados se aplanan en un campo por hoja. Desde la terminal, `hipso web-layers` lista lo que ofrece un servicio y `hipso wfs-download` descarga elementos.

#### Capas en otros sistemas de coordenadas

La vista tiene un único sistema de coordenadas. Lo fija el primer archivo cargado que declara uno, sea nube, capa vectorial, ráster o imagen. Mientras no hay nubes manda el de la primera capa; en cuanto entra una nube que declara el suyo, manda el de la nube y las capas abiertas antes se convierten a él (incluidas las tablas de un GeoPackage).

Todo lo que esté en otro sistema se pasa al de la vista al cargar, de tres maneras según el tipo de dato. Las demás nubes se convierten (se guarda una copia `<nombre>_epsg<código>.laz` junto a la original, que la próxima vez se carga sin convertir). Los rásteres y las capas vectoriales se transforman en memoria. Las imágenes de varias bandas se colocan convertidas, a la resolución de su vista previa.

Solo cuando hay capas en sistemas distintos, el registro avisa antes de la carga de que tardará más, y después dice qué se ha convertido y cuánto ha tardado. Una nube en coordenadas geográficas (grados) no se convierte.

##### La franja Sistema de coordenadas

Aparece, bajo la cinta, cuando se carga un archivo que no declara su sistema y la vista todavía no tiene ninguno definido. No es una ventana: no tapa el mapa ni impide trabajar, y mientras no se responde el archivo se ve, pero nunca se le asigna un sistema en silencio. Dice el nombre del archivo (y cuántos más hay en el mismo caso) y pide el código EPSG.

| Control | Qué hace |
|---|---|
| EPSG | El código del sistema en que están los archivos. Debajo se escribe su nombre, y se avisa si el código no se reconoce. |
| Habituales | Lista con las zonas UTM de ETRS89 y de WGS 84 de uso más frecuente en España, las geográficas de ambos y la de los mapas web (3857). |
| Usar este sistema | Da ese sistema a los archivos mostrados y lo toma como sistema del mapa. Lo que se cargue después en otro se convierte a él. |
| Seguir sin sistema | Deja los archivos como están. El primer archivo que se cargue después y declare un código fija el sistema del mapa. La franja desaparece y no vuelve a preguntar por esos archivos. |

La franja permanece hasta que se elige una de las dos salidas, aunque entre tanto se carguen otros archivos, y mientras está a la vista no se muestra la de *Capa añadida*. La franja de *Capa añadida* que espera detrás sigue la regla de los 15 segundos desde que aparece.

La respuesta vale para la sesión y se guarda en el proyecto, de modo que al reabrirlo no se vuelve a preguntar. Los archivos no se modifican: para escribir el sistema en una nube está *LiDAR → Asignar proyección* (apartado 7.1). Las capas vectoriales que se guarden desde el programa sí llevan ese sistema.

No se pregunta cuando el sistema se puede deducir. Una capa que declara el suyo y cae sobre una nube que no lo declara dice en cuál está la nube; si es una capa vectorial que cae lejos, HIPSO busca entre las zonas UTM de ETRS89 y de WGS 84 aquella en la que ambas coinciden, la aplica y lo anota en el registro. Tampoco se pregunta cuando ya hay un sistema definido: un archivo sin él se supone en ese mismo.

El coste está medido con hojas reales de 8 y 9 millones de puntos. Cargar las dos juntas en el mismo sistema tarda 1,1 s. Si una está en otro huso o en ED50, la primera vez tarda 2,1 s (unos 1,0 s más por cada 8 millones de puntos convertidos) y las siguientes 1,1 s, porque la copia convertida ya existe.

#### Navegar en 3D

| Acción | Ratón / tecla |
|---|---|
| Girar (sin tope, también por debajo) | Botón izquierdo |
| Mover en el plano de la pantalla | Botón derecho o central (o Mayús + izquierdo) |
| Acercar y alejar | Rueda, o Ctrl + izquierdo |
| Girar con el teclado | Flechas |
| Acercar con el teclado | Re Pág / Av Pág |
| Encuadrar todo | Doble clic o tecla Inicio |
| Norte arriba | Doble clic en la brújula de la esquina de la vista 3D, o la tecla N |
| Exageración vertical | Campo *Exageración* de *Ver → Vista 3D* (de × 0,1 a × 100) |

El acercamiento llega hasta 2 cm del centro de giro, lo suficiente para ver un tronco o una rama punto a punto. Con una herramienta de selección activa el botón izquierdo deja de girar, porque dibuja la selección (véase el capítulo 6), y el giro pasa al botón central; el derecho sigue moviendo y la rueda sigue acercando.

### 4.11 Ajustes

*Proyecto → Ajustes* reúne lo que el programa guarda en el disco para ir más deprisa y, aparte, la configuración del asistente de IA (apartado 4.12).

#### Caché

*Caché*: las copias COPC con el detalle de las nubes grandes (la primera apertura las crea en segundo plano y las siguientes las encuentran) y las teselas descargadas del mapa base. La página muestra la *carpeta de la caché* (que se escribe, se elige con *Elegir carpeta…* o se devuelve a la de siempre con *Por defecto*), el *tamaño máximo de las copias* en gigabytes (20 GB por defecto; al superarlo se borran las copias que más tiempo llevan sin usarse, y las de las nubes abiertas se respetan) y lo que ocupan ahora las copias y las teselas.

*Borrar caché…* abre un aviso que explica lo que implica antes de borrar nada: los archivos originales, los proyectos y los resultados no se tocan, y lo único que cambia es que la copia de una nube grande tarda de nuevo en prepararse la próxima vez que se abra, y que el mapa base vuelve a descargarse. Las copias de las nubes abiertas en ese momento se conservan, y no se puede deshacer. Cambiar de carpeta no mueve las copias que ya existen (se rehacen en la nueva al abrir las nubes), y en una carpeta elegida por el usuario el programa solo borra sus propios archivos (`*.copc.laz` y las copias a medio escribir), nunca otros que haya en ella. Las copias que quedaron a medio escribir se borran al abrir y al cerrar el programa. Los ajustes se guardan en el archivo de preferencias; la variable `HIPSO_CACHE_DIR` sigue fijando la carpeta por defecto, y lo elegido en la página tiene preferencia sobre ella.

Los ajustes, las paletas y la tabla de clases se guardan al cambiarlos. Si no se pueden escribir (una carpeta sin permiso o un disco lleno), el programa avisa de que se perderán al cerrar.

#### Rejillas de transformación

La misma página reúne lo que sin la aplicación se daría con variables de entorno, y cada ajuste puede quedarse en *Automático*, que deja actuar a la variable. *Rejillas de transformación*: las *carpetas con rejillas* de otros países (se buscan antes que las habituales), si se *descargan de la CDN de PROJ* las que falten, si se descargan *enteras*, la *dirección de la CDN*, la *carpeta de las rejillas descargadas* y la política de aproximaciones (*Transformaciones aproximadas si falta la rejilla* y *Solo la mejor operación disponible*, que equivalen a `HIPSO_ALLOW_BALLPARK` y `HIPSO_ONLY_BEST`).

#### Rendimiento y dibujo

*Rendimiento*: si los rásteres grandes se procesan *por franjas* (`HIPSO_STREAM`) y el *dibujo de la interfaz* (`wgpu` u OpenGL, `HIPSO_RENDERER`), que se aplica al volver a abrir HIPSO.

### 4.12 El asistente de IA

El asistente es un panel de conversación (*Mapa → Paneles → Asistente IA*, o *Ctrl+K* y «Asistente») que trabaja dentro de HIPSO. Está pensado para cuatro cosas: **explicar** qué hace el programa y cada una de sus herramientas, **recomendar** cómo hacer un trabajo, **explorar** los datos que hay abiertos y **crear flujos** a partir de lo que se le cuenta. Para hablar con un modelo de lenguaje usa la clave de API de la persona; HIPSO no pone ningún intermediario ni cobra nada, y las consultas las factura el proveedor.

#### Prepararlo

Se hace una vez, en *Proyecto → Ajustes → Asistente de IA* (o con el engranaje del panel):

| Servicio | Dirección | Modelo por defecto |
|---|---|---|
| DeepSeek | `https://api.deepseek.com` | `deepseek-chat` |
| OpenRouter | `https://openrouter.ai/api/v1` | `openai/gpt-4o-mini` |
| Claude (Anthropic) | `https://api.anthropic.com/v1`, con su capa de compatibilidad con la API de OpenAI | `claude-haiku-5-5` |
| ChatGPT (OpenAI) | `https://api.openai.com/v1` | `gpt-4o-mini` |
| Otro servicio compatible con OpenAI | la que se escriba (`…/v1`) | el que se escriba |

Se elige el servicio, se pega la clave (los espacios, las comillas y un «Bearer» pegado por error se quitan solos) y se pulsa *Probar conexión*. *Cargar modelos* pide al servicio su lista y deja elegir uno; también se puede escribir el nombre a mano. Cada servicio conserva su propia clave y su propio modelo, de modo que se puede cambiar de servicio sin volver a pegar nada. Las claves se guardan como texto en un archivo de la carpeta de configuración de HIPSO (`asistente.json`) y nunca salen del equipo salvo hacia el servicio elegido. En macOS y Linux solo puede leerlo el usuario, mientras que en Windows su protección es la de la propia cuenta, porque el archivo no va cifrado. Si la dirección de otro servicio empieza por `http://` y apunta a otro equipo, el programa avisa de que la clave y las consultas viajan sin cifrar.

#### Usarlo

Se escribe en la caja de abajo (*Intro* envía, *Mayús+Intro* salta de línea). La respuesta aparece mientras se escribe, con listas, tablas y código, y *Detener* la corta. Bajo cada respuesta están *Copiar* y, si creó un flujo, *Abrir en Flujos*, y se anota qué consultó. Con *＋* se empieza una conversación, con el reloj se abren las anteriores y el menú de perfil de arriba cambia de rol al momento.

Ejemplos de lo que se le puede pedir:

- «Explícame en profundidad cómo clasifica HIPSO una nube de puntos». Busca en el manual y lee los apartados que hacen falta.
- «¿Qué hace `tree-metrics` y con qué parámetros?». Lee la referencia exacta de la herramienta.
- «Describe la nube que tengo abierta y dime qué MDT me recomiendas». Describe el archivo (puntos, densidad, clases, retornos) y justifica el tamaño de celda y el método.
- «Explora esta tabla de parcelas». Da, por campo, el recuento, los vacíos, la media, la desviación, los cuartiles y la asimetría (o los valores más frecuentes), y las correlaciones fuertes.
- «Crea un flujo que haga el MDT y el CHM de mi nube y segmente los árboles». Construye el flujo y lo valida.

#### Qué sabe y qué hace

No lleva el manual en la cabeza: cada pregunta se contesta con unas pocas herramientas de consulta, todas de solo lectura:

| Herramienta | Para qué |
|---|---|
| `que_es_hipso` | Un resumen de qué es HIPSO: premisas, interfaz, grupos de herramientas y formatos. |
| `listar_herramientas` | Las órdenes por grupo, con su título y, si se pide un grupo, una línea de lo que hacen. |
| `ayuda_herramienta` | La referencia exacta de una orden: opciones con su valor por defecto, puertos de archivo y los apartados del manual que la explican. |
| `buscar_manual` y `leer_seccion` | Busca en el manual por palabras y lee el apartado elegido, por partes si es largo. |
| `capas_abiertas` | Las nubes, rásteres y capas que hay abiertas. |
| `describir_archivo` y `analisis_exploratorio` | Describe una nube, un ráster, una capa o una tabla abiertos en el programa, y los explora con estadísticos. |
| `crear_flujo` | Construye un flujo y lo valida contra las herramientas reales. |

Lo que el asistente lee de un archivo se envía al servicio elegido. Por ese motivo solo puede leer las capas y nubes que están abiertas, y si se le pide cualquier otro archivo del equipo contesta que primero hay que abrirlo (esto incluye los resultados de un flujo, que se leen una vez cargados en el mapa).

El asistente **no ejecuta** herramientas de HIPSO: arma el flujo y la persona lo ejecuta. `crear_flujo` comprueba que las herramientas, las opciones y los puertos existen y, si algo falla, devuelve el motivo para que el asistente lo corrija solo. El flujo se guarda en la carpeta `flujos_asistente` de la configuración y se abre en la pestaña *Flujos* con *Abrir en Flujos*, donde lo normal es que solo falten las rutas de los archivos de entrada.

#### Perfiles (roles)

Por defecto el asistente no tiene rol: es el asistente de HIPSO tal cual. En *Ajustes → Asistente de IA → Perfil (rol)* se puede elegir uno, que da al asistente el enfoque y el estilo de un especialista sin quitarle las reglas de fondo (no inventar, consultar la documentación y gastar pocos tokens):

| Perfil | Enfoque |
|---|---|
| GIS Analyst | Análisis territorial: sistemas de referencia, modelo de datos y topología, flujos de geoprocesamiento reproducibles y diseño cartográfico. |
| GIS Editor | Captura y depuración de datos: reglas de digitalización, topología, integridad de atributos y control de calidad, con listas de verificación. |
| LiDAR Analyst | Nubes de puntos: características del levantamiento, clasificación, MDT, MDS y CHM, métricas y exactitud, justificando umbrales y tamaños de celda. |
| LiDAR Editor | Depuración de nubes: ruido, refinamiento de la clasificación por perfiles, líneas de rotura y consistencia entre pasadas. |
| Remote Sensing Analyst | Teledetección: preprocesamiento, física espectral, índices, clasificación, series temporales y validación con matrices de confusión. |
| Spatial Data Analyst | Estadística espacial: autocorrelación, vecindad, patrones de puntos, redes e integración de datos. |
| Data Analyst | Análisis de datos: definición de métricas, calidad de los datos, análisis diagnóstico y visualización. |
| Data Scientist | Ciencia de datos: formulación, líneas base, prevención de fugas, validación, calibración y robustez. |
| Personalizado | El que escribe la persona: un nombre y un texto con quién es el asistente, qué prioriza, cómo responde y qué evita. |

#### Gastar pocos tokens

El coste de una consulta son los tokens que se envían y se reciben, y el asistente está diseñado para reducirlos:

- Las instrucciones son cortas (unos 400 tokens), y siempre iguales para una misma configuración, de modo que los servicios que guardan el inicio del mensaje en caché lo cobran mucho más barato.
- La documentación no viaja nunca entera: se busca y se lee solo el apartado necesario, cada resultado se recorta (a unos 4 500 caracteres) y los largos se leen por partes.
- Los resultados de las herramientas no se reenvían en las preguntas siguientes, y de la conversación solo se envían los últimos mensajes (8 por defecto), con las respuestas más antiguas recortadas.
- La *extensión* de las respuestas (breve, normal o en profundidad) y el tope de tokens de cada una se ajustan en *Ajustes*. Bajo cada respuesta se ven los tokens enviados y recibidos.

#### Conversaciones

Cada conversación es un archivo `.jsonl` (un mensaje por línea). Añadir un mensaje es añadir una línea, sin reescribir lo anterior, y listar las conversaciones lee solo la primera línea de cada archivo, de modo que sigue siendo instantáneo con miles de ellas. De los resultados de las herramientas solo se guarda su nombre. *Ajustes* permite elegir dónde:

- En la carpeta de configuración de HIPSO (por defecto).
- En una carpeta elegida (un disco externo, una carpeta sincronizada…). Al cambiar de carpeta, HIPSO ofrece mover las conversaciones que había en la anterior.
- En ninguna parte: solo duran mientras el programa está abierto.

Desde el menú del reloj se abre una conversación, se borra, se le cambia el título y se **exporta a Markdown**. *Abrir la carpeta* la muestra en el explorador de archivos, y *Borrar todas las conversaciones…* las elimina tras pedir confirmación.

#### Privacidad y límites

A los servicios solo llegan textos y cifras: las preguntas, lo que devuelven las herramientas del asistente (fragmentos del manual, descripciones y estadísticos de los archivos consultados) y los flujos. Nunca los archivos ni las imágenes. Los modelos pueden equivocarse o malinterpretar: lo que dicen de una herramienta sale de la referencia que consultan, pero conviene contrastar las decisiones importantes, y los parámetros que recomiendan son un punto de partida que hay que comprobar con los datos. Sin Internet no responde; el resto de HIPSO sigue funcionando.

## 5. Herramientas de consulta

Las herramientas de consulta no modifican la nube, solo la preguntan, y se agrupan según lo que miden.

### Consultar (Q)

*Consultar* (*Mapa → Información → Consultar*, tecla Q) interroga lo que hay bajo el cursor, sin modificar nada. Un clic selecciona el punto de la nube visible más cercano, dentro de unos 6 píxeles, lo rodea con un círculo blanco y abre una tarjeta en la esquina superior izquierda de la planta con sus coordenadas X, Y y Z, su clase (con el nombre ASPRS), su intensidad, su número de retorno (el retorno *n* de *m*) y su ID de fuente. Cuando la nube los tiene, la tarjeta añade el ángulo de barrido, la altura sobre el suelo (si está calculada, por ejemplo al colorear por ella), el número de copa (*treeID*) y, con varias nubes cargadas, el archivo de origen. Si no hay ningún punto a esa distancia, no se muestra tarjeta de punto.

La herramienta funciona también en el perfil y en la vista 3D, con la misma tarjeta y el mismo círculo. En el perfil se elige el punto más cercano al cursor dentro de la imagen del perfil, y en la vista 3D el más cercano a la cámara entre los que quedan a unos 6 píxeles del cursor.

Además, el mismo clic identifica todas las capas visibles en ese lugar y las lista en una segunda tarjeta: de cada ráster, el nombre de la capa y el valor de la celda (tres decimales); de cada imagen, el valor de cada banda; y de cada capa vectorial, el nombre, el número del elemento y los valores de sus campos (hasta catorce, con la indicación «… n campos más» si hay más). Las capas ocultas y las celdas sin dato no aparecen. Ambas tarjetas se cierran con su aspa, y *Limpiar marcas* (*Mapa → Navegación*) las quita también.

Como mucho se listan 100 elementos por capa bajo el cursor. Cuando hay más, la tarjeta dice cuántos quedan fuera, y basta con acercar la vista para consultarlos. Las categorías ocultas (apartado *Categorías*) no se consultan.

### Medir (W)

*Medir* (*Ver → Herramientas → Medir*, tecla W) dibuja sobre la planta una línea quebrada, un vértice por clic. Cada vértice toma, si hay un punto de la nube a menos de unos 6 píxeles, su cota Z, y con ellas la tarjeta verde junto al último vértice da cuatro cifras: el *último tramo* (distancia horizontal entre los dos últimos vértices), el *total* horizontal de toda la línea, la *distancia 3D* acumulada (que usa las cotas) y el desnivel *Δz* del último tramo. Los vértices sin cota (sin punto cercano) cuentan solo en horizontal. Con tres o más vértices, la tarjeta añade el área del polígono que forman (en m² y en hectáreas) y su perímetro. Un clic derecho borra la medición y vuelve a empezar, y volver a pulsar el botón *Medir* devuelve la herramienta *Zoom*.

### Densidad

*Densidad* (*Ver → Herramientas → Densidad*) calcula los puntos por metro cuadrado de un recuadro. Se arrastra con el botón izquierdo sobre la planta para dibujar el recuadro; al soltar, la barra de estado, a la derecha, escribe el número de puntos, el área del recuadro y el cociente en puntos por metro cuadrado («Densidad: 25 000 puntos en 400,0 m² = 62,50 pts/m²»). Cuenta los puntos de la muestra que dibuja la vista (limitada por *Máx.* en *Ver → Visualización*) y los multiplica por la decimación en uso, de modo que es una estimación (exacta cuando se ve 1 de cada 1), y respeta los filtros de clase y de retorno de *Ver → Visualización → Filtros*. Para una densidad exacta de todos los puntos de un archivo, la herramienta es *LiDAR → Calidad → Densidad de Voronoi* o la rejilla de densidad de `hipso raster`.

### TIN sombreado (T) y curvas de nivel

*TIN* (*Ver → Herramientas → TIN*, tecla T) sustituye los puntos por una superficie triangulada y sombreada de la nube, coloreada con el mismo atributo y la misma rampa que los puntos (*Ver → Visualización → Color*), con la luz fija a 315° y 45°. Mientras está activo, los puntos se ocultan. El engranaje contiguo fija con qué puntos se construye el TIN: *suelo* (solo la clase 2, para ver el terreno) o *todas las clases* (para ver el dosel y los edificios). Se calcula sobre una rejilla de hasta 1400 píxeles de lado y se rehace cuando cambian la nube, las clases o los colores. 

*Curvas de nivel* (*Ver → Herramientas → Curvas de nivel*) dibuja las curvas de esa misma superficie, con la *Equidistancia* (de 0,1 a 500 m, 5 por defecto) que se fija en el engranaje del TIN. Se pueden usar solas o sobre el TIN. Son solo una ayuda visual en pantalla: para escribir las curvas de nivel de un MDT o un CHM como capa de líneas 3D, la herramienta es `hipso contour`, y para un PNG de sombreado, `hipso hillshade`. La orden `hipso contour` escribe las curvas con el sistema de coordenadas del ráster.

### Perfil

*Perfil* (*Ver → Herramientas → Perfil*) dibuja una caja sobre la planta y muestra, en su propia ventana, una vista lateral de todos los puntos de esa franja. Se crea con tres clics: el extremo izquierdo del eje, el extremo derecho y un punto del borde de la caja, que fija su semiancho. Un clic derecho antes del tercer clic cancela la caja. Si la disposición de ventanas era solo *2D*, pasa a *2D + perfil*. La caja se mueve a lo ancho con la rueda del ratón o con las flechas arriba y abajo cuando el cursor está sobre el perfil; cuánto avanza en cada paso se elige en *Ver → Perfil → Paso*. El rótulo de la esquina da el intervalo de cotas, la longitud y el ancho de la caja y el número de puntos que caen dentro de ella, no el de toda la nube cargada.

| Control | Dónde | Qué hace |
|---|---|---|
| Ancho | *Ver → Perfil* | Ancho de la caja (de 0,5 a 1000 m); sustituye al que se fijó con el tercer clic. |
| Paso | *Ver → Perfil* | Cuánto avanza la caja con cada paso de la rueda o de las flechas: medio ancho, casi el ancho, el ancho completo o una distancia fija. |
| Eje (*Eje de capa*, *Quitar eje*) | *Ver → Perfil* | Recorre una línea de una capa vectorial: el perfil avanza por ella y gira con sus curvas. |
| Cuadrícula | *Ver → Perfil* | Líneas horizontales con las cotas en el lado izquierdo. |
| Puntos (− y +) | *Ver → Perfil* | Tamaño de los puntos del perfil, independiente del de la planta y el 3D. |
| Sin decimar | *Ver → Perfil* | Lee de los archivos todos los puntos de la caja, en segundo plano; desmarcada, usa los de la pantalla. |
| Color y filtros | *Ver → Visualización* | El perfil usa el mismo atributo, la misma rampa y los mismos filtros que la planta. |
| Selección sobre o bajo una línea | Panel *Edición* | Selecciona en el perfil todo lo que queda sobre o bajo una línea dibujada, y el pincel y las demás herramientas de selección también valen en él (capítulo 6). |

Arriba a la derecha de la ventana del perfil se lee el rango de cotas, la longitud y el ancho de la caja y el número de puntos que dibuja. Los rásteres visibles se dibujan como una línea sobre los puntos (véase más abajo).

Los ráster visibles (MDT, MDS…) se dibujan como una línea sobre el perfil, muestreados a lo largo del eje de la caja, con su nombre en la esquina inferior derecha y el eje vertical ampliado para abarcarlos. Si mezclas alturas absolutas con una nube o un ráster normalizado, la escala sale desproporcionada: no son comparables. La casilla *Cuadrícula* del grupo *Perfil* (*Ver → Perfil*) dibuja líneas horizontales con las cotas en el lado izquierdo; se puede quitar.

El perfil merece una explicación más detenida, porque no se comporta como el resto de la vista. Las flechas lo desplazan a lo largo de la nube y su ancho se ajusta en *Ver → Perfil*. Lo decisivo es que **no usa los puntos decimados de la planta y el 3D**: lee de los archivos, en segundo plano, **todos** los de la franja de su caja (y un margen lateral de tres anchos, para poder moverla sin releer; el margen se encoge en nubes muy densas, hasta cero, antes de renunciar a un solo punto). El tope de memoria es un octavo de la RAM del equipo (unos 89 millones de puntos en uno de 16 GB); solo si la caja por sí sola lo supera se dibuja 1 de cada 2, 4… y el registro lo dice. En el TLS, una caja de 300 × 10 m tiene 9,2 millones de puntos y se lee entera en 0,7 s. Mientras llegan se dibuja con los de pantalla, y arriba a la derecha se indica cuántos puntos hay ('leyendo todos…' mientras tanto). La caja del perfil se marca en rojo sobre la planta, pero solo mientras la ventana del perfil está a la vista (diseños *2D + perfil* y *2D + perfil + 3D*): en cualquier otro diseño la marca desaparece, y reaparece al volver a uno que lo incluya.

El tiempo de esa lectura depende del formato. Con la copia COPC en caché (o en una nube COPC) solo se leen y descomprimen los nodos que tocan la zona, con todos los núcleos; sin ella, en un LAS/LAZ normal hay que recorrer el archivo (unos segundos en nubes grandes), saltando los archivos que no tocan la zona. El tamaño de los puntos del perfil es propio (2 px por defecto, con los botones − y + de *Ver → Perfil*) y no depende del de la planta y el 3D. La casilla *Sin decimar* de *Ver → Perfil* controla esta lectura completa: desmarcada, el perfil usa los puntos de la pantalla.

### Capturar coordenadas

*Capturar coordenadas* (el icono de la mira, en la cabecera, junto a *Zoom anterior*) anota los puntos que se pulsen en la planta. Cada clic pone una cruz roja numerada y copia sus coordenadas al portapapeles; una ventana lista lo anotado, con *Mostrar en EPSG* para verlas en otro sistema (por ejemplo, 4326 da longitud y latitud) y botones para copiar una fila, copiar todo en una tabla de tres columnas separada por tabuladores o vaciar la lista. Las coordenadas llevan tres decimales (siete, si el sistema es geográfico). Otro clic en el icono devuelve la herramienta *Zoom*. El camino contrario, ir a unas coordenadas, es *Ir a coordenadas* en la barra de estado (apartado 4.9).

### EDA

El **EDA** (*Mapa → Información → EDA*) es un dock acoplado bajo las vistas, encima de la tabla de atributos, para conocer los datos antes de procesarlos. Se elige la *fuente* en la lista de la barra superior: una capa vectorial, una tabla CSV, TSV o XLSX abierta como capa (apartado 10), un ráster, o la nube de puntos. Tiene dos pestañas.

#### Gráficos

*Gráficos* dibuja tres a la vez, con la misma fuente: un **histograma** (con recuento logarítmico opcional y el número de barras a elegir), una **dispersión** de dos columnas (con una rejilla de densidad cuando hay muchos datos, para que no se vuelva una mancha, y la recta de ajuste con su r y su R²) y unas **cajas** (mediana, cuartiles, bigotes de Tukey y atípicos), que pueden agruparse por un campo de texto. Las columnas X e Y se eligen en listas. Con una capa vectorial o una tabla, los gráficos **están enlazados a la selección**: se arrastra un rectángulo en el histograma, la dispersión o las cajas para seleccionar esas filas (con Mayús se añaden y con Alt se quitan), y se ve lo seleccionado resaltado en todos los gráficos, en la tabla de atributos y en el mapa; y al revés, lo que se selecciona en el mapa o en la tabla se resalta en los gráficos. *Limpiar selección* la vacía. Con la nube de puntos, el rectángulo se convierte en una regla sobre atributos (por ejemplo, altura entre dos valores e intensidad entre otros dos), que se aplica a todos los puntos del archivo y no solo a los que se ven. Un ráster se mira, no se selecciona.

#### Estadísticas

*Estadísticas* es la tabla de cada columna numérica: el número de valores y cuántos faltan, media, desviación típica, mínimo, cuartiles, máximo y desviación absoluta mediana (MAD), con la opción de agrupar por un campo y de contar solo los seleccionados. Los cuartiles son el método 7 de Hyndman y Fan (1996), el de R y NumPy. *Copiar* pone la tabla en el portapapeles, con tabuladores, y *Exportar CSV…* la guarda (con la suma, además). Esta pestaña sustituye a las ventanas *Resumen estadístico* (vectorial) y *Estadísticas ráster*, que se quitaron de la cinta; las órdenes `hipso summary` y `hipso rstats` siguen para la línea de comandos y los flujos.

#### Guardar los gráficos

Cada gráfico se guarda como imagen PNG con el botón derecho sobre él (*Guardar esta imagen…* o *Guardar los tres gráficos…*) o con el menú *Guardar imagen* de la barra. La imagen es la que se ve en pantalla, sin los bordes del dock.

### Visor de escenas de Gaussian Splatting

Una escena de Gaussian Splatting (Kerbl et al., 2023) representa un lugar con millones de gaussianas 3D, cada una con su posición, su forma (una escala y un giro, es decir, una elipsoide), su color y su opacidad. Programas de entrenamiento las obtienen a partir de fotografías. HIPSO no las entrena: las muestra. Lo que sigue explica cómo se abren, cómo se miran, qué ajustes tienen y cómo se obtiene una escena a partir de una nube de puntos.

#### Abrir una escena

Se abre con *Abrir* (Ctrl+O), con *Visor de splats* en *Ver → Visualización* o arrastrándola a la ventana. Se admiten el PLY de 3DGS, que es el que escriben los programas de entrenamiento, y el formato `.splat`, de 32 bytes por gaussiana. De un PLY solo se usa el color de grado cero de los armónicos esféricos, que es el color medio de la gaussiana, sin los reflejos que cambian con el punto de vista. La escena aparece como una capa más en *Contenido* (con su propio icono), se puede ocultar, quitar y guardar en el proyecto, y su ventana se abre sola al terminar de leerla. Un `.splat` de seis millones de gaussianas se lee en una décima de segundo en un Apple M4.

El dibujo lo hace la tarjeta gráfica, de modo que necesita el renderizador wgpu, que es el de por defecto (apartado 4.11). Con OpenGL la escena no se abre y el registro lo dice. Cada gaussiana ocupa 76 bytes en la tarjeta (40 de sus datos, 4 de su lugar en el orden y 32 de su proyección), así que el límite lo pone la memoria de la tarjeta; el programa pide a esta el máximo tamaño de búfer que admite y avisa si la escena no cabe.

#### Navegación

La ventana usa los mismos gestos que la vista 3D: el botón izquierdo gira, el derecho y el central desplazan en el plano de la pantalla, la rueda acerca, Mayús con el izquierdo desplaza, Ctrl con el izquierdo acerca, las flechas y RePág y AvPág hacen lo mismo con el teclado, y un doble clic (o Inicio) encuadra la escena. El encuadre no usa la caja que envuelve a todas las gaussianas, porque las escenas entrenadas llevan gaussianas sueltas muy lejos que la harían enorme: usa la mediana de las posiciones y un percentil de su distancia a ella.

#### Aspecto de la escena

| Control | Qué hace |
|---|---|
| Eje vertical | Qué eje de la escena apunta hacia arriba: *−Y (la Y hacia abajo)*, que es lo que traen las escenas entrenadas con fotogrametría y el valor por defecto, *Y* o *Z*. El `.splat` que escribe HIPSO a partir de una nube ya viene con la Y hacia abajo. |
| Tamaño | Escala de todas las gaussianas (de 0,1 a 4). 1 es el tamaño con que se entrenó la escena; menos deja ver el interior de lo difuso. |
| Opacidad mínima | Las gaussianas menos opacas que este valor no se dibujan: limpia la niebla y las manchas sueltas. |
| Tamaño máx. | Las gaussianas mayores que este porcentaje del radio de la escena no se dibujan (por omisión el 5 %; con 0, *sin límite*, se ve todo). Son las manchas enormes del cielo y los flotantes de las escenas entrenadas al aire libre, que desde una cámara cualquiera tapan lo demás: en la escena *train* (Tanks and Temples) el 1 % mayor pasa de 5,5 % del radio, y quitarlo basta para ver el tren, mientras que en *garden* y en las nubes convertidas apenas se pierde nada. El tamaño de una gaussiana es la raíz de la traza de su covarianza, que no baja de su desviación mayor. |
| Encuadrar | Vuelve a la vista inicial. |

La barra está arriba de la ventana y los mismos controles están en la pestaña *Simbología* de la capa. Ocultar la capa en *Contenido* vacía la ventana sin cerrarla. El proyecto guarda, además de la ruta, estos ajustes, la posición de la cámara y si la ventana estaba abierta.

#### Convertir una nube de puntos en escena

Para mirar una nube sin más, no hace falta escribir ningún archivo: *Ver en el visor de splats*, en el menú del botón derecho de una nube en *Contenido*, o *Visor de splats* eligiendo un LAS o un LAZ, la convierten en memoria y abren la ventana. Sin ruido ni puntos retenidos y, si la nube pasa de 6 millones de puntos, con uno de cada tantos (el registro dice cuántos), para que la escena se mueva con soltura. Para guardarla, con todos los puntos que se quieran:

Una nube LiDAR o fotogramétrica no es una escena entrenada, pero se puede ver con el mismo visor: *Exportar puntos* en formato *Gaussian Splatting*, o `hipso export nube.laz -o escena.splat`, escribe cada punto como una gaussiana redonda y casi opaca. Su radio sigue a la distancia al vecino más cercano (0,9 de ella, acotada entre un cuarto y cinco veces la mediana), de manera que donde la nube es densa las gaussianas son pequeñas y donde es rala son grandes, y la superficie se ve continua. El color es el del punto, o una rampa de elevación si la nube no lo trae. Los filtros de *Exportar puntos* valen igual (clases, uno de cada *n* puntos, alturas sobre el suelo), y son la manera de reducir una nube grande: la escena admite 40 millones de gaussianas y la conversión guarda la nube entera en memoria, unos 70 bytes por punto. Las posiciones se escriben respecto al centro de la nube, porque una coordenada de mapa no cabe en un número de 32 bits sin perder los decímetros.

El vecino más cercano se busca en una rejilla de celdas cuyo lado se ajusta para que haya entre 1,5 y 4 puntos por celda ocupada, y se miran las 27 celdas de alrededor. Es un cálculo aproximado, pensado para dar un radio razonable y no para medir el espaciado.

#### Rendimiento

El programa ordena las gaussianas por profundidad en un hilo aparte cada vez que gira la cámara (una escena de 5,8 millones se ordena en unos 10 ms), y mientras llega el orden nuevo sigue dibujando con el anterior. Un desplazamiento de la cámara no cambia el orden. Con la tarjeta, un primer paso proyecta cada gaussiana a su elipse en pantalla y un segundo las dibuja de atrás adelante, mezcladas con transparencia. Medido con `--splat-bench`, que gira la cámara sin parar durante ocho segundos, en una ventana de 1 100 × 720 puntos (2 200 × 1 440 píxeles) en un Apple M4: una escena de 1,0 millones de gaussianas (*train*) se dibuja a 60 fotogramas por segundo, el tope de la pantalla, y una de 5,8 millones (*garden*) a 13. Con la escena grande el coste está en el relleno y la mezcla de los fragmentos, no en la proyección ni en el orden, y por ahora no se reduce la resolución mientras se mueve la cámara.

Las dos escenas de la medida son modelos públicos ya entrenados (las escenas *train*, de Tanks and Temples, y *garden*, de Mip-NeRF 360), que se usan solo para probar y no se distribuyen con el programa.

## 6. Edición de nubes de puntos

La edición es por selecciones: primero se eligen puntos, y después se les aplica una acción. Todas las herramientas están en el panel lateral, pestaña *Edición* (*Selección*, *Editar* e *Historial*), mientras que la navegación (zoom, desplazar, extensión, zoom anterior y *Limpiar marcas*) está en la cinta *Mapa → Navegación*. El proceso completo tiene seis pasos, y cada uno se apoya en el anterior.

La región es un rectángulo, un círculo, un polígono o un lazo dibujado en la planta, en el perfil o en la vista 3D. En el perfil se seleccionan puntos por su altura (copas, ruido por encima o por debajo del suelo), y en la planta por su posición. La combinación con la selección previa puede ser *Nueva*, *Añadir*, *Restar* o *Intersecar* (en el panel *Edición*, sección *Selección*, donde además se puede invertir la selección), y con el teclado Mayús añade, Alt resta y Ctrl interseca (*Proyecto → Atajos de teclado*). El filtro de atributos (clases, rango de Z, rango de intensidad y tipos de retorno) hace que solo se seleccionen los puntos que lo cumplen.

La acción es *Eliminar* o *Asignar clase*, y la lista incluye todas las clases, también las nuevas. *Deshacer* y *Rehacer* son los últimos botones de *Editar* (Ctrl+Z y Ctrl+Y), y el historial de ediciones añade una posibilidad que no suele existir en otros programas: cada edición tiene una casilla, y al quitarla se deshace esa edición sola, sin tocar las demás; al volver a marcarla se recupera. Una edición posterior que elige por clase ve los puntos tal como están en ese momento. Las ediciones desactivadas no se guardan, y *Descartar todo* vuelve a la nube original.

Al guardar la nube editada se escribe un archivo nuevo, y **el original nunca se modifica**. Las ediciones se aplican a todos los puntos del archivo, no solo a los que se ven en pantalla. Cuando hay puntos seleccionados, las herramientas de *LiDAR* trabajan únicamente sobre ellos.

### Pincel y selección sobre o bajo una línea

Cada herramienta trabaja en una vista, y los botones se apagan cuando esa vista no está abierta: las formas valen en la planta, el perfil y el 3D; los pinceles, en la planta y el perfil; la varita y el plano local, solo en la planta; las líneas del perfil, solo en el perfil, y la *Rebanada en 3D*, solo en el 3D. Si se cierra la vista de la herramienta activa, se vuelve al zoom. Además de las formas, hay dos pinceles (*Pincel redondo* y *Pincel cuadrado*) y dos herramientas de línea para el perfil. Con el pincel se arrastra sobre la planta o el perfil y se selecciona todo lo que el trazo toca; el tamaño se da en píxeles de pantalla (deslizador del panel *Edición*, o las teclas `[` y `]`), de modo que se acerca el zoom para retoques finos y se aleja para pasadas anchas. El trazo se convierte en metros al soltar el botón, y la edición guardada es la misma que se vio. Sirve para quitar un pájaro, un cable suelto o ruido pegado a un tronco sin dibujar un polígono cada vez. *Sobre una línea* y *Bajo una línea* se usan en el perfil: se arrastra para trazar una línea y se selecciona todo lo que queda por encima (o por debajo) a lo largo de ella, dentro de la caja del perfil; es la forma más rápida de limpiar puntos bajos bajo el suelo o ruido alto sobre las copas. El campo *Altura sobre la línea* (o *bajo la línea*) del panel *Edición* limita la selección a una franja de esa altura en metros pegada a la línea; con *sin límite*, que es el valor por defecto, se toma todo. Los pinceles y las líneas no funcionan en la vista 3D, donde sigue el lazo con rebanada. Como las demás selecciones, se combinan con Mayús, Alt y Ctrl.

### Seleccionar en la vista 3D

Mientras haya una herramienta de selección activa (rectángulo, círculo, polígono o lazo), la vista 3D también selecciona, y el trazo se dibuja directamente sobre la pantalla. Aparece aquí una complicación que la planta no tiene: el trazo es un cono de visión que atraviesa toda la escena, de modo que recoge los puntos que caen dentro del dibujo, tanto los de delante como los de detrás. En un tronco rodeado de ramas por todos los lados, eso significa seleccionar también las del lado contrario. La casilla *Rebanada en 3D ±* lo resuelve: limita la selección a una lámina, paralela a la pantalla, de los metros indicados a cada lado del centro de giro (el punto que queda en el medio de la vista al girar). Basta llevar el tronco al centro, fijar 0,5 m y dibujar el lazo para que solo cuenten las ramas próximas al plano del tronco.

La selección es geométrica, no depende de lo que se ve, y por eso vale igual para los puntos de la pantalla (una parte de la nube) que para todos los del archivo al guardar. La comprobación sobre una nube de 94 millones de puntos lo confirma: una selección en 3D sobre 7,85 millones de puntos tarda unos 12 ms, y el recuento sobre el archivo completo coincide con el estimado con una diferencia inferior al 0,03 %.

### Aislar selección

Una escena completa se muestra decimada (en esa nube, un punto de cada doce), y a esa densidad una rama fina apenas existe. El botón *Aislar selección* (panel *Edición*) fija un **foco**: la ventana que rodea a la selección se lee del archivo a toda su densidad y se dibuja solo lo seleccionado; lo demás queda oculto. No se crea ningún archivo ni se cambia de nube: las ediciones hechas con el foco puesto entran en el mismo historial de la nube de origen, se deshacen y rehacen igual, y *Guardar nube editada…* escribe la nube entera, con lo editado dentro del foco y todo lo demás intacto. Con el foco puesto, una selección y lo que se haga con ella (*Eliminar*, *Cambiar clase*, *Exportar puntos…*) solo alcanzan lo que cae dentro del foco, esté a la vista o no: un lazo sobre un árbol no toca los vecinos ocultos. *Volver a la nube* quita el foco y se ve toda la nube otra vez, con las ediciones hechas. Podar un árbol de escáner terrestre es corto: un círculo en la planta alrededor del árbol, *Aislar selección*, giro hasta ver las ramas de perfil, lazo en 3D (con rebanada si hace falta), *Eliminar*, *Volver a la nube* y guardar. Aislar de nuevo con un foco puesto lo acota más: queda lo que está en los dos.

El foco usa la **forma** de la selección (el rectángulo, el lazo, la rebanada…) y no sus filtros de atributos: si se aísla con un filtro de clase, entra todo lo que cae en esa forma, y los puntos que se reclasifican dentro del foco no salen de él. La lectura a toda densidad necesita la copia COPC de la caché, que se crea sola al abrir una nube LAS o LAZ grande; una nube pequeña, que ya se muestra entera, se dibuja tal cual y el foco solo oculta lo de fuera. Si la ventana del foco tiene más puntos que el presupuesto de las ventanas de detalle (unos tres millones), se dibujan los que caben. Cuando la nube viene de la herramienta *Cubicar árboles*, con los puntos del tronco y de las ramas en clases distintas (apartado 7.6), el filtro de clase evita incluso el trazo: se seleccionan las ramas por su clase.

### Guardar las ediciones y aplicarlas a otra nube

Las ediciones son reglas, no puntos reescritos, así que se pueden guardar aparte. *Guardar ediciones…* (panel *Edición*, grupo *Editar*) escribe en un archivo JSON todas las ediciones de la sesión, también las desactivadas, y *Cargar ediciones…* aplica las de un archivo a la nube abierta: sirve para repetir una limpieza en la hoja contigua. Las coordenadas se guardan absolutas, de modo que valen para cualquier nube del mismo sistema de coordenadas. Las mismas ediciones se aplican sin interfaz con `hipso apply-edits --edits sesion.json hoja.laz`, que escribe `…_editada` y da el mismo resultado que guardar desde el visor.

Mientras se edita, el visor guarda la sesión tras cada cambio en la carpeta de la caché (no junto a las nubes). Si el programa se cierra sin guardar la nube, al abrir las mismas nubes el panel ofrece *Recuperar* las ediciones o *Descartar* esa sesión. *Guardar nube editada…* borra la sesión de recuperación, y también la borran *Descartar todo* y deshacer hasta no dejar ninguna edición. La orden es `hipso apply-edits`.

### 6.1 Histogramas: detectar puntos raros

*Edición → Editar → Histogramas* abre una ventana con el histograma de un atributo de los puntos en pantalla: elevación, intensidad, número de retorno, número de retornos, clase, pasada (ID de fuente) y ángulo de barrido. Cada barra cuenta los puntos de un intervalo.

Las barras se marcan con un clic o arrastrando sobre varias (si el arrastre empieza en una barra marcada, se desmarcan). Se pueden marcar barras en varios atributos a la vez, y un punto se selecciona si cae en las barras marcadas de todos ellos; los atributos con marcas llevan un punto (●) en la lista. El botón de selección convierte las marcas en una selección, que se combina con la anterior según el modo *Combinar selección* de la cinta y respeta el *Filtro de atributos*, y después se puede *Eliminar* o *Asignar clase* desde botones de la propia ventana.

La escala logarítmica está activa por defecto, porque deja ver las barras con pocos puntos, que son precisamente las de los valores raros. *Solo los puntos seleccionados* hace el histograma únicamente de la selección actual, para afinarla. Bajo el gráfico se muestran el número de puntos, el mínimo, el máximo, la media, la desviación típica, la mediana, los cuartiles y la MAD, y la línea blanca de la base marca la mediana.

Buscar los valores raros a ojo es poco reproducible, por lo que la ventana ofrece cuatro criterios estadísticos cuyos límites se dibujan como líneas naranjas.

| Criterio | Límites | Cuándo usarlo |
|---|---|---|
| Tukey | Q1 − k·RIC y Q3 + k·RIC (k = 1,5; con 3, solo extremos) | General; no le afectan los propios valores raros |
| Robusto (MAD) | mediana ± z·1,4826·MAD (z = 3,5) | Distribuciones muy asimétricas |
| Desviaciones típicas | media ± k·σ (k = 3) | Datos de forma similar a la normal |
| Percentiles | el p % más bajo y más alto | Cuando se quiere una cantidad fija de puntos |

*Marcar los raros de este atributo* los marca como barras, y *Seleccionar los raros de cualquier atributo* aplica el criterio a todos los atributos y selecciona los puntos raros en alguno de ellos. Si un atributo casi no varía (casi todos los valores son iguales), el criterio no puede decidir y lo avisa. Los estadísticos se calculan sobre los puntos que se ven en pantalla, pero al guardar, la regla se aplica a todos los puntos del archivo. El ángulo de barrido se compara en el visor con una décima de grado de resolución.

### 6.2 Clases ASPRS y clases nuevas

HIPSO usa la tabla vigente de ASPRS (LAS 1.4): 0 nunca clasificado, 1 sin clasificar, 2 suelo, 3 a 5 vegetación baja, media y alta, 6 edificio, 7 punto bajo (ruido), 9 agua, 10 ferrocarril, 11 carretera, 13 y 14 cables, 15 torre, 16 conector, 17 tablero de puente, 18 ruido alto, 19 estructura elevada, 20 suelo ignorado, 21 nieve y 22 exclusión temporal. Los códigos 23 a 63 están reservados, y 64 a 255 son libres para el usuario.

Para añadir una clase se abre *Ver → Visualización → Filtros → Clases y colores…*, se escribe el código y el nombre, y se pulsa *Añadir*; el color se cambia con el selector. Las clases propias se guardan para la próxima vez. Un detalle de formato condiciona su uso: los LAS anteriores a la versión 1.4 solo guardan clases hasta la 31, y por eso, si se guarda una edición con una clase mayor, el archivo se escribe como LAS 1.4 automáticamente.

La misma ventana, *Clases visibles y colores*, gobierna lo que se ve: cada clase tiene su casilla, su color y el número de puntos; *Todas* y *Ninguna* marcan o desmarcan el conjunto, *Colores por defecto* devuelve los colores de partida, y la papelera quita de la lista una clase propia.

La edición, en resumen, nunca toca el original y siempre es reversible hasta el momento de guardar. Esa es la propiedad que permite trabajar con pocos clics sin miedo a equivocarse, y de ella dependen todos los procesos de la familia *LiDAR* (capítulo 7).

## 7. LiDAR

La familia *LiDAR* del panel de herramientas reúne las herramientas que parten de una nube de puntos, en seis grupos ordenados como suelen usarse en un trabajo real: *Preparar* (*Clasificar*, *Asignar proyección*, *Exportar puntos*, *Recortar con polígonos*, *Adelgazar nube*, *Alturas sobre suelo*, *Quitar duplicados*, *Colorear con imagen*, *Normalizar intensidad* e *Imagen de intensidad*), *Calidad* (*Comparar nubes*, *Ajustar nubes*, *Entre pasadas*, *Líneas de vuelo*, *Densidad de Voronoi*, *Unir nubes* y *Validar MDT*), *Superficies* (*MDT*, *MDS / CHM* y *Cambio de la cubierta vegetal*), *ALS* (nubes aéreas: *Extraer muestras*, *Métricas por celda*, *Modelos de transición*, *Segmentar con CHM*, *Segmentar con puntos*, *Métricas por árbol*, *Análisis por objetos*, *Huecos del dosel* y *Métricas de vóxeles*), *TLS* (escáner terrestre: *Clasificar árboles y suelo*, *Separar árboles* y *Cubicar árboles*) e *Infraestructuras* (*Corredores eléctricos*). La información de las nubes y de las demás capas está en la pestaña *Información* del panel lateral. El relieve, la hidrología, las rutas y los volúmenes están en la familia *Ráster*, grupo *Análisis del terreno*, porque trabajan sobre cualquier MDT y no solo sobre una nube, y se describen en el apartado 8.3. El apartado 4.5 explica cada botón de la pestaña, y este capítulo, el método que hay detrás, con un apartado por grupo de la cinta y un título por herramienta. La única excepción es *Clasificar*, que por su extensión tiene apartado propio (7.2).

La cinta se adapta al ancho de la ventana. Si no caben todos los grupos, los de la derecha se pliegan en un botón grande con su nombre y una flecha (▾) que despliega sus herramientas, así que todas quedan siempre a un clic.

Las herramientas procesan cada hoja por separado y dan un resultado por hoja, sin unirlas nunca (salvo el mosaico, si se pide). Los nombres de los resultados se calculan a partir de la entrada y de los ajustes (`datos_1_mdt_1m.tif`), y no pisan resultados anteriores (se añaden `_2`, `_3`…).

**Cuánto falta.** Mientras un proceso corre, la barra de estado muestra el tiempo transcurrido y, si el proceso sabe cuánto trabajo tiene, el porcentaje y una estimación de lo que queda (`42 % · quedan ~ 3 min 20 s`). El *Registro* repite esa línea cada 30 segundos, también al cargar nubes grandes, para poder distinguir un trabajo que avanza de uno colgado. La estimación es aproximada, porque se calcula con la velocidad media hasta ese momento, y mejora a medida que avanza. Los procesos que no declaran su tamaño solo muestran el tiempo.

### 7.1 Preparar

Esta primera etapa existe porque casi todo lo que sigue (modelos, métricas, segmentación) depende de que la nube tenga sistema de coordenadas, una densidad homogénea y el suelo bien clasificado. Un error en este paso se arrastra, sin avisar, a todos los productos posteriores.

#### Asignar proyección

Da a una nube sin sistema de coordenadas el de otra nube o un código EPSG. Escribe una copia (`…_crs`), y los puntos no se tocan, solo la cabecera.

#### Exportar puntos

Saca los puntos a otro formato. Por defecto escribe una nube LAZ sin normalizar, y también se puede elegir LAS, texto (ASCII) con las columnas que se quieran, o shapefile 3D (PointZ). Se puede filtrar por clases y tomar uno de cada *n* puntos. Si se marca *Normalizar*, la herramienta pide el MDT y exporta alturas sobre el suelo: a la cota de cada punto se le resta la del MDT de su propia nube en ese lugar. Con varias nubes, cada una usa su MDT (el último que se calculó para ella, salvo que se indique uno a mano). Los puntos que quedan fuera del MDT no se exportan, y el mensaje final dice cuántos fueron.

La normalización resulta útil para trabajar con otros programas que esperan alturas normalizadas, o para compartir un conjunto ya listo para métricas o segmentación. Es tan buena como el MDT: uno con errores deja puntos de suelo con alturas de unos decímetros. En la línea de comandos: `hipso export nube.laz --normalize -o altura.laz` (con `--dtm mdt.tif` si no es el último MDT de esa nube; `.las`, `.laz`, `.shp` o texto según la extensión).

##### Exportar a COPC

Elegir el formato COPC en *Exportar puntos* reescribe la nube como COPC (Cloud Optimized Point Cloud), un LAZ 1.4 normal cuyos bloques son los nodos de un octree. Cada nodo guarda, de cada celda de una malla de 128 × 128 × 128 sobre su cubo, un punto de cada clase presente en ella, y pasa el resto a sus ocho hijos (con un solo punto por celda, al filtrar por clase quedaban huecos en los niveles gruesos, que son los que se ven de lejos), hasta nodos de 100 000 puntos como mucho. Cualquier programa que lea LAZ lo lee entero, y los que conocen COPC (QGIS, visores web, este mismo programa) leen solo la zona y el detalle que necesitan: recortar 4 ha de una hoja de 13 millones de puntos lee menos de un millón.

Se conservan todos los atributos (comprobado punto a punto con lidR). Los formatos 0 a 3 pasan a 6 o 7, que son los que admite COPC, y el sistema de coordenadas se escribe como WKT, que COPC exige (si la nube no lo declara, el informe avisa). La nube se ordena en memoria: hasta 30 millones de puntos se sostiene entera (unos 70 bytes por punto) y, por encima, se lee dos veces, una para las posiciones y otra, por lotes de nodos, para los registros de cada bloque, con lo que la memoria baja a unos 35-50 bytes por punto (el fichero resultante es idéntico). Por encima de 100 millones de puntos se escribe por celdas , sin límite práctico de tamaño. Una hoja PNOA de 13 millones de puntos tarda 1,3 s. Escribe `<nombre>.copc.laz`. En la línea de comandos: `hipso copc nube.laz`.

#### Recortar con polígonos

*Recortar con polígonos* (en *LiDAR → Preparar*) recorta las nubes con una capa de polígonos: una nube por polígono, o una sola ajustada al perímetro de todos, con un búfer opcional que deja una zona de seguridad. El búfer no construye un polígono mayor: cada punto se compara con su distancia al borde del polígono (exacta, con esquinas redondeadas), lo que prepara el recorte en milisegundos; construir el polígono ampliado con la operación de búfer de capas cuesta segundos con un polígono de 50 000 vértices y solo compensa con decenas de millones de puntos por polígono, por lo que se mantienen las dos formas.

#### Adelgazar nube

Reduce la densidad sin cambiar la extensión. Se usa para llevar a la misma densidad nubes de coberturas distintas (por ejemplo, la primera y la tercera cobertura del PNOA) antes de compararlas o de calcular métricas, puesto que casi todas las métricas dependen de la densidad de puntos, y también para aligerar nubes demasiado densas. Admite varios criterios. La *densidad objetivo* es el número de puntos por metro cuadrado que deben quedar, elegidos al azar (una nube menos densa se deja igual). *Un punto por celda* conserva el más cercano al centro, el más bajo, el más alto o el del percentil elegido (50 es la mediana); el más bajo conserva el suelo, y el más alto, las copas. Las *celdas 3D* conservan paredes y pendientes. Quedan, por último, *uno de cada n*, *eliminar uno de cada n* y *muestreo al azar*. Su ventaja es que constituye la forma más simple de homogeneizar, y su límite, que descarta información de forma irreversible, por lo que trabaja siempre sobre una copia.

#### Alturas sobre suelo

*LiDAR → Preparar → Alturas sobre suelo* (`hipso hag`) calcula la altura de cada punto sobre el suelo a partir de los puntos de suelo (clase 2) de la propia nube. Una TIN de ellos da el suelo bajo cada punto, y no hace falta, por tanto, un MDT aparte. Si la nube no tiene suelo clasificado, la herramienta se niega y lo dice (hay que clasificarla antes). Los puntos que son suelo (clase 2) valen exactamente 0 m, no unos milímetros por encima o por debajo, y el ruido conserva su altura (puede ser negativa).

El resultado es una copia nueva (`…_alturas`) con la altura como atributo extra HeightAboveGround (decimal, legible por otros programas) y las cotas intactas. Con la opción de normalizar (`--replace-z`), la altura sustituye a la cota (`…_normalizada`) y se descartan los puntos sin suelo debajo. La celda del suelo (0,5 m) fija el detalle, y en una hoja de 9 millones de puntos el cálculo tarda unos 3 s. En el borde de la nube el suelo se rellena, y la altura puede variar unos centímetros.

#### Quitar duplicados

*LiDAR → Preparar → Quitar duplicados* elimina los puntos con las mismas x, y, z (y, si se marca, la misma clase, tiempo GPS, intensidad, retorno o pasada), dejando uno de cada grupo o ninguno. Es útil en nubes unidas de hojas que se solapan, o en entregas con pulsos repetidos, porque los duplicados exactos distorsionan la densidad y las métricas. Su límite es que solo quita coincidencias exactas: los puntos casi coincidentes (ruido de milímetros) no se detectan. Escribe un archivo nuevo.

#### Colorear con imagen

A cada punto el color del píxel de una imagen del mismo sitio, normalmente una ortofoto (PNOA, por ejemplo), y el infrarrojo cercano si la nube es de formato 8 y la imagen tiene esa banda. Se eligen las bandas de rojo, verde y azul (1, 2 y 3 por defecto). Las nubes sin color (formatos 0, 1 y 6) se guardan en formato 7 (LAS 1.4: se conserva todo y la clase pasa a ocupar un byte entero), y las de forma de onda (4 y 9) no se convierten.

La imagen se lee una vez por nube y solo en su extensión; si esa ventana no cabe en memoria, se usa una vista reducida de la propia imagen y el informe lo dice. Los puntos que la imagen no cubre quedan en negro, o con su color si se marca la casilla. Escribe `…_rgb`. Sirve para ver la nube con su aspecto real, para distinguir copas de suelo o de tejados por el color, o para calcular métricas espectrales por árbol. La imagen debe estar en el sistema de la nube, y una ortofoto de otra fecha, o con las copas inclinadas por la perspectiva, da a algunos puntos el color de lo que tienen al lado. Una hoja PNOA de 13 millones de puntos se colorea en 1,5 s. En la línea de comandos: `hipso colorize nube.laz --image orto.tif`.

#### Normalizar intensidad

Parte de un hecho físico: la energía que vuelve al escáner cae con el cuadrado de la distancia, y la misma superficie sale por ello más oscura en el borde de una pasada o desde una pasada más alta. Cada intensidad se multiplica por (R / R_ref)^a (Höfle y Pfeifer, 2007), con *a* = 2 para superficies extensas (suelo, copas) y en torno a 3 para cables y bordes; R_ref es por defecto la distancia media de la nube, para que los valores conserven su tamaño habitual.

La distancia R de cada punto sale de la trayectoria del vuelo (un archivo de texto con líneas 'tiempo x y z', en el tiempo GPS y el sistema de la nube, que es lo más exacto) o, en su defecto, de la altitud de vuelo constante y el ángulo de escaneo: R = (altitud − z) / cos(ángulo). Los puntos sin distancia calculable (fuera de la trayectoria) conservan su intensidad, y el informe dice cuántos son. Escribe `…_intensidad`. Conviene aplicarla antes de usar la intensidad en clasificaciones, métricas o comparaciones entre pasadas y vuelos. No corrige el ángulo de incidencia sobre la superficie, ni la atmósfera, ni las diferencias entre sensores. En la línea de comandos: `hipso intensity nube.laz --trajectory tray.txt` o `--altitude 3200`. Un barrido aéreo no pasa de unos ±60° de ángulo de escaneo: si más del 1 % de los puntos lo supera, el campo guarda otra cosa (hay nubes de dron así), el informe lo avisa y la distancia se mide en vertical, sin dividir por el coseno, en lugar de multiplicarla por cinco.

#### Imagen de intensidad

Hace, por cada nube cargada, una imagen en tonos de gris: en cada celda, la intensidad media de sus puntos, guardada como GeoTIFF en el sistema de la nube. Con una celda de 0,5 a 1 m se parece a una ortofoto en blanco y negro y sirve de fondo para digitalizar o de base para la ortofoto; para el color de los puntos está *Colorear con imagen*.

Se ajusta la celda (1 m por defecto; el botón *Celda automática* pone 3 veces la separación media de los puntos, y entre 2 y 4 veces deja pocas celdas vacías y conserva el detalle), los retornos (F primeros y únicos, L últimos, A todos, o los números de retorno; los primeros dan la imagen más nítida) y las clases (una lista como 2,5 o, con «~», todas menos esas; con las clases vacías se dejan fuera el ruido y los puntos retenidos). Las celdas sin puntos se rellenan con la media de sus vecinas hasta el número de celdas indicado en *Rellenar huecos de hasta* (2 por defecto); los huecos mayores, como el agua o una falta de pasada, quedan vacíos y transparentes, no a 0. La imagen se recorta a las celdas que tienen puntos y no a la caja de la cabecera, que en pasadas oblicuas o con una cabecera mal escrita contiene mucho espacio vacío.

La intensidad se corrige antes por el ángulo de escaneo, sin pedir nada: la energía que vuelve al escáner cae con el cuadrado de la distancia, y sobre terreno llano esa distancia crece como 1 / cos(ángulo), así que cada intensidad se multiplica por 1 / cos² del ángulo (hasta 45°) y la altura de vuelo no hace falta. Es una corrección sencilla que quita el oscurecimiento de los bordes de pasada; no tiene en cuenta el relieve, el ángulo de incidencia ni la atmósfera. Con la trayectoria o la altura de vuelo, *Normalizar intensidad* es más exacta y se puede aplicar antes. Después se estira del percentil 2 al 98 de todas las hojas juntas y se guarda como imagen de 8 bits (los tonos van de 1 a 255; el 0 es «sin dato»), con la misma escala en todas las hojas para que se unan sin saltos de tono. El informe da el rango de intensidades que corresponde a esa escala. Como la imagen es de 8 bits, ya no sirve para análisis de intensidad: para eso, usa la nube.

Escribe `…_intensidad_1m.tif`, y con la casilla *Unir las hojas en un mosaico* un `…_intensidad_1m_mosaico.tif` con todas las hojas; donde se solapan se toma la media de las hojas. Los rásteres de hoja también se pueden unir después con *Mosaico*, en la familia *Ráster*. Se hace en una sola pasada y la memoria sigue al tamaño de la imagen, no al de la nube. En la línea de comandos, `hipso raster nube.laz --stat mean-intensity --cell 1` da la intensidad media cruda, en 32 bits y sin corregir ni recortar.

#### Propagar clase

Copia la clase de una nube de referencia, ya clasificada, a los puntos de otra más densa: cada punto toma la clase del punto de referencia más cercano dentro de un radio, y los que no tienen ninguno a esa distancia conservan la suya. Permite clasificar con un algoritmo costoso solo una fracción de los puntos (por ejemplo, una versión adelgazada con *Adelgazar nube*) y obtener la clasificación de todos. El flujo habitual es *Adelgazar nube*, *Clasificar* sobre la nube adelgazada y *Propagar clase* sobre la nube completa. La referencia se carga en memoria (unos 13 bytes por punto) y la nube destino se recorre en flujo, de modo que no hace falta que quepa entera. Escribe una copia nueva (`…_propagada`) y el original no se toca. En la línea de comandos es `hipso propagate-class`.

#### Editar con capas

Borra, retiene o reclasifica los puntos de la nube cargada que están dentro de polígonos o a cierta distancia de líneas (ejes, caminos, cauces), con filtros de clase y de cota, sin tener que dibujar la selección. Es la misma edición del panel *Edición* (capítulo 6), pero con la región tomada de una capa vectorial. Escribe una copia nueva (`…_editada`) y el original no se toca. En la línea de comandos es `hipso edit`.

### 7.2 Clasificar

Aplica los pasos que se elijan, por teselas y en este orden: solape entre pasadas, ruido, suelo, edificios, vegetación por alturas, cables y postes, carreteras y agua, y por último las reglas. La ventana de clasificación tiene tres pestañas: *Clasificación* (los pasos, uno por apartado y en el mismo orden en que se ejecutan), *Reglas* y *Teselas y rendimiento*. En cada paso con varios métodos (ruido, suelo) se elige uno con un botón de selección. Las edificaciones van antes que la vegetación porque la vegetación solo toma los puntos que no son suelo ni edificio, y las reglas van al final porque ven y pueden cambiar lo que hizo cualquier paso anterior.

#### Una clasificación para distintos sensores

Cada paso es independiente: se activan solo los que hacen falta y se escribe el orden y los valores en una receta (véase *Recetas*), de modo que la misma herramienta sirve para una hoja del PNOA, para un vuelo de dron y para una línea eléctrica. Lo que depende de la densidad de puntos o de la escala del sensor se ajusta solo:

| Paso | Qué se ajusta solo |
|---|---|
| Cables | El radio del entorno es seis veces la separación de los puntos de la tesela (de 0,6 a 3 m) y, en una nube dispersa, también una vez y media y dos veces ese, y los trozos de conductor que un vuelo con pocas pasadas ve separados se unen si van en fila |
| Postes y torres | Los puntos que puede tener una torre crecen con la densidad (en estructuras de 15 m o más), y los cultivos bajos al pie no cuentan como copa |
| Carreteras y agua | El límite de intensidad es una parte de la intensidad mediana del suelo de la tesela, de modo que vale con 16 bits o con valores de 0 a 255 |
| Solape | No aparta las celdas a las que llegan más de dos pasadas (un vuelo con pasadas repetidas las suma) |

Lo que no se ajusta solo es lo propio de cada terreno y de cada uso: el método de suelo y su umbral, la altura de los estratos de vegetación, el margen de los edificios y las reglas. Se eligen en la ventana, se guardan en una receta y se aplican igual a todas las hojas de un bloque. Los pasos se han medido con hojas del PNOA (clasificación del proveedor, que no es una verdad) y con las nubes etiquetadas a mano de DALES (aéreas, de 9 y 45 puntos/m²). Se han probado, sin etiquetas a mano, con un vuelo de dron de unos 100 puntos/m² y con tiras sobre líneas eléctricas de 290 y 471 puntos/m², y no se han probado con escáneres móviles ni terrestres. Lo medido está en cada paso y en el apartado de recetas.

#### Solape entre pasadas (clase 12)

Donde dos pasadas de vuelo cubren el mismo terreno, sus puntos lo describen dos veces. Este paso aparta los puntos de las pasadas que sobran y los pasa a la clase 12 (la clase ASPRS de puntos de solape), de modo que ninguno de los pasos siguientes (ruido, suelo, edificios...) los usa, ni tampoco las reglas ni el MDT.

El terreno se divide en celdas cuadradas (5 m por defecto). En una celda a la que llegan varias pasadas, la que tiene el menor ángulo de barrido medio, en valor absoluto, es la que mejor la ve (la más cercana al nadir) y se queda con la celda; los puntos de las demás son solape. Una celda con una sola pasada no tiene solape, y un archivo sin identificador de pasada ni ángulo de barrido tampoco. Tampoco la tiene una celda a la que llegan más de dos pasadas: el solape lateral entre tiras pone dos pasadas sobre una celda (tres en las esquinas), mientras que un vuelo con varias pasadas sobre el mismo terreno (un dron, vuelos cruzados) las suma, y apartarlas quitaría puntos a los cables y a las estructuras finas. En una tira de cuatro pasadas sobre la misma zona (290 puntos/m²) el paso aparta ahora el 1,3 % de los puntos, y antes apartaba el 73 %. Se activa con *Apartar el solape* en la ventana de clasificación o con `--overlap` (`--overlap-cell`) en la línea de comandos.

#### Ruido

Hay tres métodos, que se eligen en la ventana de clasificación y marcan como ruido (clase 7) los puntos que descartan.

##### Puntos aislados

Son los puntos que apenas tienen vecinos en un bloque de 3 × 3 × 3 celdas. Es rápido y basta para los puntos sueltos muy por encima o por debajo del grueso de la nube (pájaros, reflejos, errores del sensor), pero no detecta ruido en nubes dispersas.

##### SOR (filtro estadístico)

Descarta el punto cuya distancia media a sus *k* vecinos supera la media general más *m* desviaciones típicas (Rusu et al., 2008); se adapta mejor a densidades que cambian de una zona a otra, aunque cuesta más y puede borrar puntos legítimos en bordes y estructuras finas.

##### ELM (mínimo local extendido)

Busca el ruido por debajo del suelo: agrupa los puntos en celdas cuadradas (10 m por defecto) y toma el punto más bajo de cada una. Ese punto es ruido bajo cuando queda al menos un umbral (3 m por defecto) por debajo del cuartil inferior de las alturas de su propia celda y, a la vez, por debajo de la mediana de los puntos más bajos de las ocho celdas que la rodean; la segunda condición evita marcar el suelo legítimo de una vaguada. Se repite sin los puntos ya marcados, de modo que una ráfaga de puntos bajos en una celda se retira capa a capa. Es una variante propia del mínimo local extendido y no equivale al filtro del mismo nombre de otros programas. Contrastado con una hoja PNOA de 1 km² (12,9 millones de puntos) no marca ningún punto legítimo, y con 901 puntos de ruido bajo añadidos a 8 m por debajo del suelo en una zona de 400 × 400 m detecta el 96 % con celdas de 10 m (con celdas de 20 m, en terreno con relieve, baja al 13 %: en celdas grandes el relieve esconde el ruido). Se elige en la ventana de clasificación (*Ruido → Puntos bajos (ELM)*, con la celda y la bajada mínima) o en la línea de comandos con `--noise elm` (`--elm-cell`, `--elm-threshold`).

#### Suelo (clase 2)

No existe un método mejor en todos los casos, porque la elección depende del relieve, de la densidad y de la vegetación. Lo razonable es probar dos o tres en una hoja representativa y comparar los MDT resultantes, mirando el sombreado y no solo las cifras.

| Método | Cuándo es más útil | Ventajas | Problemas |
|---|---|---|---|
| Iterativo de Kraus y Pfeifer | Bosque con suelo visible entre los árboles y relieve suave o medio | Pocos parámetros; robusto frente a la vegetación baja porque va dando menos peso a los puntos altos | Terreno muy abrupto y edificios grandes; en bosque muy denso puede dejar el suelo algo alto |
| Curvatura multiescala (MCC) | Bosque cerrado con sotobosque y relieve ondulado | Pensado para bosque; resiste la vegetación baja | Sensible al umbral de curvatura y al número de escalas; más lento |
| Simulación de tela (CSF) | Terreno de pendiente suave a media, con poca preparación | Pocos parámetros intuitivos (rigidez, resolución de la tela); rápido | En laderas muy pronunciadas o con escarpes la tela «cuelga»; hay que bajar la rigidez en relieve (1) y subirla en llano o zona urbana (3). Con nubes poco densas (1 a 2 puntos/m²) conviene subir la resolución de la tela a 1 o 2 m, o se cuela vegetación en el suelo, a costa de perder algo de suelo en las laderas |
| Morfológico progresivo (PMF) | Zona urbana o mixta, también con pendiente | Muy rápido; fácil de entender; de los mejores en la prueba de la ISPRS | La ventana máxima debe superar al edificio más grande; en bosque denso con pocos puntos de suelo toma vegetación baja por suelo |
| Morfológico simple (SMRF) | Terreno con pendiente y objetos de tamaños distintos; nubes grandes | El más rápido (de 3 a 5 veces más que PMF y de 15 a 30 más que CSF en recortes de 1,3 a 5,5 millones de puntos); el mejor en la prueba de la ISPRS; la pendiente máxima del terreno es un parámetro con sentido físico | Con pocos retornos de suelo bajo el bosque denso rellena con el suelo más cercano; ventana cuadrada |
| Axelsson (TIN progresivo) | Nubes densas y de poco ruido, con edificios y terreno con pendiente | Densifica el suelo respetando el relieve; método clásico | Si hay estructuras mayores que la celda de las semillas hay que subirla; más parámetros; es el más lento y, con los valores por defecto, el que más vegetación baja toma por suelo en bosque denso (véase *Ajuste frente al PNOA*) |
| Clase 2 existente | La entrega ya viene clasificada (por ejemplo, PNOA) | Es lo más rápido y no cambia nada | La calidad es la del proveedor; no se puede mejorar sin reclasificar |

##### Iterativo de Kraus y Pfeifer

Ajusta una superficie por mínimos cuadrados con pesos; los puntos muy por encima de ella pesan menos en cada vuelta, así que la superficie 'baja' hasta el suelo, y después se aceptan los puntos que están a menos de una distancia de ella (Kraus y Pfeifer, 1998).

##### Curvatura multiescala (MCC)

Compara cada punto con una superficie curva ajustada a varias escalas, y el que se desvía menos que el umbral es suelo (Evans y Hudak, 2007). Contrastado con la implementación de lidR sobre cinco escenas sintéticas (llano, ladera de 25°, colinas, una ciudad y un bosque), coincide con ella en el 92 al 100 % de los puntos y comparte sus límites: en ladera fuerte y en bosque denso pierde del 3 al 7 % del suelo, y toma por suelo el centro de los tejados anchos. El resultado no depende del orden en que vengan los puntos en el archivo: el origen de la malla y el desempate se fijan por las coordenadas.

##### Simulación de tela (CSF)

Da la vuelta a la nube y deja caer una tela con rigidez ajustable; los puntos que quedan a menos de un umbral de la tela son suelo (Zhang et al., 2016). La caída por paso y la corrección de los muelles siguen las constantes publicadas por los autores, y los muelles unen cada partícula con sus ocho vecinos (los cuatro contiguos y los cuatro diagonales), lo que mantiene la tela tendida sobre un tejado ancho en lugar de dejarla hundirse en su centro. Contrastado con la implementación de lidR sobre las mismas cinco escenas sintéticas, coincide con ella en el 99 al 100 % de los puntos.

##### Morfológico progresivo (PMF)

Aplica aperturas del mínimo con ventanas cada vez mayores, y el punto que sube más que un umbral que crece con la ventana no es suelo (Zhang et al., 2003).

##### Morfológico simple (SMRF)

Trabaja sobre la rejilla del punto más bajo de cada celda. Unas aperturas con ventanas que crecen de una en una celda marcan como objeto lo que cae más de lo que permite la pendiente máxima (*pendiente*, 0,15); lo que no es objeto, rellenado donde falta, es una superficie provisional, y un punto es suelo si está a menos de un *umbral* (0,5 m) más un *factor* (1,25) por la pendiente de esa superficie (Pingel, Clarke y McBride, 2013). Detecta además los puntos bajos aislados. La *ventana máxima* (radio, 18 m) debe superar al edificio más grande. En la línea de comandos se invoca con `--ground smrf`.

##### Axelsson (TIN progresivo)

Parte de una red triangular de semillas, que son el punto más bajo de cada celda grande (mayor que el edificio más grande, 20 m por defecto). Después añade los puntos que están cerca del plano de su triángulo (*distancia de iteración*, 1,4 m) y cuyas líneas a los tres vértices forman con el plano un ángulo pequeño (*ángulo de iteración*, 8°); se rehace la red y se repite hasta que no entra ningún punto. Los puntos a menos de la *tolerancia llana* (10 cm) del plano son suelo sea cual sea el ángulo, porque cerca de un vértice el ángulo sale grande incluso para un punto que está sobre la superficie (Axelsson, 2000). Los puntos que quedan fuera del casco de las semillas no los examina ningún triángulo, y las semillas, interiores a sus celdas, dejan sin cubrir una franja a lo largo del borde de los datos; por eso se añaden como semillas el punto más bajo de cada tramo de media celda en una banda junto al borde y cuatro vértices virtuales en las esquinas.

##### Límites y comprobaciones

Los seis métodos se han probado sobre escenas sintéticas de suelo conocido (llano, ladera de 25°, colinas, ciudad con tejados de 15 × 12 m a 7 m de altura y bosque con copas de 10 a 14 m), con tres comprobaciones que un método no debe fallar. Mover la nube a coordenadas UTM no cambia la clase de ningún punto en ninguno. Barajar el orden de los puntos tampoco, salvo en MCC, que cambia hasta el 0,9 % de los puntos en el bosque, porque su ajuste de splines toma el primer punto como origen. Y en el interior de la nube el suelo conocido se clasifica sin pérdidas, salvo MCC (3 a 7 % en ladera fuerte y bosque), que es un límite del propio método.

En el borde de los datos faltan los vecinos de un lado, y los métodos de Kraus y Pfeifer, PMF y SMRF lo notan en las laderas: en la ladera de 25°, dentro de la franja de 10 m del borde pierden el 17 %, el 11 % y el 7 % del suelo (en el interior, el 0,1 % o menos). CSF y MCC no muestran esa diferencia, y Axelsson solo la muestra en el bosque (1,4 % en la franja frente a 0,02 % en el interior). Por eso se trabaja por teselas con un búfer de 30 m y, en un bloque de hojas, con `--neighbors`: solo el contorno exterior de todo el bloque queda sin vecinos.

Una construcción mayor que lo que el método sabe retirar se toma por suelo: en la escena urbana, Kraus y Pfeifer toma el 9 % de los puntos de los tejados y MCC el 12 %; PMF, SMRF, CSF y Axelsson, ninguno. Los métodos con semillas o ventanas (Axelsson, PMF, SMRF) necesitan que la celda o la ventana máxima supere la construcción más grande.

#### Edificios (clase 6)

Primero se estima el terreno con una apertura morfológica mayor que cualquier edificio, y se buscan los puntos que lo superan en más de la altura mínima (2,5 m por defecto). Entre ellos, un punto es semilla de tejado cuando sus vecinos dentro de un radio (1,5 m) están sobre un plano (planaridad de 0,6 o más y rugosidad de 7 cm o menos) y su eco no atravesó nada: un tejado detiene el pulso, y una copa lo deja pasar, de modo que los primeros ecos de pulsos con varios retornos no cuentan como tejado.

Las celdas de 1 m con al menos tres semillas son el núcleo de un tejado. Los núcleos se unen a través de la cumbrera, que no es plana y parte en dos un tejado a dos aguas, y forman regiones. Una región es edificio si es lo bastante grande (40 m² por defecto, contando los aleros) y si al menos el 90 % de sus lados bajan bruscamente al terreno de alrededor: un tejado acaba en una pared, y una ladera, no. Al edificio se le suman las celdas sólidas de su alrededor, dos celdas hacia fuera, que son los aleros y las paredes.

Los puntos del edificio hasta 1,5 m por encima de su tejado son clase 6; lo que queda más arriba (una copa sobre el tejado) y el resto de lo que supera la altura mínima son vegetación alta (5). Un tejado que el filtro de suelo había tomado por suelo se encuentra igual y se reclasifica; para no confundirlo con una ladera, a esos puntos se les exige además que la región tenga algún lado que baje bruscamente al terreno.

Funciona con edificios de tejado plano o a dos aguas, y con tejados con algo de arbolado encima; los tejados muy irregulares o más pequeños que la superficie mínima quedan como vegetación. Necesita densidad: pide al menos tres semillas por celda de 1 m, y con una nube de 0,7 puntos/m² no encuentra ningún edificio.

Si el sistema de la nube está en pies (por ejemplo, EPSG:2992), los valores por defecto de altura mínima, área mínima, ventana y radio se pasan a pies y pies cuadrados (1 pie = 0,3048 m) y el informe lo dice; sin esa conversión se buscaban edificios de 2,5 pies y salían casi vacíos. Cuando la densidad es de menos de 4 puntos/m², el informe avisa de que los tejados y las fachadas quedan sin puntos y los edificios no son fiables.

#### Vegetación por alturas

Se mide la altura del punto sobre el suelo de su entorno: baja (3) por debajo del primer límite, media (4) hasta el segundo y alta (5) por encima. Es una clasificación geométrica y no botánica, de modo que la vegetación arbustiva alta cuenta como vegetación media o alta.

#### Cables (clase 14) y postes o torres (clase 15)

Un punto es cable si está a más de una altura mínima sobre el suelo (5 m) y tiene vecinos alineados (linealidad = (λ₁ − λ₂)/λ₁ de la matriz de covarianza del entorno, mínimo 0,7), con poca anchura a lo ancho de esa línea y de dirección casi horizontal. Los puntos de un conductor llegan en racimos con huecos entre ellos (las líneas de barrido del vuelo), de modo que el radio del entorno se toma de la densidad de la nube: seis veces la separación de los puntos, entre 0,6 y 3 m (1 m con 45 puntos/m² y unos 2 m con 9). Con 0,25 m entre puntos o más (menos de unos 16 puntos/m²), donde un conductor tiene un punto cada metro o dos y las copas de al lado lo hacen una línea con unos radios y con otros no, un punto cuenta como candidato si parece de un cable con alguno de los radios (una vez, una vez y media y dos veces ese, hasta 4,5 m). Las cadenas de puntos de cable se aceptan si miden al menos 10 m y son rectas (su largo es diez veces su ancho), porque las líneas de barrido hacen que un trozo de copa parezca recto durante uno o dos metros. Los postes y torres son estructuras verticales estrechas (poco anchas para su altura, de al menos 6 m), sin puntos alrededor que las unan a las copas y que arrancan del suelo; además se buscan postes finos (farolas y postes de servicio) como líneas verticales de al menos 3 m. Con pocas pasadas sobre una línea alta, el vuelo solo ve el conductor donde lo cruzan las líneas de barrido: trozos de uno o dos metros con metros sin ningún punto entre ellos, que no llegan a 10 m seguidos. Esos trozos (a más de 10 m sobre el suelo, finos, planos y sin más puntos a su alrededor) se unen cuando tres o más van en fila, a menos de 15 m uno del siguiente y sin girar más de 8° en el del medio, y la fila mide al menos 20 m. Una estructura se mide por su núcleo: la anchura y el recuento de puntos no incluyen lo que le cuelga (los conductores que llegan a una torre, una rama que toca un poste), que solo ensancharía la caja. En una torre de transmisión hay de 30 a 40 puntos por metro de altura con 9 puntos/m² y miles con 100 puntos/m², así que en las estructuras de 15 m o más el límite de puntos es de 40 por metro de altura y crece con la densidad, y las filas de puntos de la celosía, separadas hasta 8 m en vertical, se unen en una sola estructura; los cultivos bajos al pie no cuentan como copa (la copa que descalifica es la que sube a más de un tercio de la altura de la torre). Con más de unos 180 puntos/m² los troncos se ven como líneas verticales, y un poste fino con una copa a su alrededor, que sube hasta su remate, se descarta.

Con la densidad del PNOA suele volver solo la cabeza del apoyo (una cruceta de unos metros, a más de 8 m, sin nada debajo). Una cadena corta, recta y aislada a esa altura se toma por cabeza de apoyo y se clasifica como 15 (la longitud máxima es ajustable, y 0 la desactiva). El método se ha contrastado con tres apoyos marcados sobre ortofoto en una hoja PNOA: en uno volvió la cabeza y se clasifica, y en los otros dos no volvió ni un solo punto, de manera que no hay nada que clasificar. Es útil para limpiar el CHM de líneas eléctricas, que de otro modo salen como árboles estrechos.

**Trozos finos de conductor y torres junto a los cables.** Un vuelo denso ve un conductor como muchos trozos rectos y finísimos (de 8 a 60 puntos y de 2 a 14 m, con una dispersión a lo ancho de uno o dos centímetros), cada uno suelto en el aire. Los puntos a más de 5 m del suelo se agrupan en vóxeles de 0,5 m (`--wire-piece-voxel`), y un grupo es cable si es una línea muy delgada (desviación típica a través de su dirección de hasta 0,12 m, `--wire-piece-max-width`), de al menos 1,2 m y 6 puntos (`--wire-piece-min-length` y `--wire-piece-min-points`), casi horizontal y sin apenas nada alrededor: a menos de 1 m (`--wire-piece-isolation`) no tiene más que 12 vóxeles de otros grupos (`--wire-piece-max-others`). Un trozo de rama dentro de una copa tiene copa a su lado y no pasa. Cuando en la tesela hay cables, las torres se buscan a su lado: grupos de puntos a más de 3 m del suelo, compactos (de 1 a 8 m de ancho en su núcleo, `--pole-max-width`), altos (al menos 4 m y el doble que su anchura) y con un cable a menos de 10 m (`--pole-wire-reach`); su base, bajo esos 3 m, se une a la torre. Con cables a la vista, los postes de los demás pasos (estructuras sueltas, cabezas de apoyo y postes finos) también deben tener un cable cerca, y `--pole-wire-reach 0` desactiva el uso de los cables como contexto. El suelo para medir alturas es la mediana de los puntos de suelo de cada celda y no su media, de modo que unos pocos puntos de cable que el filtro de suelo tomó por suelo no lo suben, y la densidad de la tesela se mide sobre el área que cubren los puntos y no sobre la caja de la nube. Todos los parámetros de cables y postes se ajustan con las opciones `--wire-…` y `--pole-…` de `hipso classify` (están en `docs/CLI.md`) y se guardan en las recetas.

**Contraste con una referencia.** La nube de un vuelo de dron de unos 130 puntos/m² sobre una línea con tres apoyos y sus conductores, con los cables (5 344 puntos) y las torres (4 172) marcados a mano, dio, con la receta de ejemplo para una línea eléctrica y la clase 2 de SMRF:

| | Precisión | Exhaustividad | IoU |
|---|---|---|---|
| Cables (14) | 94 % | 55 % | 0,53 |
| Torres (15) | 57 % | 94 % | 0,55 |

Los cables que faltan son sobre todo trozos pegados a la torre o a las copas, que no están sueltos en el aire. En nueve hojas del PNOA (NPC02, 14 puntos/m²) con cables y torres clasificados por el proveedor, y con su suelo, el acuerdo con esa clase 14 fue del 57 % de precisión y el 54 % de exhaustividad, y con la clase 15, del 37 % y el 76 % (de una hoja a otra, de 0 a 99,9 % en los cables). Esa referencia no es una verdad: en una hoja, 2 789 de los 3 031 puntos de cable «de más» son del solape entre pasadas que el proveedor deja en la clase 12, y el 71 % está a menos de 2 m de un cable suyo, de modo que es el mismo conductor visto en otra pasada. El resultado conviene revisarlo a ojo sobre cada línea.

#### Carreteras (clase 11)

Es suelo liso, llano y oscuro para el láser: el asfalto devuelve menos intensidad que la tierra, y una calzada es un plano. Un punto de suelo es carretera si su intensidad no pasa de un máximo, que por defecto es el 60 % de la intensidad mediana del suelo de la tesela (así vale con cualquier escala: 16 bits o de 0 a 255) y que también puede darse como valor absoluto, su entorno de 1,5 m tiene una rugosidad pequeña (hasta 3 cm, la desviación de los puntos respecto del plano local) y una pendiente local de hasta 5°. Se activa con *Carreteras* en la ventana de clasificación (apartado *Carreteras y agua*) o con `--roads`.

Solo mira la forma y la intensidad del suelo: no sabe si los puntos forman una red, de modo que también marca como carretera cualquier otro suelo liso y oscuro (campos llanos y aparcamientos). El límite relativo se ajusta al sensor y al vuelo, pero en una tesela sin calzadas marca como carretera el suelo liso más oscuro que ese 60 %; con la intensidad de 0 a 255 de un dron, el límite absoluto de 10 000 que se usaba antes marcaba el 27 % de una ventana de cultivos como carretera, y el relativo, el 1,1 %. No se ha medido con una referencia hecha a mano; solo se ha comparado con la clase 11 de hojas NPC03, donde coincide en algo más de la mitad de los puntos (precisión del 56 % y exhaustividad del 53 %), y esa clase la hace el propio proveedor.

#### Agua (clase 9)

El agua es una lámina llana que devuelve casi nada al láser. Se toman los puntos de suelo de un solo retorno y de intensidad baja (por defecto hasta el 37,5 % de la intensidad mediana del suelo de la tesela; también puede darse un valor absoluto) cuyo entorno es llano (pendiente local de hasta 3°), se unen las celdas de 2 m que los contienen en regiones, y una región es agua si ocupa al menos 30 m² y la desviación típica de las cotas de sus puntos no pasa de 20 cm. Se activa con *Agua* en la ventana de clasificación (apartado *Carreteras y agua*) o con `--water`.

Es una herramienta sin validar y de partida. Contra la clase 9 de las hojas NPC03, que son charcas pequeñas y con pocos puntos, coincide muy poco (precisión del 5 % y exhaustividad del 28 %): encuentra algo de agua, pero marca también como agua otro suelo llano y oscuro, y por eso no está en la receta de ejemplo. Conviene revisar el resultado antes de usarlo, y probar con el máximo de intensidad y la superficie mínima del lago que se quiere recoger.

#### Pruebas de filtrado

##### Filtrado de suelo con datos de la ISPRS

Se han repetido los seis métodos con las 15 muestras de la prueba de filtrado del grupo de trabajo III/3 de la ISPRS (Sithole y Vosselman, 2004), que tienen referencia manual del suelo: ocho sitios urbanos y de bosque con 0,2 a 0,7 puntos/m², con pendientes fuertes y discontinuidades, un caso mucho más duro que el PNOA actual, por ejemplo. Con los parámetros por defecto, promedio de las 15 muestras (el error total es 100 menos la exactitud global):

| Método | Error total | Suelo perdido (tipo I) | No suelo tomado por suelo (tipo II) | Kappa |
|---|---|---|---|---|
| SMRF | 5,3 % | 5,1 % | 8,3 % | 0,82 |
| PMF | 5,8 % | 4,0 % | 12,0 % | 0,81 |
| Kraus y Pfeifer | 11,2 % | 11,0 % | 10,0 % | 0,69 |
| MCC | 14,8 % | 21,4 % | 4,4 % | 0,63 |
| Axelsson | 14,8 % | 19,4 % | 6,2 % | 0,63 |
| CSF | 15,8 % | 17,2 % | 7,2 % | 0,62 |

Los dos morfológicos (SMRF y PMF) se ajustan bien incluso con tan pocos puntos. Los demás dejan sin clasificar mucho suelo en las laderas empinadas, porque sus parámetros por defecto están pensados para nubes densas y de poco ruido: Axelsson, por ejemplo, tolera 10 cm de ruido del sensor, y con 50 cm la exactitud de sus resultados sube del 85 al 89 %. Ajustar las escalas a la separación de los puntos con una sola regla (celdas iguales a la separación, de 1,5 o 2,5 m, y rigidez 2 en CSF) no mejoró ninguno de los seis, y con 2,5 m empeoraron todos. Quitar antes el ruido bajo con ELM mejora poco (hasta 1,4 puntos de exactitud, en Axelsson y CSF). Las muestras son de 2001 y pequeñas (7 000 a 52 000 puntos), por lo que el resultado dice poco sobre el comportamiento en una hoja entera y mucho sobre la robustez ante el relieve.

La elección depende más del terreno que del método. Con relieve fuerte o zona urbana y pocos puntos, SMRF o PMF (ISPRS); en bosque denso con pocos puntos de suelo, Kraus y Pfeifer o MCC, donde los morfológicos pueden tomar vegetación baja por suelo.

##### Filtrado de suelo con OpenGF

OpenGF (Qin et al., 2023) es un conjunto de nubes ALS abiertas de varios países con el suelo etiquetado con detalle. Se han usado dos de sus tres hojas de prueba (T1 y T3), de 5 a 8,5 puntos/m², la densidad del PNOA, en una ventana de 1 000 × 1 000 m en el centro de cada una (7,6 y 6,8 millones de puntos; el suelo de la referencia es el 35 % y el 29 %). Con los parámetros por defecto, sin búfer ni limpieza previa del ruido, promedio de las dos hojas:

| Método | Exactitud | Suelo perdido (tipo I) | No suelo tomado por suelo (tipo II) | Kappa | Error del MDT (RMSE) | Tiempo por ventana |
|---|---|---|---|---|---|---|
| PMF | 96,8 % | 1,7 % | 3,9 % | 0,93 | 0,59 m | 0,8 s |
| MCC | 96,3 % | 9,6 % | 1,1 % | 0,91 | 0,52 m | de 21 a 26 s |
| Kraus y Pfeifer | 96,2 % | 8,4 % | 1,8 % | 0,91 | 0,71 m | 0,3 s |
| SMRF | 94,7 % | 1,1 % | 7,2 % | 0,88 | 1,58 m | 0,2 s |
| Axelsson | 92,9 % | 7,5 % | 7,1 % | 0,84 | 2,63 m | de 18 a 25 s |
| CSF | 92,3 % | 0,7 % | 10,9 % | 0,83 | 1,74 m | de 22 a 30 s |

Con esta densidad PMF, MCC y Kraus y Pfeifer se parecen mucho a la referencia (más del 96 %). SMRF y CSF pierden muy poco suelo, pero toman por suelo vegetación y estructuras bajas (el 7 % y el 11 % del no suelo), y por eso el MDT sale 1 o 2 m más alto en la hoja con más relieve (T3). Axelsson queda por detrás, a un coste de decenas de segundos. Es solo una referencia de dos hojas: la referencia es una clasificación hecha con detalle, no una medida de campo, y la tercera hoja de prueba (T2) no se ha usado: es una zona urbana con una plataforma plana de unos 200 × 200 m a 13 m sobre el suelo, que la referencia no da por suelo y que ningún filtro con una ventana de hasta 80 m distingue del terreno (la precisión del suelo no pasa del 76 % ni quitando antes el ruido bajo). La prueba se repite con `cargo run --release -p hipso-core --example ground_bench -- hoja.laz --size 1000`.

##### Filtrado de edificios, cables y postes con DALES

DALES (Varney et al., 2020) es un conjunto de nubes ALS urbanas y rurales etiquetadas a mano por técnicos, y su versión 2, con las etiquetas revisadas, está publicada con licencia MIT. Se han usado seis de sus hojas de prueba de 500 × 500 m (de la 5080_54470 a la 5175_54395), con unos 45 puntos/m², y la misma nube reducida a una de cada cinco puntos (unos 9 puntos/m², la densidad del PNOA). Los puntos se clasifican sin tener en cuenta la clase que traen (ruido de puntos aislados, suelo SMRF, edificios, cables y postes con sus valores por defecto) y se compara punto a punto, en el interior de 400 × 400 m de cada hoja, con las clases 12 a 14 de la referencia (los tres tipos de edificio), con el suelo (clase 0) y con los cables y los postes. Las clases de vehículos y las vallas de la referencia se cuentan como «otros».

| Clase | 45 puntos/m², precisión / exhaustividad | 9 puntos/m², precisión / exhaustividad |
|---|---|---|
| Edificios | 95 % / 91 % | 96 % / 87 % |
| Suelo | 96 % / 100 % | 95 % / 100 % |
| Cables | 66 % / 41 % | 56 % / 33 % |
| Postes | 68 % / 27 % | 48 % / 33 % |

Los edificios se encuentran bien con las dos densidades (la exhaustividad baja cuatro puntos al reducir los puntos). El suelo no deja casi nada sin marcar, pero toma por suelo parte del resto (un 4 o 5 % de los puntos marcados no lo son). Los cables se encuentran mal y los postes, regular. Con 45 puntos/m² se recoge el 41 % de los puntos de cable con un 66 % de precisión, y con 9 puntos/m² el 33 % con un 56 % (con el radio de entorno fijado en 3 m en lugar de ajustarse a varias escalas se llegó al 63 % con un 85 %, pero en las hojas del PNOA ese radio fijo da peor resultado, de modo que se prefirió la búsqueda a varias escalas). Los postes de DALES (farolas, postes de servicio y algunas torres, entre árboles y edificios) se recogen en algo más de una cuarta parte de sus puntos, con una precisión del 68 % con 45 puntos/m² y del 48 % con 9. Sobre las hojas NPC03 con cables (dos hojas completas), el paso de cables da una precisión del 86 % y una exhaustividad del 60 %, en las que el proveedor ya los clasifica (con el radio de una sola escala era del 71 % y el 29 %). Esos pasos no deben darse por buenos sin revisarlos: sirven para proponer una clasificación que se corrige a mano. La prueba se repite con `cargo run --release -p hipso-core --example pnoa_bench -- --dales --recipe receta.txt hoja.laz`, con `--thin 5` para reducir los puntos.

Cables y postes se probaron además en dos líneas eléctricas reales sin etiquetas a mano. En una finca en Cádiz (un dron con 99 puntos/m²), clasificado con otro programa, la torre y los cables de una línea de alta tensión estaban marcados como edificio: de los 4 013 puntos de la primera torre, 3 952 salen como poste, y la segunda torre (814 puntos, entre cultivos bajos) sale como poste entera. Los cables salen con el 86 % de los puntos que el otro programa había marcado como edificio sobre la traza de la línea, y todos los puntos de cable quedan a menos de 1,3 m de ella; esa referencia no es una verdad limpia, porque es la clasificación errónea de un programa. En otro ejemplo, una línea eléctrica con 290 puntos/m² en cuatro pasadas, salen de cinco a seis conductores con su catenaria y un poste en cada apoyo, comprobado a ojo en la vista de perfil, y con 471 puntos/m² (una vía con catenaria, 42,9 millones de puntos) salen 384 337 puntos de cable y 105 estructuras de poste, de entre 290 y 4 300 puntos, con una altura mediana de 5,9 m y una separación mediana de 12 m entre vecinas, que encaja con los mástiles de una catenaria; sin etiquetas a mano no se sabe cuántos son falsos ni cuántos faltan, y con esa densidad los postes de mayor tamaño hay que revisarlos. Con las hojas del PNOA de la zona de la finca de Cádiz (NPC02, 12 puntos/m², de las que se tienen los nueve apeos de la línea) la receta de ejemplo con el paso de postes marca torre en ocho de los nueve apeos con 150 a 1 480 puntos (el centro de los puntos queda de 1,4 a 4,3 m del apeo; en el noveno solo hay 7 puntos); fuera de los apeos marca otras estructuras de 20 puntos o más, de las que no se sabe cuántas son torres de otras líneas. El proveedor marca los nueve apeos, con unos 130 a 440 puntos cada uno. Los cables suman 5 177 puntos frente a 8 228 del proveedor. El corredor sobre la clasificación de HIPSO reconoce cinco de los nueve apeos y marca dos postes más, y sobre la del proveedor reconoce ocho: un poste solo cuenta si hay un conductor a menos de 8 m, y los cables de la clasificación de HIPSO no llegan a todos los apoyos.

#### Reglas

Una regla cambia la clase de los puntos que cumplen unas condiciones: «a los puntos que cumplan esto, ponles la clase X». Se aplican después de todos los pasos automáticos (ruido, suelo, edificios, vegetación, cables y postes), así que sirven para retocar su resultado o para clasificar lo que esos pasos no tocan. Una regla no sustituye al suelo ni a los edificios: los completa.

##### Cómo funciona una regla

- Una regla actúa solo sobre los puntos que cumplen todas las condiciones que se han marcado. Una condición sin marcar no se mira.
- Cada regla tiene una clase de destino, que es obligatoria. Las clases de partida son opcionales: si no se indica ninguna, la regla mira todas menos el ruido (7 y 18).
- Las reglas se aplican en el orden en que están. Una regla ve lo que hizo la anterior, de modo que el orden importa.
- Si una regla quita la clase 2 a un punto, ese punto deja de ser suelo también para el MDT.

##### Condiciones de una regla

| Condición | Qué mira | Para qué sirve |
|---|---|---|
| Clases de partida | La clase que tiene ahora el punto | Retocar solo una clase (por ejemplo, solo los puntos sin clasificar) |
| Eco | Si el punto es único, primero, intermedio o último de su pulso | Los primeros ecos de pulsos con varios retornos son copa y bordes; los últimos llegaron al suelo |
| Ángulo de barrido | El ángulo del pulso, en valor absoluto | Los puntos con ángulo grande son menos exactos |
| Altura sobre el suelo | La distancia vertical al suelo, medida sobre la media de los puntos de suelo en celdas de 1 m | Hacer estratos de vegetación; un punto sin suelo conocido a su alrededor no cumple esta condición |
| Intensidad | La intensidad del retorno | Separar materiales o superficies por su reflectancia |
| Forma del entorno | Cómo se reparten los puntos vecinos dentro de un radio (1 m por defecto): pendiente, planaridad, linealidad, esfericidad, rugosidad y número de puntos | Separar tejados y paredes (superficies planas), cables (líneas) y copas (volúmenes) |

La forma del entorno se calcula con los valores propios de la covarianza de los vecinos (Demantké et al., 2011; Weinmann et al., 2015). La pendiente es el ángulo del plano local respecto de la horizontal (0° es llano y 90° una pared). La planaridad, la linealidad y la esfericidad van de 0 a 1: valen cerca de 1 en una superficie lisa, en una línea y en un volumen, respectivamente. La rugosidad es la desviación típica de la distancia al plano local, en metros.

##### Ejemplo: estratos de vegetación por altura

Tres reglas, en este orden, reparten en tres clases los puntos aún sin clasificar:

| Regla | Clases de partida | Altura sobre el suelo | Clase de destino |
|---|---|---|---|
| 1 | 1 | hasta 0,5 m | 3 (vegetación baja) |
| 2 | 1 | de 0,5 a 2 m | 4 (vegetación media) |
| 3 | 1 | desde 2 m | 5 (vegetación alta) |

El resultado es exactamente el del paso de vegetación por alturas. Otros usos habituales: pasar a una clase aparte (la 12, por ejemplo) los puntos de ángulo mayor de 25°, que conviene dejar fuera del suelo y de las superficies; separar estructuras por su forma, como las superficies planas y empinadas a más de 2 m del suelo (pendiente de 60° o más y planaridad de 0,7 o más); y distinguir el ruido alto del bajo, como hace el ASPRS (7 es ruido bajo y 18 ruido alto): `--rule "from=7;height=5..;to=18"` pasa a 18 el ruido que está a más de 5 m sobre el suelo. Con reglas también se pueden intentar clases como agua, carreteras o puentes (por ejemplo, suelo plano y de baja intensidad para el agua), pero no se han contrastado con una clasificación de referencia y no hay un ajuste recomendado.

##### Dónde se definen las reglas

- **En la ventana de clasificación**, la pestaña *Reglas* tiene una fila por regla. Se marca la casilla de la regla; se eligen las clases de partida, el eco y las condiciones que se quieran (cada una con su casilla y su intervalo), y la clase de destino. *Añadir regla* y *Quitar la última* cambian el número de reglas.
- **En la línea de comandos**, cada regla es un `--rule` con partes separadas por `;`: `to=` (clase de destino), `from=1,2` (o `from=~7`), `returns=SFIL` o números del 1 al 9, `angle=25..90`, `height=0.5..2`, `intensity=0..100`, `slope=60..`, `planarity=0.8..`, `linearity`, `sphericity`, `roughness`, `neighbours` y `radius=1`. Un intervalo `a..b` incluye los dos extremos, `a..` es «a o más» y `..b` es «hasta b». Por ejemplo: `--rule "from=1;height=0.5..2;to=4"`.

Las características de forma se calculan solo para los puntos que pasan las demás condiciones de la regla, y no cuestan nada si ninguna regla las pide. En una hoja PNOA de 8 millones de puntos, las reglas por altura añaden 0,04 s (el 3 %) y una regla de forma sobre los puntos a más de 2 m del suelo, 0,7 s.

#### Recetas

La ventana de clasificación ya funciona como una receta: se marcan los pasos que se quieren (solape, ruido, suelo, edificios, vegetación, cables y postes, carreteras y agua, reglas) con sus parámetros, y se ejecutan uno detrás de otro, siempre en ese orden. Una receta es esa misma configuración escrita en un archivo de texto, para guardarla y aplicarla otra vez, a otra hoja o a un bloque entero, con el mismo criterio, y para dejar escrito cómo se clasificó.

##### Guardar y cargar una receta

En lo alto de la ventana de clasificación hay dos botones:

- *Guardar receta…* escribe en un archivo de texto la clasificación que hay marcada en la ventana.
- *Cargar receta…* pone en la ventana la clasificación de un archivo de receta, sustituyendo lo que hubiera marcado. Si el archivo trae opciones que la clasificación no usa (por ejemplo, `--results-dir`), la ventana las ignora y lo dice.

Debajo de los botones se lee lo que ha pasado. Solo se guardan los parámetros que tienen opción en la línea de comandos; si se ha cambiado uno avanzado que no la tiene (las alturas de los estratos de vegetación, por ejemplo), la ventana avisa de que se guardará con su valor por defecto.

##### Receta de ejemplo: clasificar como el PNOA

El PNOA entrega sus hojas LiDAR con la clase de cada punto, y su producto más fino es el NPC03. Esta receta recibe una nube sin clasificar y devuelve una clasificación similar a la de ese producto. Está en `docs/recetas/clasificacion_pnoa.txt`, se carga con *Cargar receta…* en la ventana de clasificación, o se aplica con `hipso classify hoja.laz --recipe clasificacion_pnoa.txt`:

```
# Clasificación similar a la del PNOA producto NPC03, el más fino
# (hojas NPC03 del PNOA): solape entre pasadas, ruido, suelo, edificios, cables, carreteras
# y estratos de vegetación por altura sobre el suelo
--overlap
--overlap-cell 5
--noise isolated
--ground smrf
--smrf-threshold 0.2
--smrf-scalar 0.5
--buildings
--building-area 25
--building-offset 2
--wires
# carreteras: suelo liso, llano y de intensidad baja (asfalto)
--roads
# lo que queda al ras del suelo es suelo
--rule "from=1;height=..0.12;to=2"
# estratos: baja de 0,12 a 0,5 m, media de 0,5 a 3 m, alta desde 3 m
--rule "from=1,5;height=0.12..0.5;to=3"
--rule "from=1,3,5;height=0.5..3;to=4"
--rule "from=1,3,4;height=3..;to=5"
```

Qué busca. Reproduce el aspecto de la clasificación del NPC03: solape entre pasadas como clase 12, suelo generoso (SMRF con umbral 0,2 m y escala 0,5), edificios con un margen de 2 m sobre el suelo, cables, vegetación en tres estratos por altura (baja hasta 0,5 m, media hasta 3 m y alta desde 3 m) y carreteras como suelo liso, llano y de intensidad baja (el asfalto devuelve menos intensidad que la tierra; el límite de intensidad es relativo al suelo de cada tesela, y puede darse un valor absoluto).

Qué no es. Los parámetros se eligieron para que el resultado sea similar al de las hojas NPC03, pero esa clasificación es la del proveedor y no una verdad del terreno, de modo que la receta no garantiza un acierto medido. No clasifica torres de transmisión (el paso de postes existe, pero la receta no lo activa), tableros de puente ni agua, ni el ruido bajo; las carreteras salen como suelo liso sin saber si forman una red, y se mezclan con campos llanos oscuros y aparcamientos. La receta se probó también con otros vuelos (una tira de cuatro pasadas con 290 puntos/m² y un dron con intensidad de 0 a 255): el solape aparta el 1,3 % de los puntos de la tira y las carreteras el 1,1 % de la ventana de cultivos, porque el solape ignora las celdas con más de dos pasadas y el límite de intensidad de las carreteras es relativo al suelo de la tesela. Para medir cuánto acierta un método de suelo con una referencia más fiable, véanse las pruebas de la ISPRS y de OpenGF.

##### Receta de ejemplo: una línea eléctrica en un vuelo denso

Para un vuelo de dron o de avión a baja altura sobre una línea eléctrica (de 100 a 500 puntos/m²), `docs/recetas/clasificacion_lineas_electricas.txt` activa el ruido, el suelo SMRF, los edificios, los cables, los postes y torres y los estratos de vegetación. No lleva solape ni carreteras, que en esos vuelos no hacen falta.

```
# Clasificación de una línea eléctrica en un vuelo denso (dron o avión a baja altura, de 100 a 500 puntos/m²):
# ruido, suelo, edificios, cables, postes y torres, y estratos de vegetación por altura sobre el suelo
--noise isolated
--ground smrf
--smrf-threshold 0.2
--smrf-scalar 0.5
--buildings
--building-area 25
--building-offset 2
--wires
--poles
# lo que queda al ras del suelo es suelo
--rule "from=1;height=..0.12;to=2"
# estratos: baja de 0,12 a 0,5 m, media de 0,5 a 3 m, alta desde 3 m
--rule "from=1,5;height=0.12..0.5;to=3"
--rule "from=1,3,5;height=0.5..3;to=4"
--rule "from=1,3,4;height=3..;to=5"
```

Se probó en un vuelo de dron de unos 100 puntos/m² y en tiras de 290 y 471 puntos/m² (resultados en *Cables y postes*), sin etiquetas hechas a mano. El suelo SMRF y los márgenes son los de la receta del PNOA, y no se han ajustado a estos vuelos. Después, *Corredores eléctricos* mide la vegetación que amenaza la línea sobre la nube clasificada con esta receta.

##### Reglas y recetas no son lo mismo

Una regla es un solo cambio de clase («los puntos de la clase 1 a más de 2 m del suelo pasan a la 5»). Una receta es una clasificación entera guardada en un archivo, y puede contener reglas, además del método de suelo y de los demás pasos.

##### Cómo es una receta

Cada línea del archivo lleva una o más opciones de `hipso classify`, las mismas que se escribirían a mano. Las líneas vacías y las que empiezan por `#` (comentarios) se ignoran, y un valor con espacios va entre comillas dobles. El archivo se puede escribir a mano o guardar desde la ventana:

```
# bosque: suelo con SMRF y estratos por altura
--ground smrf
--rule "from=1;height=..0.5;to=3"
--rule "from=1;height=0.5..2;to=4"
--rule "from=1;height=2;to=5"
```

Lo que el archivo no diga toma el valor por defecto de la línea de comandos (por ejemplo, el suelo es Kraus y Pfeifer si no hay `--ground`).

##### Aplicar una receta desde la línea de comandos

Se pasa con `--recipe`:

```
hipso classify hoja1.laz --recipe bosque.txt
hipso classify hoja2.laz --recipe bosque.txt
```

Las opciones del archivo ocupan el lugar de `--recipe`, de modo que dar la receta equivale a escribir esas opciones en la línea de comandos. Por eso una opción del archivo no se puede repetir fuera de él (salvo `--rule`, que se puede repetir), y con varias hojas o con `--neighbors` el resultado es el mismo que si se hubieran dado las opciones a mano.

#### Teselas y rendimiento

Se ajustan el tamaño de tesela, el búfer (la franja alrededor de cada tesela, que permite decidir en los bordes con los vecinos a la vista) y los hilos.

### 7.3 Calidad

Las herramientas de este grupo no producen un modelo, sino un juicio sobre los datos: cuánto cambia una nube respecto de otra, cuánto se separan las pasadas, qué densidad se alcanza y qué error tiene un MDT. Se usan antes de modelar, porque un defecto del vuelo se hereda en todo lo que se calcula después.

#### Comparar nubes

Escribe los puntos de la nube cargada que están a más de una distancia de todos los de otra nube de referencia, y da la distancia media, el RMS y la compleción. Los puntos de cambio aislados se descartan. Sirve para detectar cortas, cambios de obra o crecimiento entre dos vuelos. Al ser una comparación punto a punto, con densidades muy distintas aparecen falsos cambios, y por ese motivo conviene adelgazar antes a la misma densidad.

#### Ajustar nubes

Mueve una nube para que encaje con la de referencia mediante el punto más cercano iterativo (ICP; Besl y McKay, 1992), solo desplazando o desplazando y girando, y muestra el desplazamiento y el giro. Resuelve vuelos del mismo sitio con un desfase sistemático. Necesita que ambas nubes se solapen y que tengan estructuras fijas (edificios, terreno), y sobre un bosque que ha cambiado puede ajustar mal. Dos opciones mejoran esos casos. *Punto a plano* (`--plane`) minimiza la distancia al plano tangente del punto de referencia (Chen y Medioni, 1992) en lugar de la distancia al punto: converge en muchas menos iteraciones sobre superficies (terreno, tejados) y no se queda enganchada a la malla de la nube de referencia, aunque en una superficie completamente plana deja sin fijar el deslizamiento a lo largo de ella. *Pares que se usan* (`--trim`, en %) se queda con los pares más cercanos y deja fuera los demás (Chetverikov et al., 2002), de modo que un tramo cambiado (un desprendimiento, una corta, un edificio nuevo) no arrastra el ajuste; con el 100 % se usan todos.

Con *puntos de control* (`--pairs`) el movimiento se calcula antes con unos pares de puntos medidos, por ejemplo las dianas de un escáner terrestre o de un vuelo con dron y su posición verdadera. El método es el de mínimos cuadrados de Umeyama (1991): da el giro, el desplazamiento y, si se pide con `--scale`, un factor de escala único que minimizan el error cuadrático de los pares, y nunca da una reflexión, aunque los puntos la pidieran. Valen tres puntos o más, también todos en un plano, pero no alineados. Se informa del error cuadrático medio y del par que peor queda, porque una diana mal anotada es el fallo habitual. Sin nube de referencia, el resultado es ese movimiento; con ella, el ajuste del punto más cercano parte de él, lo que permite juntar nubes que empiezan a decenas de metros, más lejos de lo que alcanzan los límites horizontal y vertical. El archivo escrito guarda sus coordenadas con el desplazamiento de origen movido, así que una nube local llevada a coordenadas UTM cabe sin perder precisión.

#### Entre pasadas

Produce un ráster con la diferencia de altura entre pasadas de vuelo (ID de fuente) y el porcentaje de celdas por encima de 8 y 16 cm. Es un control de calidad del vuelo que debe hacerse antes de modelar, puesto que las pasadas desajustadas generan escalones en el MDT y en el CHM.

Cuando el ID de fuente no distingue las pasadas (todos los puntos llevan el mismo valor), la casilla *Las pasadas salen de los huecos en el tiempo GPS, mayores de* (`--gps-gap` en la línea de comandos) las encuentra por los silencios del tiempo GPS, con el método de *Líneas de vuelo*. La casilla *Cada nube cargada es una pasada* (`--by-cloud`) toma cada archivo como una pasada.

#### Líneas de vuelo

Encuentra las líneas de vuelo de una nube aérea a partir de los huecos del tiempo GPS. El avión vuela una línea, gira durante decenas de segundos sin registrar y vuela la siguiente, de modo que, al ordenar los tiempos de todos los puntos y cortar donde el hueco supera un límite (30 s por defecto), queda un tramo de tiempo por cada línea. Con varias nubes, el tiempo cuenta para todas juntas.

La herramienta sirve cuando el ID de fuente no separa las pasadas, y también para comprobar cuántas hay. Se ajustan el hueco que separa dos líneas y los puntos mínimos de una línea (1 000 por defecto): un tramo con menos puntos no es una línea, y el informe dice cuántos puntos han quedado fuera por ese motivo. En la línea de comandos, `--min-duration` añade una duración mínima.

La nube necesita tiempo GPS (formatos de punto 1 y 3 en adelante), y los puntos con tiempo 0 no pertenecen a ninguna línea. Si el tiempo es el de la semana (no ajustado) y el vuelo cruza el domingo a medianoche, el tiempo salta hacia atrás. El informe lo avisa y no lo corrige, de modo que las líneas posteriores pueden salir mal cortadas.

El resultado es una tabla CSV (`…_lineas_de_vuelo.csv`) con, por línea, `Linea`, `T_inicio`, `T_fin`, `Duracion_s`, `Puntos`, la caja (`X_min`, `Y_min`, `X_max`, `Y_max`) y `Angulo_medio` de barrido, y una capa de polígonos con el contorno de cada línea (`…_lineas_de_vuelo.gpkg`, con los campos `linea`, `t_inicio`, `t_fin`, `duracion`, `puntos` y `angulo`). Si se pide, se escriben además copias de las nubes (`…_lineas.laz`) con el número de línea en el ID de fuente (hasta 65 535) o en el dato de usuario (hasta 255).

La nube se lee dos veces, una para encontrar los tramos y otra para saber a cuál pertenece cada punto, y la memoria sigue al tiempo registrado (un número por décima de segundo) y no al número de puntos. En la línea de comandos: `hipso flightlines nube.laz --gap 30 --assign source-id`.

En resumen, el tiempo GPS basta para recuperar las pasadas cuando el ID de fuente no las distingue.

#### Densidad de Voronoi

Mide la densidad de una nube para controlar su calidad sin depender de por dónde caiga el borde de la celda. La celda de Voronoi de un punto es la zona que está más cerca de él que de ningún otro, y la densidad de una celda del ráster no es el número de puntos dividido entre su área, sino `n / Σ área` de las celdas de Voronoi de sus `n` puntos. Mover la rejilla no cambia, por tanto, el resultado.

Las celdas de Voronoi mayores que un límite (100 m² por defecto) son huecos de datos (agua, un tejado sin retorno) y no cuentan para la densidad. Su área se da aparte.

Se ajustan la celda del ráster (5 m por defecto), el umbral en puntos/m² (8), el hueco de datos, los retornos (por defecto F, los primeros y únicos, que son los pulsos) y las clases (vacío: todas menos el ruido y los puntos retenidos). Se guardan el ráster de densidad (`…_vdensidad.tif`), el de cumple / no cumple (`…_vdensidad_cumple.tif`, con 1 donde se alcanza el umbral) y una tabla CSV con `Celdas`, `Puntos`, `Media`, `Mediana`, `P5`, `P95`, `Pct_cumple`, `Umbral` y `Area_sin_datos_m2`.

La nube se corta en teselas de 250 m con un margen de 20 m, para que las celdas de los puntos del borde de una tesela salgan bien, y la memoria sigue a la tesela y a los rásteres, no a la nube. En la línea de comandos: `hipso voronoi-density nube.laz --cell 5 --threshold 8`.

El porcentaje de celdas que cumple dice, con un solo número, qué parte de la nube alcanza la densidad exigida, y el ráster de cumple / no cumple enseña dónde falla.

#### Unir nubes

*LiDAR → Calidad → Unir nubes* junta dos o más nubes en una nueva (`…_unida`). Sirve, por ejemplo, para juntar hojas contiguas o los trozos que se han sacado de una nube con *Exportar puntos…* y se han editado por separado. Las nubes pueden tener otra escala, otro desplazamiento u otro sistema de coordenadas (el de la primera manda y las demás se convierten, con aviso de los puntos que no caben); deben tener el mismo formato de punto, y si no lo tienen, se pide unirlas por separado. Las nubes que se unen son las que da *Aplicar a* (todas las abiertas, un grupo o una selección de ellas, sin casillas aparte). Se necesitan al menos dos nubes: con una sola, el botón *Ejecutar* queda desactivado y la orden `hipso merge-clouds` da un error. Ni *Unir nubes* ni la orden `hipso filter` recortan los puntos a la caja que declara la cabecera: se conservan todos, aunque la cabecera esté mal escrita. Al leer una nube cuyos puntos salen de su caja, o que trae datos después del último punto declarado, el programa avisa una vez por archivo.

Al unir trozos que se solapan pueden quedar puntos duplicados (mismas x, y, z, y los atributos que se marquen). La herramienta ofrece tres opciones: *Mantenerlos* (no se buscan), *Marcarlos como retenidos* (el bit *withheld* del punto, que el resto de herramientas ignoran; queda sin marcar un punto de cada grupo y no se pierde ninguno) o *Eliminarlos* (queda un punto de cada grupo). Igual que en *Quitar duplicados* (apartado 7.1), solo se detectan coincidencias exactas. La orden es `hipso merge-clouds`.

#### Validar MDT

Comprueba qué tan bien reproduce un MDT la altura del suelo, con puntos de control que no se han usado para hacerlo: los puntos de suelo de otra nube, un levantamiento con GNSS o una tabla de cotas. El error de cada punto es `MDT − referencia`, y el MDT se lee bajo cada punto con interpolación bilineal (o la celda que lo contiene).

Se dan el sesgo (el error medio, que dice si el modelo queda por encima o por debajo), el error absoluto medio (MAE), el error cuadrático medio (RMSE) y la desviación típica. Los errores de un modelo de elevaciones rara vez son normales, porque unos pocos puntos (vegetación en la clase del suelo, un punto de control mal puesto) arrastran la media y el RMSE. Por eso se dan también la mediana, la desviación absoluta mediana normalizada, NMAD = 1,4826 · mediana(|e − mediana(e)|), y el percentil 95 del error absoluto, LE95, que son los estadísticos robustos que proponen Höhle y Höhle (2009). El R² es el cuadrado de la correlación entre la referencia y el MDT, y con un terreno casi plano no dice nada: lo que informa es el error.

Si el RMSE es mucho mayor que el NMAD, hay puntos que no siguen la distribución del resto, y la tabla de errores punto a punto (o la capa de puntos) dice dónde están. Con *Error máximo* se descartan los mayores de un valor. Si ningún punto cae sobre el MDT, la herramienta se detiene y recuerda que ambos deben compartir sistema de coordenadas.

Se guardan `…_validacion.csv` (X, Y, cota de referencia, cota del MDT y error), `…_validacion_resumen.csv` y, si se pide, la capa de puntos. En la línea de comandos: `hipso dtm-validate mdt.tif suelo.laz`.

Validar el MDT con los propios puntos de suelo con los que se hizo mide solo cuánto se aparta el modelo de esos puntos (el error de interpolación en la celda), no su exactitud: para eso hacen falta puntos independientes.

### 7.4 Superficies

Todas las superficies se escriben como GeoTIFF y se calculan hoja por hoja.

#### Contorno de los rásteres

El MDT, el MDS y el CHM se calculan sobre la caja que envuelve la nube, pero **no se rellenan las zonas donde no hay puntos**: los rásteres siguen el contorno real de la nube, de modo que una nube con forma de L, un vuelo girado o un hueco entre pasadas no se convierte en un rectángulo con valores inventados. Para conseguirlo se anota en una malla gruesa (la de unas 6 celdas, de 3 m como mínimo) dónde cae algún punto, se cierran los huecos pequeños (hasta unos 4 cuadros de esa malla, para que un claro o un lago no rompan el contorno) y lo que queda fuera se deja sin dato. Así los mosaicos de hojas contiguas encajan sin que una hoja pise a la vecina con extrapolaciones.

#### MDT

Se calcula a partir de los puntos de suelo (la clase 2 de la nube, o el método que se elija al clasificar) y hay tres formas de dar valor a cada celda, con la triangulación por defecto.

La triangulación (TIN) es la opción de referencia y casi siempre la mejor, salvo que la densidad de puntos de suelo sea escasa. Por teselas, se triangula (Delaunay) **todo** el suelo de la tesela, como hacen lidR, LAStools o PDAL, y se interpola linealmente dentro de cada triángulo, lo que da una superficie continua que pasa por todos los puntos. Para que la memoria siga a la malla y no a la densidad, una tesela con más de 6 millones de puntos de suelo se reduce antes a uno por celda, el más cercano a su centro; por debajo de ese número no se descarta ningún punto. No se interpola a través de triángulos con aristas de más de 50 m, y esos huecos se rellenan al final con la media de las celdas vecinas. Su problema aparece cuando hay muy pocos puntos de suelo bajo copas densas: los triángulos son grandes y la superficie se alisa.

El ponderado por distancia (IDW) toma en cada celda la media de los 8 puntos de suelo más cercanos ponderada por 1/d² (Shepard, 1968). Antes de calcular, el suelo se reduce a un punto (la media) por cada media celda, así que el tiempo depende de la malla y no de la densidad. Da una superficie suave y muy rápida, con un alcance de 30 celdas (entre 10 y 50 m), y conviene en nubes muy densas o con ruido donde se quiere un suelo alisado. Suaviza las rupturas de pendiente (taludes, cunetas) y no pasa por los puntos.

La media por celda calcula la media de las elevaciones de los puntos de suelo de cada celda, en una sola pasada y sin cargar la nube. Es la más rápida y la que menos memoria usa, pero deja huecos donde no hay puntos (se rellenan al final), de modo que solo conviene para comprobaciones rápidas o nubes inmensas en un equipo justo de memoria.

Cuando más del 0,5 % de las celdas del MDT queda sin dato (no hay suelo en huecos de más de unos 50 m: agua, edificios grandes), el informe lo avisa con el número y el porcentaje de celdas y recomienda *Rellenar huecos* antes de usar el MDT en flujo o inundación.

**Sin costura entre hojas.** Con varias hojas, cada MDT, MDS y CHM se calcula por defecto con las hojas vecinas a menos de 50 m (`--neighbors 50`; con 0 cada hoja va sola), y la triangulación con TIN reserva en cada tesela un margen de al menos 50 m, que es lo que puede medir la arista más larga de un triángulo. Sin ese margen, el MDT de dos hojas contiguas difería en el borde (de unos centímetros de mediana a más de un metro donde el suelo es escaso).

Las líneas de rotura (con TIN o IDW) son una capa de líneas o polígonos que el MDT debe seguir en lugar de redondear: bordes de camino, taludes, cunetas, orillas. Cada línea se densifica a vértices separados media celda, que entran en la triangulación con los puntos de suelo, y los puntos de suelo pegados a la línea se apartan, así que los triángulos siguen la línea en vez de cruzarla. Las líneas con cotas (en un GeoPackage o en un shapefile 3D) fijan la altura y son líneas duras, como las de un levantamiento topográfico. Las líneas sin cotas (un cauce o una cuneta dibujados sobre la ortofoto) toman en cada vértice el punto de suelo más bajo a menos de una celda, lo que hunde el cauce en el modelo; donde bajo las copas no hay suelo tan cerca, ese punto puede quedar algo más alto que la superficie que daba la triangulación sola. Contrastado en una hoja PNOA, una línea 3D deja el MDT exactamente a su altura y no cambia ninguna celda a más de 3 m de ella. En la línea de comandos: `hipso dtm nube.laz --breaklines lineas.gpkg`.

#### MDS / CHM

El botón calcula dos modelos con la misma ventana: el de superficie (MDS) y el de alturas de la vegetación (CHM).

##### MDS (modelo digital de superficie)

Representa lo más alto que ve el sensor (copas, tejados) y se calcula con los puntos que no son ruido. Por defecto se usa la triangulación (TIN), que toma el punto más alto de cada celda, lo triangula y lo interpola, sin espigas ni huecos pequeños. El máximo por celda da la cota del punto más alto de cada celda en una sola pasada y rellena las celdas vacías (casilla *Rellenar*); es lo más rápido, pero deja 'pozos' en copas con huecos. El ponderado por distancia (IDW) trabaja sobre los puntos más altos de cada media celda.

##### CHM (modelo de alturas de la vegetación)

Es, por celda, la altura del punto más alto sobre el terreno, `z − MDT` (las alturas negativas valen 0). Es la entrada de la segmentación de individuos y de muchos inventarios, y usa el MDT de esa misma nube. Con pit-free se apilan varias triangulaciones de los puntos por encima de umbrales de altura (0, 2, 5, 10, 15 m…) y se toma el máximo de capas (Khosravipour et al., 2014). Su ventaja es que quita los 'pozos' que deja el máximo por celda en copas con huecos, y eso reduce las cimas falsas al segmentar; su problema, que es más lento y exige MDT. La altura de cada punto se mide contra el ráster del MDT, interpolado entre los centros de sus celdas, y no contra la triangulación en el punto: con relieve fuerte los valores difieren unos centímetros de los de un programa que normaliza punto a punto, y la diferencia baja con una celda de MDT más fina.

El botón *MDS / CHM* reúne ambos con los mismos métodos (TIN, máximo por celda, IDW y, con MDT, pit-free). Si se marca *Restar el MDT* y todas las nubes tienen MDT, sale el CHM (`chm_…`), y si no, el MDS (`mds_…`). El pit-free exige MDT porque trabaja con alturas sobre el suelo.

#### Suavizado (MDT, MDS y CHM)

Es una ventana circular de media, mediana o gauss, con el tamaño en metros. La mediana conserva mejor los bordes de copa, el gauss da una superficie más suave y la media es la más simple. Suavizar el CHM antes de segmentar reduce las cimas falsas, a costa de fundir copas pequeñas vecinas.

Como recomendación, una celda de 1 m para el MDT en terreno con vegetación con 1 a 10 puntos/m² (PNOA), y de 0,5 m para el MDS y el CHM. Si hay pocos puntos de suelo bajo copas densas, una celda mayor da un terreno más fiable.

#### Cambio de la cubierta vegetal

Compara los modelos de alturas (CHM) de dos fechas que coinciden celda a celda (si no coinciden, se igualan antes con *Ráster → Igualar rásteres*) y produce cuatro resultados. El primero es la diferencia de alturas (GeoTIFF) y un ráster de clases por celda: 1 estable, 2 crece, 3 baja, 4 pierde la cubierta (era cubierta vegetal y deja de serlo) y 5 gana cubierta. Un cambio de altura menor que el cambio mínimo (1 m por defecto) se considera ruido, y la cubierta empieza a una altura que se elige (2 m por defecto). El segundo son las perturbaciones: manchas conexas de pérdida de cubierta de al menos un tamaño mínimo (10 celdas por defecto), como polígonos (con sus alturas antes y después) y como tabla. El tercero es el resumen por unidad de gestión, si se da una capa de polígonos (GeoPackage, shapefile o GeoJSON): superficie, cobertura de la vegetación en cada fecha, cambio medio de altura y hectáreas que crecen, bajan, pierden o ganan cubierta. El cuarto, opcional, es el crecimiento de cada individuo: se detectan las cimas en las dos fechas con la ventana variable de la segmentación de árboles y se emparejan por distancia (el par más próximo primero, hasta una distancia máxima), y se obtiene la tabla de crecimiento (por año si se indican los años) y el recuento de árboles perdidos y nuevos.

Si se indican los años entre fechas, los resultados incluyen la tasa anual. Los límites son estos. La diferencia de dos modelos solo vale lo que valga su acuerdo vertical, y un MDT distinto, o con error de decímetros entre fechas, desplaza todas las celdas; el informe mide ese acuerdo (la mediana de la diferencia donde las dos fechas son suelo) y avisa si es comparable al cambio mínimo. Con solo LiDAR no se distingue una corta de un incendio o un viento, porque se mide la pérdida de altura y de cubierta vegetal, no su causa. Y el emparejado de árboles falla donde las copas se juntan (varias cimas por copa) o donde cambia la ventana de cimas entre fechas.

### 7.5 ALS

El inventario de la vegetación se divide según el tipo de nube, porque lo que se puede medir depende de cómo se haya captado. Con una nube aérea (ALS) se trabaja a escala de unidad de gestión y de individuo; con una nube de escáner terrestre (TLS), tronco a tronco. De ahí que la familia *LiDAR* tenga dos grupos separados, ALS (este apartado) y TLS (apartado 7.6). Las herramientas ALS convierten la nube en variables que un gestor del territorio reconoce (alturas, coberturas, volúmenes, árboles) y se ordenan de lo más agregado a lo más detallado: primero las métricas por celda, que sirven para modelar a escala de unidad de gestión, y después las que detectan y siguen árboles individuales.

Todo polígono que sale de un proceso (celdas de métricas, unidades de muestreo, objetos, cambios…) lleva una sola columna de fecha, `captura`: el día en que se capturaron los datos LiDAR, sacado de la información de los archivos (el tiempo GPS de los puntos). Si los datos son de varios días salen todos (`2017-09-08|2017-10-07`), y si el archivo no la trae, el campo queda en blanco. Nunca es la fecha en que se creó la capa. Las tablas de texto la llevan como `Date`, que vale `NA` cuando no se conoce. Las capas dibujadas por el usuario no la llevan.

#### Extraer muestras

Obtiene unidades de muestreo desde un archivo vectorial, generadas por muestreo (aleatorio o sistemático) o dibujadas, y da una nube por unidad de muestreo, una nube con todas y/o una capa de unidades de muestreo con sus métricas. Tres opciones condicionan el resultado.

La normalización de alturas sobre el suelo es la opción por defecto: las nubes recortadas y las métricas de cada unidad de muestreo salen con alturas sobre el suelo, restando a cada punto el MDT de su nube. Por eso hace falta el MDT de cada hoja, y si falta, la herramienta lo dice antes de empezar. Para trabajar con las cotas originales se elige *Cotas originales* en *Opciones de métricas*, pero las métricas por unidad de muestreo (percentiles, cobertura…) solo tienen sentido sobre alturas normalizadas, así que solo conviene para recortes que se van a seguir procesando.

Las métricas de las unidades de muestreo y las de las celdas se miden con las mismas opciones, que son las de *Opciones de métricas* (apartado 7.5, *Métricas por celda*). Esto no es una comodidad: un modelo de transición aprende la relación entre la variable de campo y las métricas de las unidades de muestreo, y la aplica a las métricas de las celdas. Si las unidades miden solo la vegetación por encima de 2 m (una media de 14 m, por ejemplo) y las celdas miden todos los puntos, suelo incluido (6,8 m en el mismo bosque), el modelo lee la celda como un bosque joven y estima mucho menos de lo que hay, sin que nada lo delate. Por eso cada salida guarda su receta y *Modelos de transición* las compara antes de ajustar.

Cuando dos unidades de muestreo se solapan, los puntos de la zona común se pueden tratar de dos maneras. *Se cuentan en todas las unidades de muestreo que los contienen* (lo predeterminado): cada unidad de muestreo es independiente y las métricas de cada una son completas. *Se asignan solo a la primera unidad de muestreo que los contiene* (la primera del archivo): un punto no se repite nunca, de modo que la suma de puntos de todas las unidades de muestreo no supera la de la nube, pero la segunda unidad de muestreo queda sin los puntos que comparte con la primera y sus métricas salen incompletas. La primera opción es la adecuada para inventario, y la segunda, para cuando cada punto debe aparecer una sola vez. Los filtros son clases, retornos y límites de Z (de altura, si se normaliza).

Cuando las unidades vienen de un archivo de polígonos, dos opciones cambian la forma de las regiones antes de recortar. En la ventana, la casilla *Partir las multipartes* hace lo mismo que `--split-parts`; el búfer solo está en la línea de comandos. `--buffer` las amplía una distancia (o las reduce, si es negativa), con las esquinas redondeadas, en las unidades del sistema de la nube, al que pasan las regiones (metros en un sistema proyectado). `--split-parts` parte cada entidad multiparte en una región por parte (`<nombre>_p1`, `<nombre>_p2`…), cada una con los huecos que le corresponden. La tabla de métricas lleva por defecto todas las columnas; en la ventana, el apartado *Métricas* de «Qué se obtiene» deja marcar solo las que interesan (con un buscador), y en la línea de comandos `--metrics-columns` hace lo mismo. Con `--mode each` se obtiene una nube por entidad, con el nombre tomado del campo que indique `--name-field`.

Es el primer paso del enfoque por área (capítulo 13) y sirve para preparar nubes de unidades de muestreo de campo. Como las métricas dependen del tamaño de la unidad de muestreo y de la densidad de puntos, solo se comparan unidades de muestreo del mismo tamaño y de nubes con densidad similar.

#### Métricas por celda

La herramienta cuadricula la nube en celdas (15 m por defecto; la rejilla está alineada a múltiplos del tamaño de celda, de modo que las celdas de hojas vecinas encajan). En cada celda calcula estadísticos de las alturas sobre el suelo de todos los puntos que no son ruido, con `altura = z − MDT` (el MDT de esa misma nube). Las celdas con menos puntos que el mínimo (4) no dan métricas. Se añade la fecha de captura (`Date` en las tablas de texto, `captura` en las capas).

Estas métricas son las variables explicativas del enfoque por área (*area-based approach*, Næsset, 2002): percentiles de altura, cobertura de la vegetación y momentos, con los que se modelan volumen, área basimétrica, biomasa o altura dominante a partir de unidades de muestreo de campo (White et al., 2013). Su ventaja es la robustez, porque no dependen de detectar árboles, y la rapidez, que permite cubrir territorios enormes. Son las mismas métricas que da FUSION (McGaughey) y coinciden con sus columnas, y los momentos L siguen a Hosking (1990). Sus límites son tres: dependen de la densidad de puntos y del tamaño de la celda (que debe ser el de la unidad de muestreo de campo), de la fecha del vuelo y de un buen MDT, y en celdas con agua, edificios o pocos puntos no son fiables.

Las opciones son las de *Opciones de métricas* (más abajo), entre ellas el *límite de altura* de cobertura (2 m), la *intensidad* (los mismos estadísticos aplicados a la intensidad) y los *estratos* (estadísticos por franjas de altura: por defecto hasta 0,15, 1,37, 5, 10, 20 y 30 m), y la *memoria* máxima, porque se procesa por bandas de filas que caben en ella y la nube se lee una vez por banda. Además de la capa vectorial y la tabla CSV, las métricas se pueden escribir como un ráster multibanda (`--raster`): una banda por métrica, con su nombre como descripción de la banda, para integrarlas en modelos de aprendizaje automático sin pasar por una tabla. Hay un ráster por grupo de métricas, como hay una capa por grupo.

**Puntos por encima de una altura.** Por defecto las métricas de las celdas y las de las unidades de muestreo cuentan todos los puntos que no son ruido, también los que están a ras de suelo o por debajo. La opción *Altura mínima* (`--minht ALTURA` en la línea de comandos, la misma en `metrics` y en `clip`) deja fuera los que no superan esa altura. Hay que usar el mismo valor en las dos herramientas cuando las métricas de las muestras ajustan un modelo que luego se aplica al mapa de celdas: si las muestras cuentan solo los retornos sobre 0 m y las celdas cuentan además el suelo, las métricas más sensibles (mínimo, percentiles bajos, recuento) tienen otro significado en cada una y el mapa del modelo sale vacío o desplazado. Con `--same-as` (o *Copiar opciones de…*) una herramienta toma de la otra todas estas opciones de una vez.

**Opciones de métricas y recetas.** Las cuatro herramientas que miden puntos (*Extraer muestras*, *Métricas por celda*, *Métricas de vóxeles* y *Métricas por árbol*) comparten los filtros de clases, retornos y límites de altura, el tratamiento del ruido (se descarta por defecto) y el origen de las alturas. Las dos primeras comparten además los grupos de métricas: elevación (siempre), intensidad, estratos, estructura y vóxel (y, en la línea de comandos, árboles), con los mismos nombres de columna y los mismos números. Una unidad que cubre exactamente una celda da en cada grupo la misma fila, y así una métrica de cualquier grupo sirve en un modelo. Los estratos, la estructura y los vóxeles están desactivados por defecto, y para usarlos en un modelo hay que activarlos igual en las muestras y en las celdas.

Las métricas de vóxel de una celda o de una unidad son las de *Métricas de vóxeles* aplicadas a los puntos de esa unidad: el mismo reparto en capas de altura y las mismas fórmulas, con una columna por unidad en lugar de un ráster fino. El relleno, las alturas, la entropía, los huecos y el LAI son comparables entre unidades de cualquier tamaño; el número de puntos, de vóxeles ocupados y el volumen dependen de la superficie y no se ofrecen como variables de un modelo. Las métricas de árbol agregadas son densidades y medias (árboles por hectárea, altura media y dominante, cobertura de copa…) por la misma razón. La altura dominante es la media de los 100 árboles más altos por hectárea, y la cobertura de copa suma las áreas de copa sin descontar el solape, con tope de 1; una unidad sin árboles vale 0 en todo.

Cada salida guarda su *receta*: clases, retornos, límites de altura, tratamiento del ruido, origen de las alturas, altura mínima, corte de cobertura, estratos, parámetros de estructura y de vóxel, tabla de árboles (si se dio en la línea de comandos) y superficie de la unidad. *Modelos de transición* compara la de las unidades de muestreo con la de las celdas. Es un error, y el proceso se detiene diciendo en qué difieren, que sean distintos los filtros, el origen de las alturas, la altura mínima, el corte de cobertura o los parámetros de los grupos que las dos tienen. Es solo un aviso que las superficies difieran más del doble, porque entonces las métricas que dependen del tamaño de la unidad no se corresponden, y que una salida no tenga receta (se calculó con una versión anterior), porque entonces no se puede comprobar. Una tabla de árboles se compara por su ruta: debe ser la misma en las muestras y en las celdas.

##### Qué es cada métrica

En la tabla, `h` son las alturas de los puntos de la celda y `n` su número.

| Métrica | Cómo se calcula |
|---|---|
| Total return count | n, número de puntos de la celda |
| Elev minimum, maximum, mean | Mínimo, máximo y media de h |
| Elev mode | Moda de h, estimada con un histograma |
| Elev stddev, variance, CV | Desviación típica, varianza y coeficiente de variación (desviación / media) |
| Elev IQ | Rango intercuartílico: P75 − P25 |
| Elev skewness, kurtosis | Asimetría y curtosis (momentos de tercer y cuarto orden, como en FUSION: sobre la desviación típica muestral; la curtosis no resta 3). En celdas casi sin vegetación las alturas se concentran a ras de suelo y estas dos métricas dependen mucho de unos pocos puntos y de cómo se normalizó: un par de centímetros de diferencia en el MDT las cambia mucho. Conviene usarlas con cautela en modelos de zonas abiertas |
| Elev AAD | Desviación media absoluta respecto a la media |
| Elev MAD median, MAD mode | Mediana de las desviaciones absolutas respecto a la mediana, y respecto a la moda |
| Elev L1 a L4 | Momentos L (L1 = media; L2 mide la dispersión; L3 y L4, la forma) |
| Elev L CV, L skewness, L kurtosis | L2 / L1, L3 / L2 y L4 / L2 |
| Elev P01 … P99 | Percentiles 1, 5, 10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90, 95 y 99 de h (interpolación lineal entre valores ordenados) |
| Return 1 … 9 count, Other return count | Puntos de cada número de retorno (los de número 10 o superior, en «otros»). «Primer retorno» es el retorno número 1 |
| Percentage first returns above *hb* | 100 · primeros retornos con h > *hb* / total de primeros retornos. Es la cobertura de la vegetación con el límite *hb* |
| Percentage all returns above *hb* | 100 · todos los retornos con h > *hb* / total de retornos |
| (All returns above *hb*) / (Total first returns) · 100 | Retornos por encima de *hb* sobre primeros retornos, en % (proxy de densidad de follaje) |
| First / All returns above *hb* | Recuentos de los anteriores |
| Percentage first / all returns above mean (mode) | Lo mismo con la media (o la moda) de la celda como límite |
| (All returns above mean / mode) / (Total first returns) · 100 | Ídem |
| First / All returns above mean (mode) | Recuentos |
| Total first returns, Total all returns | Denominadores usados |
| Canopy relief ratio | (media − mínimo) / (máximo − mínimo): cuánto del rango vertical ocupa la masa del follaje |
| Elev quadratic mean, cubic mean | Media cuadrática (√(Σh²/n)) y cúbica (∛(Σh³/n)) |
| Profile area | Área bajo la curva de los percentiles 1 a 99 de h (las alturas negativas valen 0), normalizada por el percentil 99 |
| Int … (con *intensidad*) | Los mismos estadísticos (mínimo, máximo, media, moda, desviación, percentiles…) de la intensidad |
| Elev strata (de a a b) … (con *estratos*) | Para cada franja de altura: número de puntos, proporción sobre el total de la celda, mínimo, máximo, media, moda, mediana, desviación, CV, asimetría y curtosis de las alturas de esa franja |

La metodología es la de los estadísticos de altura habituales en inventario con LiDAR (percentiles, cobertura, momentos), que son las variables que se usan en los modelos de volumen, biomasa o altura dominante.

##### Nombres de los campos

En un GeoPackage las columnas llevan los nombres largos de las métricas, los mismos del CSV, y no hace falta ningún archivo de correspondencias. El formato dBASE de un shapefile, en cambio, limita los nombres a 10 caracteres, y por eso, cuando la salida se pide en ese formato, se abrevian y junto a él se escribe `<nombre>_campos.txt` con la correspondencia exacta de esa ejecución. Las abreviaturas son las de la tabla siguiente, con límite de cobertura de 2 m (el número cambia con el límite elegido).

| Campo del shapefile | Columna del CSV (métrica) |
|---|---|
| `row` | row |
| `col` | col |
| `CX` | center X |
| `CY` | center Y |
| `TRN` | Total return count |
| `EMin` | Elev minimum |
| `EMax` | Elev maximum |
| `EMn` | Elev mean |
| `EMo` | Elev mode |
| `ESd` | Elev stddev |
| `EVar` | Elev variance |
| `ECv` | Elev CV |
| `EIq` | Elev IQ |
| `ESkw` | Elev skewness |
| `EKur` | Elev kurtosis |
| `EAad` | Elev AAD |
| `EL1` | Elev L1 |
| `EL2` | Elev L2 |
| `EL3` | Elev L3 |
| `EL4` | Elev L4 |
| `ELCv` | Elev L CV |
| `ELSkw` | Elev L skewness |
| `ELKur` | Elev L kurtosis |
| `EP01` | Elev P01 |
| `EP05` | Elev P05 |
| `EP10` | Elev P10 |
| `EP20` | Elev P20 |
| `EP25` | Elev P25 |
| `EP30` | Elev P30 |
| `EP40` | Elev P40 |
| `EP50` | Elev P50 |
| `EP60` | Elev P60 |
| `EP70` | Elev P70 |
| `EP75` | Elev P75 |
| `EP80` | Elev P80 |
| `EP90` | Elev P90 |
| `EP95` | Elev P95 |
| `EP99` | Elev P99 |
| `R1N` | Return 1 count |
| `R2N` | Return 2 count |
| `R3N` | Return 3 count |
| `R4N` | Return 4 count |
| `R5N` | Return 5 count |
| `R6N` | Return 6 count |
| `R7N` | Return 7 count |
| `R8N` | Return 8 count |
| `R9N` | Return 9 count |
| `ORN` | Other return count |
| `PcFRAb200` | Percentage first returns above 2.00 |
| `PcARAb200` | Percentage all returns above 2.00 |
| `ARAb200TFR` | (All returns above 2.00) / (Total first returns) * 100 |
| `FRAb200` | First returns above 2.00 |
| `ARAb200` | All returns above 2.00 |
| `PcFRAbMn` | Percentage first returns above mean |
| `PcFRAbMo` | Percentage first returns above mode |
| `PcARAbMn` | Percentage all returns above mean |
| `PcARAbMo` | Percentage all returns above mode |
| `ARAbMnTFR1` | (All returns above mean) / (Total first returns) * 100 |
| `ARAbMoTFR1` | (All returns above mode) / (Total first returns) * 100 |
| `FRAbMn` | First returns above mean |
| `FRAbMo` | First returns above mode |
| `ARAbMn` | All returns above mean |
| `ARAbMo` | All returns above mode |
| `TFR` | Total first returns |
| `TAR` | Total all returns |
| `EMadMed` | Elev MAD median |
| `EMadMo` | Elev MAD mode |
| `CanRelRat` | Canopy relief ratio |
| `EQmMn` | Elev quadratic mean |
| `ECmMn` | Elev cubic mean |
| `PfAr` | Profile area |
| `Date` | Date |

Con *intensidad*, los campos de `TRN` a `ECmMn` salen con `I` en lugar de `E` (por ejemplo `IMn`, `IP95`, `ISd`), y la columna del CSV empieza por `Int` en lugar de `Elev`.

Las columnas de estratos se llaman `ES<n><estadístico>` (altura, *Elev*) e `IS<n><estadístico>` (intensidad), donde `<n>` es el número del estrato (0 es el primero, el de menor altura) y el estadístico va abreviado (`TRN` recuento de puntos, `Rpro` proporción sobre el total de la celda, `Min`, `Max`, `Mn` media, `Mo` moda, `Med` mediana, `Sd` desviación, `Cv` coeficiente de variación, `Skw` asimetría, `Kur` curtosis; por ejemplo `ES0Mn` es la media de las alturas del primer estrato). En el shapefile, el `_campos.txt` dice qué franja es cada número.

##### Métricas de estructura

Con la casilla *Métricas de estructura* (o `--structure`) se escribe, junto a las demás, un archivo `…_estructura` con cinco magnitudes por celda. La fracción de huecos es la proporción de retornos por debajo de una altura (1 m por defecto). El índice de área foliar (LAI) vale −ln(fracción de huecos) / k, con k = 0,5 por defecto (ley de Beer–Lambert; Monsi y Saeki, 1953). La diversidad de alturas del follaje (FHD) es la entropía de Shannon de la proporción de retornos en cada capa de 1 m (MacArthur y MacArthur, 1961). El índice de complejidad vertical (VCI) es esa entropía dividida por su máximo, el ln del número de capas (van Ewijk et al., 2011). La altura de la base de la copa (CBH) es el borde inferior de la primera capa, por encima de 2 m, que tiene al menos el 10 % de los retornos de la capa más llena.

Se calculan con las mismas alturas que ya se guardan para las demás métricas, de manera que no hay pasada extra y, sin la casilla, no cuestan nada. Los límites son claros. El LAI sale de la proporción de retornos y no de una medida directa de hojas, así que es un índice relativo, útil para comparar pero no un valor absoluto. Con pocos retornos por celda las métricas de perfil son ruidosas, y conviene usar celdas de 15 a 20 m o más. La CBH depende del suelo de 2 m elegido y del 10 % (ambos cambian en la ventana) y no sustituye una medida de campo. La densidad aparente de copa (CBD) y la rugosidad de superficie (*rumple*) no están, porque necesitan coeficientes del usuario o un modelo de superficie aparte. Las filas de las métricas se calculan en paralelo por filas de celdas, con resultado idéntico al anterior (comprobado byte a byte) y menos tiempo con varios núcleos.

#### Modelos de transición

Relaciona una variable medida en campo (volumen, área basimétrica, biomasa, número de individuos…) con las métricas LiDAR de las mismas unidades de muestreo, y con ese modelo dibuja el mapa de la variable. Es el paso 4 y el 6 del enfoque por área (capítulo 13), hechos dentro del programa.

##### Qué necesita

Las métricas de las unidades de muestreo son la capa de unidades de muestreo que da *Extraer muestras* (modo solo métricas), con un polígono por unidad de muestreo y sus métricas; puede ser una capa ya cargada (*De las capas cargadas*) o un archivo, y también vale la tabla de texto (.csv) de esa misma herramienta. Los datos de campo son un Excel (.xlsx), .csv o .txt con una fila por unidad de muestreo y una columna con el mismo nombre de unidad de muestreo que la tabla de métricas (`1`, `1.0` y `001` cuentan como la misma). Si en lugar de eso se dispone de la lista de árboles de campo, hay que sumarla o promediarla antes por unidad de muestreo, porque la herramienta se niega si una unidad de muestreo sale en varias filas. Los árboles medidos con LiDAR no hacen falta en la tabla de campo: *Métricas por árbol* da una tabla de árboles que *Extraer muestras* y *Métricas por celda* resumen por unidad en la línea de comandos (`--trees TABLA` en `clip` y en `metrics`; no hay casilla en la interfaz, porque una unidad de muestreo es una parcela y no un árbol), y esas métricas (árboles por hectárea, altura dominante, cobertura de copa…) son variables del modelo como cualquier otra. La variable a estimar es una columna de la tabla de campo. El mapa es opcional y se hace con las tablas de texto o los rásteres multibanda de *Métricas por celda* (uno por hoja), calculados con las mismas opciones que las unidades de muestreo; el programa lo comprueba con la receta de cada salida y se detiene, diciendo en qué difieren, si no es así.

##### Análisis previo y variables del modelo

Las variables se dan de dos maneras, que se eligen en la ventana. En el modo automático, el programa deja de lado las métricas que repiten a otra (correlación mayor que un límite, 0,8 por defecto; por ejemplo, los percentiles altos de altura entre sí, de los que se queda la más relacionada con la variable) y elige entre las demás por BIC o AICc, con una variable por cada diez unidades de muestreo como mucho. Esa poda y la elección se repiten en cada vuelta de la validación cruzada, y no es un detalle menor, porque meter todas las métricas sin podar da modelos inestables. En el modo elegir variables, el botón abre una tabla con todas las métricas (correlación de Pearson y de Spearman con la variable, normalidad y asimetría de cada una, y cuáles repiten a otra) donde se marcan las del modelo. *Sugeridas* marca las mejor relacionadas que no se repiten. El modelo usa exactamente las marcadas, y si dos están muy correlacionadas, la herramienta lo dice y se niega a ajustar.

En los dos casos el informe empieza con el análisis previo: normalidad de la variable a estimar (Shapiro–Wilk, con la asimetría y la curtosis), y también de su logaritmo, con la recomendación de la transformación logarítmica si ésta la corrige. Una regresión lineal exige residuos normales, no variables normales, de modo que la normalidad de la variable es solo el primer aviso, y la de los residuos se comprueba tras el ajuste. En la línea de comandos, `--analyze` da solo este análisis y `--candidates` restringe las candidatas del modo automático.

##### El modelo

Es una regresión lineal múltiple por mínimos cuadrados. Las métricas pueden darse a mano (la opción con más criterio: por ejemplo, un percentil alto de altura y una medida de cobertura) o elegirse automáticamente por selección progresiva con BIC (el criterio más estricto contra el sobreajuste) o AICc, con un máximo de variables (por defecto una por cada diez unidades de muestreo, entre dos y cinco) y un límite de colinealidad (VIF ≤ 5). Las métricas absolutas (recuentos de puntos y de retornos) no se ofrecen como candidatas, porque dependen del tamaño de la unidad de muestreo y un modelo ajustado con unidades de muestreo no valdría para celdas de otro tamaño. Las de intensidad tampoco, porque en casi todos los vuelos no está calibrada entre pasadas (se pueden pedir expresamente). Si se pide el mapa, solo se ofrecen las métricas que están también en la tabla de las celdas. La transformación puede ser ninguna, el logaritmo de la variable (cuando el error crece con el tamaño de la unidad de muestreo) o el logaritmo de la variable y de las métricas (relación potencial); con logaritmos se deshace la transformación con la corrección de sesgo exp(s²/2).

##### Cómo se evalúa

Un modelo siempre se ve bien con las unidades de muestreo con las que se ajustó, sobre todo si sus variables se eligieron entre decenas de candidatas con pocas unidades de muestreo. Por eso el informe pone en primer plano siete elementos.

La validación cruzada dejando una unidad de muestreo fuera, repitiendo la elección de métricas en cada prueba: cada unidad de muestreo se estima con un modelo que ni la vio ni la usó para escoger sus variables, y el RMSE, el R², el sesgo y el error absoluto medio de esa validación son lo que cabe esperar en unidades de muestreo nuevas. Se compara con el ajuste (optimista) y, si la elección es automática, con la validación del modelo final con sus variables ya fijadas; la diferencia entre las dos es el precio de haber elegido las variables con los mismos datos. La estabilidad de la elección indica qué porcentaje de las pruebas eligió cada métrica y en cuántas salió exactamente el modelo final, y si el modelo cambia a cada unidad de muestreo que se quita, la elección no es fiable aunque el R² sea alto.

Los coeficientes se dan con su error típico, t, p y VIF (cuánto se infla la varianza por la relación con las demás métricas; más de 5 es señal de colinealidad) y el test F del modelo; en una elección automática los p son optimistas. Las unidades de muestreo se examinan con la palanca (cuánto se aparta su combinación de métricas del conjunto), el residuo estudentizado y la distancia de Cook (cuánto cambiaría el modelo sin ella). El informe nombra las que mandan sobre el modelo, y la tabla `…_muestras.csv` da, para cada una, el observado, el ajustado, el estimado por validación cruzada y un aviso (`atipica`, `palanca`, `influyente`); antes de quitar una, hay que revisar su dato de campo y su posición.

Los tres supuestos de la regresión lineal se contrastan sobre los residuos y se resumen en una línea ('se cumplen los tres' o cuáles no): la normalidad de los residuos (Shapiro–Wilk), la linealidad (RESET de Ramsey: si añadir al modelo los cuadrados y cubos de sus valores ajustados lo mejora, la relación no es lineal) y la varianza constante (Breusch–Pagan). Si alguno falla, los errores típicos, los valores p y los intervalos de predicción no son fiables, y el informe sugiere el logaritmo cuando puede ayudar. Por último, los avisos en lenguaje llano señalan cuándo algo no cuadra: pocas unidades de muestreo, menos de diez por variable, validación muy por debajo del ajuste, sesgo, colinealidad o unidades de muestreo influyentes.

##### Bosque aleatorio y boosting

Como alternativa al ajuste lineal, *Tipo de modelo* ofrece un bosque aleatorio o un boosting de árboles (los mismos del apartado 8.4) sobre las mismas métricas. No pretenden ganar al lineal: con pocas unidades de muestreo suele ser mejor el lineal, y la validación cruzada del informe permite compararlos con el mismo criterio (dejando una unidad fuera hasta 60 unidades, y diez grupos de unidades a partir de ahí). Reciben todas las métricas candidatas, toleran que falten valores y no exigen normalidad; el informe da la importancia de cada métrica en porcentaje. No dan coeficientes, ni intervalos de predicción, ni palanca ni distancia de Cook (esas columnas de la tabla de unidades van a cero), y no extrapolan: fuera del rango de las unidades de muestreo repiten el valor del extremo, por eso el mapa no deja vacías las celdas con una métrica fuera de rango. Con menos de 50 unidades el informe avisa de que son pocas para estos modelos. La orden es `hipso model --engine forest|boost`.

#### Comparar modelos

Pone el modelo lineal, el bosque aleatorio y el boosting uno al lado del otro con las mismas unidades de muestreo y la misma validación cruzada, ordenados de menor a mayor RMSE, con R², sesgo, error absoluto medio y el error del ajuste, que es optimista y no sirve para elegir. La comparación es justa para el lineal: su validación repite la elección de métricas dentro de cada prueba, igual que los árboles ven todas sin elegir; además se da el error del lineal con las métricas ya fijadas, que es más optimista. Con pocas unidades de muestreo la validación cruzada es muy variable y una diferencia pequeña no se debe tomar como real. Una vez elegido el modelo, se vuelve a *Modelos de transición* para ajustarlo y hacer el mapa. La orden es `hipso model --compare`.

#### Segmentar con CHM

Detecta árboles individuales sobre el CHM: sus cimas, su copa y su altura. Con varias nubes cargadas segmenta el CHM de cada una y da un resultado por hoja (si se elige un CHM a mano, solo ese). Un árbol en el borde entre dos hojas sale en las dos, cada vez cortado, y la hoja que solo tiene su flanco inventa una cima en el borde; con *Cada árbol una sola vez* (`--around` en la línea de comandos) cada hoja busca los árboles sobre su CHM ampliado con lo que tienen las vecinas en un margen (30 m por defecto) y se queda solo con los árboles cuya cima cae en su extensión (el borde oeste y el sur le pertenecen, el este y el norte son de la hoja siguiente), de modo que ninguno se cuenta dos veces ni se corta. Los números `id` son de cada hoja, y un punto de la nube que cae en una copa que es de la vecina queda con `treeID` 0. Las hojas deben tener la misma celda. El proceso tiene cinco pasos. El primero es un suavizado opcional del CHM (media, mediana o gauss). El segundo localiza las cimas, que son máximos locales en una ventana (fija, o variable según la altura, `a + b · h + c · h²`; circular o cuadrada) por encima de una altura mínima (Popescu y Wynne, 2004). El tercero delimita las copas con uno de tres métodos. El cuarto escribe las salidas: tabla de árboles (`id`, posición, altura, área y diámetro de copa), puntos de las cimas, polígonos de copa, ráster de identificadores y, si se pide, el `treeID` de cada punto de la nube. También se puede pedir un GeoPackage con los ápices y las copas en un solo archivo (tablas `apices` y `copas`) y las métricas de la nube dentro de cada copa. Estas son las de *Extraer muestras*, calculadas con los puntos que caen dentro de cada polígono de copa (con alturas normalizadas, lo que hace el proceso más lento), y se añaden como campos de los polígonos de copa. El quinto, opcional, es la evaluación con inventario de campo: empareja cada árbol medido con la cima más cercana (dentro de una distancia dada) y da aciertos, omisiones, comisiones, exhaustividad, precisión, la medida F y el error de altura (Eysn et al., 2015, plantean este tipo de contraste). Los polígonos de copa, las cimas y la nube con identificador de árbol llevan el sistema de coordenadas del CHM (o, si este no lo declara, el de la nube).

| Método | Cómo funciona | Cuándo es más útil | Ventajas | Problemas |
|---|---|---|---|---|
| Dalponte y Coomes | Crece una región desde cada cima añadiendo celdas vecinas que no sean demasiado más bajas que la cima ni que la media de la copa (umbrales *semilla* y *copa*) y hasta un alcance máximo | Masas con copas bien diferenciadas (coníferas, plantaciones, encinar abierto) | Copas de forma natural y compactas; se controla bien con el alcance máximo | Dos parámetros de umbral que dependen de la especie; en copas muy irregulares deja celdas sin asignar |
| Silva | Cada celda pasa a la cima más cercana si está dentro de un radio proporcional a la altura de la cima y por encima de una fracción de ella | Dehesas y masas abiertas, o cuando se quieren copas casi circulares | Muy simple y estable; sin crecimiento iterativo | Copas más geométricas que reales; recorta copas grandes o alargadas |
| Cuencas (watershed) | Inunda el CHM invertido desde las cimas y traza la línea de reparto entre copas vecinas (Vincent y Soille, 1991; aplicado a copas por Chen et al., 2006) | Copas que se tocan en masas cerradas, donde la línea de unión importa | Reparte bien el espacio entre copas vecinas | Sensible al ruido del CHM: sin suavizar produce muchas copas pequeñas (sobresegmentación) |

Dalponte y Silva se han contrastado con el paquete lidR 4.3 (Roussel et al., 2020), usado como caja negra: las cimas coinciden exactamente, y las copas coinciden en el 97 % (Dalponte) y el 99 % (Silva) de las celdas, con diferencias solo en píxeles disputados entre dos árboles. No se usó código de lidR. Las referencias de los métodos son Dalponte y Coomes (2016) y Silva et al. (2016).

Los buenos resultados exigen un CHM limpio (mejor *pit-free* que el máximo por celda), una celda de 0,5 m y una ventana de cimas ajustada al tamaño de las copas. Con inventario de campo se puede calibrar la ventana: en una zona de prueba, una ventana variable `3 + 0,1·h` acertó el 86 % de los árboles con una precisión del 76 %.

Conviene saber que todos se deducen de que la segmentación trabaja sobre el CHM y no sobre los puntos. Solo ve lo que asoma por arriba, de modo que los árboles dominados bajo otros no aparecen, y en masas cerradas de frondosas varias copas se funden en una. Las copas con varias cimas se parten en dos si la ventana es pequeña, y dos árboles pequeños se funden en uno si es grande, por lo que no hay una ventana buena para todo y se prueba en una unidad de muestreo con árboles contados. La vegetación arbustiva alta se detecta como árboles bajos, y se corrige subiendo la altura mínima (`hmin`) o filtrando después por altura y por área de copa. El CHM debe proceder de un MDT correcto, ya que un error de suelo de decímetros desplaza todas las alturas. Y las alturas son las del CHM (máximo de la celda), algo menores, por tanto, que la altura real del árbol, sobre todo con celdas gruesas.

##### Enlace con los volúmenes

Los árboles, las cimas y las copas comparten el número `id` (campo `TREEID` en las capas). Para el volumen de cada copa se usa la capa de copas como zonas de *Volumen sobre MDT* (apartado 8.3), y la tabla de volúmenes lleva ese mismo `TREEID`, por el que se une a la de árboles. Un árbol sin polígono de copa (por tener menos de tres celdas) no aparece en la capa de copas, pero sí en la tabla de árboles.

#### Segmentar con puntos

La segmentación sobre el CHM no ve los árboles que quedan bajo otros, porque el CHM solo guarda la altura máxima de cada celda. Esta herramienta trabaja directamente con los puntos, de arriba abajo, en la línea de la de Li, Guo, Jakubowski y Kelly (2012): los puntos de más de la altura mínima se recorren del más alto al más bajo. Un punto que tiene cerca, a menos de la separación, puntos que ya son de un árbol se une al del más cercano (la separación es 1,5 m por debajo de la altura Zu, 15 m por defecto, y 2 m por encima, porque las copas altas son más anchas y están más separadas). Si no tiene ninguno, pero sí alguno a menos del radio de unión, se une al más cercano igualmente, para que una rama que sobresale no sea un árbol más. Si no, es la cima de un árbol nuevo. Los árboles de menos puntos de los pedidos se disuelven.

Es una reconstrucción a partir de la descripción general del método, no una transcripción, y no incluye las reglas de borde más finas del original. Por eso se contrastó con la implementación de lidR 4.2.3 (`li2012`), usada como caja negra y con los mismos parámetros, en la misma nube y con las mismas alturas (apartado de validación de la referencia de herramientas): con los parámetros por defecto, las 22 579 cimas que encuentra coinciden exactamente con cimas de lidR, que encuentra 296 más (el 1,3 %), casi todas de árboles pequeños de unas decenas de puntos, y el 99,5 % de los puntos va con el mismo árbol. Para comparar hay que desactivar el radio de unión (`--radius 0`) y los puntos mínimos (`--min-points 1`), que lidR no tiene, y lidR asigna también a un árbol los puntos por debajo de la altura mínima, que aquí quedan sin árbol.

La nube se corta en teselas con margen (250 y 25 m). Cada árbol se numera por la posición de su cima en una retícula de 1 m, de modo que dos teselas que ven el mismo árbol lo numeran igual y no queda un árbol partido por el borde de una tesela. Se escribe la nube con el atributo `treeID` (el mismo que escribe *Segmentar con CHM*, de modo que se puede ver en el visor, colorear por árbol y editar), la capa de cimas y una tabla con la elevación y la altura de cada cima. En una nube densa (cientos de puntos por metro cuadrado) conviene adelgazarla antes, porque el recorrido mira los vecinos de cada punto. En la línea de comandos: `hipso trees3d nube.laz --dtm mdt.tif --class '~2'`.

Sobre una nube aérea de unos 4 puntos/m² de un bosque de coníferas (CapitolForest, 120 ha), con los parámetros por defecto y el radio de unión, encuentra 11 106 árboles frente a 9 975 del CHM suavizado con la misma extensión, en menos de dos segundos. Esa es una comprobación de orden de magnitud: sin un inventario de campo no se sabe cuál de los dos se acerca más a la realidad.

#### Métricas por árbol

Con los puntos de cada árbol (el atributo `treeID`), se miden por árbol:

- La **altura**: la del punto más alto sobre el suelo.
- La **base de la copa**: al bajar desde la cima, la copa acaba donde el salto vertical entre dos puntos consecutivos del árbol supera el salto que se pida (2 m por defecto). Los puntos por debajo de la altura mínima de copa (1,3 m) no cuentan. Es una definición sencilla y propia: con nubes dispersas conviene un salto mayor, para no cortar la copa en un hueco entre ramas, y con nubes muy densas uno menor. Si no hay salto, la base es el punto más bajo por encima de esa altura.
- La **longitud de la copa** (altura menos base) y la **proporción de copa** (longitud entre altura).
- La **superficie y el radio de la copa**: el área de la envolvente convexa en planta de los puntos de la copa, y el radio del círculo de esa área.
- El **volumen de la copa** de dos maneras: el de la envolvente convexa, y el de la forma alfa tridimensional (Edelsbrunner y Mücke, 1994), que sigue el contorno real de la copa y deja fuera los huecos entre ramas. También se da la superficie de la forma alfa. La forma alfa suma los tetraedros de la triangulación de Delaunay en 3D (Bowyer, 1981; Watson, 1981) cuya esfera circunscrita tiene un radio menor que el radio alfa (2 m por defecto): un radio pequeño sigue de cerca el contorno y uno muy grande es la envolvente convexa. El radio adecuado depende de la densidad: debe ser mayor que la separación entre puntos, o la copa se rompe en islas.

Para que el cálculo sea rápido, una copa de más de 2 500 puntos se reduce a un punto por vóxel antes de triangularla, lo que acorta algo la envolvente. Los árboles con menos de 20 puntos no se miden. Los puntos de todos los árboles se guardan en memoria mientras se leen (24 bytes por punto de árbol), así que una zona muy grande se divide en hojas. Se escriben una tabla (`…_metricas_arboles.csv`), la capa de cimas con las mismas columnas y la receta de la medida (`…_receta.json`). La tabla es la que usan *Extraer muestras* y *Métricas por celda* para resumir los árboles de cada unidad (opción `--trees`), de modo que sus métricas entran en *Modelos de transición*. Con `--same-as SALIDA` se miden los árboles con las mismas clases que otra salida de métricas. En la línea de comandos: `hipso tree-metrics nube_con_treeid.laz --dtm mdt.tif --alpha 2`. La tabla incluye el DAP (diámetro a 1,3 m): se ajusta un círculo por mínimos cuadrados a los puntos del árbol entre 1,2 y 1,4 m de altura, quitando los que se alejan de él, y solo se da si hay al menos 12 puntos, el radio queda entre 2 y 60 cm y los puntos rodean el tronco (ningún hueco de más de 200°); si no, la casilla queda vacía (en un shapefile, 0). En una nube aérea casi nunca hay DAP. Con `--dim` se indica otro atributo adicional que numere los individuos, por ejemplo el de un segmentador externo; por defecto es `treeID`.

#### Análisis por objetos

Agrupa las celdas de varias capas en objetos (unidades de gestión, copas de árboles concretos, tejados, manchas de vegetación arbustiva), los describe con atributos y, si se desea, les asigna una clase. Es el análisis de imagen orientado a objetos (OBIA) aplicado a productos LiDAR: en lugar de clasificar cada celda por separado, se clasifican objetos homogéneos, con su tamaño, su forma y las estadísticas de cada capa. El proceso se compone de seis fases.

Las capas de entrada son un CHM (obligatorio, el primero) y, opcionalmente, más rásteres que coincidan con él celda a celda (mismo origen, tamaño de celda y dimensiones; si no coinciden, la herramienta lo dice y se igualan antes con *Ráster → Igualar rásteres*). De la nube cargada pueden salir además, en una sola lectura, la intensidad media, los retornos por pulso (alto bajo la copa, 1 en tejados y suelo desnudo), la proporción de suelo y la densidad de puntos. La rugosidad del CHM (desviación típica en una ventana) distingue una copa, cuya altura varía de celda a celda, de un tejado o un prado.

Los objetos se obtienen con dos métodos. La fusión de regiones (Baatz y Schäpe, 2000) parte de manchas de celdas casi iguales y fusiona, ronda a ronda, cada par de vecinas que son la mejor opción una de la otra, mientras el coste de fusionarlas (cuánto crece la heterogeneidad de valores y, si se pide, de forma) sea menor que la *escala* al cuadrado. Las capas se estandarizan, así que la escala no depende de las unidades. A mayor escala, objetos mayores (conviene probar entre 5 y 15). El peso de la forma (0 a 0,9) y la compacidad hacen, con valores altos, los objetos más redondeados y menos fieles al valor. Cada capa puede tener su peso (0 la deja fuera), y el resultado no depende del número de hilos. El método de rango de valores toma las celdas conexas cuyo CHM está entre dos valores (por ejemplo, todo lo que supera 2 m forma masas de vegetación arbórea). El objeto mínimo (en celdas) se fusiona con su vecino más similar (fusión) o se descarta (rango).

Los atributos de cada objeto son `area`, `perimetro`, `compacidad` (4π·área/perímetro²: un cuadrado vale 0,79), `alargamiento` (0 redondo, cerca de 1 una línea), el centroide `x`/`y` y, para cada capa, su `_media`, `_desv`, `_min` y `_max`.

La clasificación admite tres vías. Las reglas se escriben en un archivo de texto, una por línea (`vegetacion_arborea: chm_media >= 5 and area < 400`); vale la primera regla que cumple un objeto, y un objeto con un valor vacío no cumple condiciones sobre él. Agrupar por similitud no necesita reglas ni muestras: se indica cuántos estratos se quieren y los objetos se agrupan con k-means (Lloyd, 1982; arranque de Arthur y Vassilvitskii, 2007) a partir de la media de cada capa, el percentil 95 de la altura y la cobertura de la vegetación, estandarizados y con más peso para los objetos grandes; el estrato 1 es el más bajo, y con una semilla fija el resultado se repite. Las muestras son una capa de polígonos con un campo que nombra la clase (se crea con *Vectorial → Nueva capa* de polígonos), y un bosque aleatorio (Breiman, 2001; 100 árboles por defecto) aprende de los objetos que las muestras cubren (al menos la mitad de sus celdas). La exactitud se mide con los objetos que cada árbol no vio durante el entrenamiento, y se da la exactitud global, el índice kappa (Congalton, 1991), la precisión del usuario y del productor de cada clase y los atributos que más pesan. También aquí, con semilla fija, el resultado se repite.

Los estratos homogéneos son opcionales y necesitan una clasificación. Los objetos vecinos de la misma clase se unen en un solo polígono, y las áreas menores que el *estrato mínimo* toman la clase del vecino con el que más lindan (las que no tienen vecino grande se quedan como están). Se obtiene el polígono de cada estrato, un ráster de estratos y una tabla resumen con, por clase, el número de áreas, la superficie en hectáreas, la media y la desviación del CHM y el coeficiente de variación (cuanto menor, más homogéneo). Si se indica un número de unidades de muestreo, se reparten entre los estratos por asignación de Neyman (1934): más unidades de muestreo a los estratos grandes y variables, con un mínimo de dos por estrato cuando alcanzan. La cobertura (`cobertura`, en %) es la proporción de celdas del objeto cuyo CHM llega a la altura indicada (2 m por defecto), y también se calculan `<capa>_p50` y `<capa>_p95` del CHM.

Las salidas son el ráster de números de objeto (`…_objetos.tif`, entero de 32 bits), los polígonos con sus atributos y, si hay clase, la clase y la confianza (la proporción de árboles que votan por ella), el ráster de clases (`…_clases.tif`) y la tabla CSV. Los polígonos son el contorno exacto de las celdas, con huecos y sin superposiciones, y el área del polígono es la del objeto. *Simplificar* aligera los contornos con Douglas-Peucker, a costa de pequeños huecos entre vecinos. La casilla *GeoPackage* guarda además los polígonos de los objetos y de los estratos en un solo archivo (`….gpkg`, con las tablas `objetos` y `estratos`).

##### Rendimiento

Todas las fases son lineales en el número de celdas. En un equipo de pruebas, una hoja PNOA de 1 km² (CHM de 1 m, 11 millones de puntos, cuatro capas, clasificada por reglas) se procesó en menos de un segundo, y la segmentación de 20 millones de celdas sintéticas con ruido, en unos 2 s. La memoria crece con las celdas y con el número de manchas iniciales (un CHM ruidoso da más), y en rejillas de cientos de millones de celdas conviene empezar con una zona.

Los límites que conviene conocer son seis. La escala no se puede dar 'a ojo', porque depende del tamaño de celda y de la variabilidad de las capas; se prueba en una zona pequeña y se comprueba que el límite de los objetos sigue lo que se ve. Un CHM ruidoso (máximo por celda con pocos puntos) da muchas manchas pequeñas y objetos con bordes irregulares, y se corrige suavizando o usando el CHM *pit-free*. El coeficiente de variación no sirve con medias cercanas a cero (un estrato sin vegetación arbórea sale con un valor enorme), y en esos estratos hay que mirar la desviación; además, la asignación de Neyman usa la variabilidad del CHM, y si la variable que se va a estimar es otra (volumen, área basimétrica), conviene repartir con la variabilidad de esa variable en una prueba piloto (Cochran, 1977). La segmentación se hace con toda la rejilla en memoria, y todavía no hay proceso por teselas. Las muestras desbalanceadas (pocos objetos de una clase) bajan la exactitud de esa clase, y se recomienda dibujar un número similar de muestras por clase y de sitios distintos. Por último, las unidades: el área va en unidades de mapa al cuadrado y la escala en celdas por desviaciones típicas, no en metros.

#### Huecos del dosel

Un hueco es una mancha conectada (por las aristas de las celdas) en la que el CHM queda por debajo de una altura, que por defecto son 5 m. De cada hueco se guardan la superficie, el perímetro, un índice de forma (el perímetro entre el de un círculo de la misma superficie: 1 para un círculo, más cuanto más alargado o recortado), el diámetro del círculo equivalente, las alturas media, mínima y máxima del CHM dentro y el centro. Se descartan los menores que el área mínima y los mayores que la máxima, que son claros y no huecos.

Un hueco que toca el borde del ráster o una celda sin dato está cortado, y su tamaño real no se conoce. Se deja fuera salvo que se marque *Conservar los cortados por el borde*. Las celdas sin dato nunca cuentan como hueco. El resumen da la fracción del terreno con dato que son huecos y, aparte, la que son celdas bajas de cualquier tamaño (que incluye los claros grandes y las manchas menores que el área mínima), y los huecos por hectárea.

La altura que define el hueco depende del bosque: 2 m para ver los claros de un monte alto, 5 o 10 m en una masa joven o en una selva. Se guardan los polígonos (`…_huecos.gpkg`), la tabla y, si se pide, el ráster con el número de cada hueco. En la línea de comandos: `hipso canopy-gaps chm.tif --height 5 --min-area 10`.

#### Métricas de vóxeles

La nube se reparte en columnas de celdas (2 m por defecto) y, en cada una, en capas de altura sobre el suelo (1 m). De los puntos de cada vóxel salen, para cada columna, nueve métricas que se guardan como un ráster cada una (`…_voxeles_<métrica>.tif`):

| Métrica | Qué es |
|---|---|
| `puntos` | Los puntos de la columna. |
| `voxeles` | Los vóxeles con al menos tantos puntos como se pida (1 por defecto). |
| `volumen` | El volumen de esos vóxeles, en m³. |
| `relleno` | La proporción de las capas, hasta la más alta ocupada, que están ocupadas. |
| `hmax` | La altura del borde superior del vóxel ocupado más alto. |
| `hmedia` | La altura media de los vóxeles ocupados, en su centro. |
| `entropia` | La entropía de Shannon, −Σ p ln p, de la proporción de puntos de cada capa: la diversidad de alturas del follaje de MacArthur y MacArthur (1961). Vale 0 si todo está en una capa y crece con el número de capas y con lo repartidos que están los puntos. |
| `hueco` | La proporción de los puntos a menos de la altura de suelo (1 m), contados con su altura exacta: la fracción de huecos del dosel. |
| `lai` | El índice de área foliar efectivo, −ln(`hueco`) / k, con k el coeficiente de extinción (0,5 por defecto): la ley de extinción de la luz con retornos discretos, en la línea de MacArthur y Horn (1969) y de los modelos de LAI efectivo que comparan Richardson et al. (2009). |

Las tres últimas (entropía, fracción de huecos y LAI) son las mismas que las de estructura de *Métricas por celda* (apartado 7.5), con la misma altura de suelo por defecto; aquí salen además por vóxeles (capas de otro grosor, volumen, relleno y alturas). El LAI de retornos discretos supone que la proporción de pulsos que llega al suelo mide la luz que atraviesa el dosel, y depende del escáner, de la densidad y del ángulo de barrido. Sirve para comparar masas en un mismo vuelo, y no para dar un LAI absoluto sin calibrarlo con medidas de campo. Una columna sin ningún punto de suelo no tiene LAI (queda vacía). Un valor más alto de *Puntos por vóxel ocupado* limpia el ruido, a costa de dejar fuera el follaje escaso.

Los puntos se cuentan por teselas de 250 m, y la memoria es la de una tesela (columnas por capas), no la de la nube. Sin MDT, la nube debe traer alturas sobre el suelo (véase el apartado 7.1, *Alturas sobre suelo*). En la línea de comandos: `hipso voxel-metrics nube.laz --dtm mdt.tif --cell 2 --dz 1`. Esta herramienta da un ráster fino por métrica; para llevar las mismas métricas a un modelo de transición, con una columna por celda o por unidad de muestreo, se marca *Vóxeles* en *Opciones de métricas* de *Métricas por celda* y de *Extraer muestras*. Con `--same-as SALIDA` se miden con las mismas clases, retornos y parámetros de vóxel que otra salida de métricas, y se escribe la receta junto a los rásteres (`<salida>_receta.json`). Si la nube no está normalizada y no se da MDT, las alturas son las cotas, casi todos los puntos quedan por encima de la altura máxima y se descartan; el informe cuenta cuántos y propone normalizar la nube (`hipso hag --replace-z`) o dar el MDT.

### 7.6 TLS

Las nubes de escáner terrestre describen cada tronco desde el suelo, de modo que lo que se mide es el individuo y no la masa.

#### Clasificar árboles y suelo

Una nube de escáner terrestre mezcla el suelo, los troncos, las ramas y un mar de hojas y matorral. Esta herramienta los separa en cuatro clases (suelo 2, ruido bajo el suelo 7, hoja o matorral 5 y madera 65) y deja en el atributo `altura` la altura de cada punto sobre el suelo, calculada contra una malla de suelo y sin modificar la Z.

Primero se descarta el ruido bajo: un punto es ruido si queda más de 0,5 m por debajo del suelo de sus vecinos. El suelo se halla después con la densificación progresiva de una red de triángulos (Axelsson, 2000), a partir de un candidato por celda de 10 cm, y se vuelca en una malla de 0,25 m. La madera se separa con dos pistas a la vez, porque ninguna basta sola. La forma local del entorno de cada punto (si los vecinos se alinean como una línea o una superficie, y no como una nube sin forma) confunde una ramilla fina con una hoja plana. Los caminos más cortos desde el suelo sobre un grafo de vecinos confunden una hoja densa con una rama. Un punto es madera cuando su forma es de madera y, además, muchos otros puntos dependen de él para llegar hasta el suelo, que es lo que ocurre en un tronco y en una rama y no en una hoja. Después la madera crece 3 cm para recoger los puntos que quedaron en su borde. A la que forma una pieza que abarca al menos 1 m de altura y cuyo eje local es vertical se le añade un margen que depende de su grosor: 6 cm para un brote fino y hasta 14 cm para un tronco grueso (el 80 % del radio del grupo de madera vertical, medido en losas de 20 cm). Un tronco escaneado desde varias estaciones, y más aún uno escaneado solo por fuera, deja alrededor un grosor de puntos que no se alinean como una línea, y sin ese paso la herramienta marcaba solo el núcleo de cada tronco y dejaba fuera casi la mitad de sus puntos. El margen crece con el grosor porque un margen único obligaba a elegir entre los troncos gruesos y los brotes finos. La altura mínima de la pieza evita que el matorral denso, que también tiene madera vertical, engorde y dé árboles falsos al separarlos. El caudal de caminos se calcula con el algoritmo de Dijkstra (1959).

El engorde puede fundir un brote fino con el tronco que tiene al lado, de modo que `tls-trees` no lo reconozca como árbol propio. Por eso, al terminar, la herramienta avisa de los brotes de 7 a 20 cm de diámetro a 1,30 m que quedan a menos de 30 cm de otro tronco, con su posición y su diámetro aproximado (ajustado con un círculo a la franja de 1,20 a 1,40 m). El aviso solo dice que el brote está en riesgo: la madera de esos puntos se marca igual, y el brote puede haberse separado bien. Los de menos de 7 cm no se avisan, porque a esa medida no se cuentan como árbol.

Las nubes que no caben en memoria se reparten en teselas de 30 m con un margen de 6 m, que se guardan en archivos temporales del disco y se procesan una a una; una nube de hasta 80 millones de puntos se procesa de una sola vez. El resultado no depende del número de hilos. Con teselas, lo que decide la clase de un punto cerca del borde de una tesela puede cambiar respecto a procesar la nube entera, y cambia en menos del 1 % de los puntos.

Con *Solo suelo* se omite la madera: sale el suelo, el ruido y la altura, y es la parte rápida del proceso. Si la nube ya trae una clase 2 fiable, *Respetar la clase 2* la conserva. En la línea de comandos: `hipso tls-classify nube.laz --voxel 0.02`.

Se ha comprobado con las 14 parcelas de SegmentedForests (Laino et al., 2025), segmentadas a mano en clases semánticas. De los puntos que se etiquetaron como tronco (las clases 3, 10, 13 y 23), la herramienta marca como madera entre el 77 y el 97 % en trece parcelas y el 63 % en la 2. La parcela 2 tiene troncos de más de un metro de diámetro, que se escanean solo por fuera, y su grosor de puntos supera lo que el engorde alcanza. Subir más el margen recuperaba hasta el 81 % de esa madera, pero hacía perder brotes de cepa de 8 y 12 cm, y troncos de 28 cm de la misma cepa; el margen elegido es el que mejora la madera de todas las parcelas sin perder ningún tronco de la parcela 4. Esa segmentación incluye en el suelo la hierba (la clase 1 es «suelo y vegetación del suelo»), de modo que la proporción de suelo manual que la herramienta marca como suelo no mide un error: la mediana de la altura de esos puntos sobre la malla de suelo es de 7 cm en la parcela 4.

#### Separar árboles

Parte de la nube clasificada y da a cada punto el número de su árbol en el atributo `treeID`, con 0 para lo que no es de ningún árbol. Para cada árbol escribe una capa con un punto en la base (`TreeID`, `X`, `Y`, `Z_SUELO`) y la tabla `DN_CM` (diámetro a 1,30 m), `ALTURA_M`, `DIAM_COPA` (diámetro de copa, por el casco cóncavo de los puntos del árbol), `PUNTOS` y `AVISOS`.

El procedimiento tiene cuatro pasos. Primero, la madera se reduce a un punto por vóxel (3 cm) y la hoja a uno por vóxel de 8 cm. Segundo, se buscan semillas en una franja (de 0,7 a 3,5 m): en cada nivel de 10 cm se ajustan círculos a los puntos de madera, por celdas de 4 m para que una escena con cientos de troncos no confunda a la búsqueda, y los círculos de niveles sucesivos se encadenan. Una cadena es un tronco si sus círculos son coherentes en posición y en radio. Tercero, se depuran las semillas: se unen los tramos de un mismo tronco que dejan un hueco (donde un matorral lo oculta), se descartan las cadenas duplicadas por niveles contiguos y las que rodean a otras (la unión de varios troncos de una cepa se ve como un círculo grande que no existe). Cuarto, cada punto va al árbol de la semilla a la que llega por el camino más barato. Es un reparto de abajo arriba por la madera, de modo que una rama larga pertenece al árbol al que está unida y no al que queda más cerca. Ese reparto se agota a pocos metros de la última madera, porque pasar de hoja a hoja cuesta veinte veces más que pasar de madera a madera, y sin más pasos la copa alta quedaba sin árbol (en una parcela de 35 000 puntos por metro cuadrado, el 93 % de lo que está a más de 15 m). Por eso hay un quinto paso: cada punto de hoja que sigue sin árbol toma el del punto con árbol más cercano, por un grafo de vecinos con aristas de hasta 1 m, hasta una distancia de 6 m (*Alcance de la copa sin tronco*; con 0 se desactiva). La madera suelta no se reparte así, porque es de otro tronco o es ruido y rompería el esqueleto del árbol al que se atribuyera. Con este paso, el 98,7 % de los puntos que no son suelo tiene árbol, y el 92 % de los que están a más de 15 m.

Dos troncos que son el mismo visto desde caras distintas se reúnen cuando, juntos, forman un círculo. Un árbol que toca el borde de la escena (el 5 % o más de sus celdas de 1 m limitan con una vacía) lleva el aviso `BORDE`, porque su altura y su copa están cortadas. Los árboles sin tronco en la franja (matorral y regenerado, de menos de unos 2 m) se numeran aparte y llevan `PEQUENO`; con *No numerar los árboles pequeños* se omiten.

Las nubes grandes se parten en teselas de 30 m con 12 m de margen, y las semillas de los márgenes se unen a las propias cuando distan menos de 1 m. Los números finales se dan por la X y luego por la Y de la semilla, y no dependen del orden de las teselas. En la línea de comandos: `hipso tls-trees nube_clases.laz`.

En la parcela 4 de SegmentedForests, la segmentación manual señala 122 troncos a 1,30 m, y la herramienta siembra una semilla a menos de 0,5 m de 121. Siembra además 33 semillas sin tronco manual cerca, y 25 de ellas llevan el aviso `PEQUENO`. En una ventana de monte bajo de eucalipto con 14 troncos de cuatro cepas marcados a ojo a 1,30 m halla 12: faltan un brote de 6 cm, que no cuenta como árbol, y uno de 8 cm pegado a otro de 12 cm, que `tls-classify` incluye en su aviso de brotes en riesgo.

#### Cubicar árboles

Mide cada árbol de una nube con `treeID`. Del grupo de madera de cada árbol saca un esqueleto: un nodo por anillo de puntos a igual distancia de la base, unidos por los caminos más cortos, con el tronco como eje 1 y cada rama como un eje de orden superior. A cada nodo le da un radio, medido donde hay puntos, alisado para que no engorde hacia la punta y deducido donde no hay medida. El volumen es la suma de los cilindros del modelo. Para el tronco se calcula también por trozas con la fórmula de Smalian, V = (A₁ + A₂)/2 · L, desde la altura de la base (10 cm) hasta el diámetro en punta delgada (7 cm). Un tronco que se midió solo en su parte baja se completa hasta la cima con la curva de perfil de Kozak, Munro y Smith (1969), que vale cero en la punta.

Por cada árbol salen `DN_CM` (diámetro a 1,30 m) y `H_DN` (la altura a la que se midió, que se desplaza si el tronco se ensancha en la base), `ALTURA_M`, `VOL_TOTAL`, `VOL_FUSTE` (el fuste hasta el diámetro en punta), `VOL_RAMAS`, `VOL_GRUESO` (la madera de al menos 7 cm), `VOL_MEDIDO` y `PCT_MEDIDO` (cuánto del volumen se midió y cuánto se estimó), `H_MEDIDA` (hasta dónde se ve el tronco), `N_RAMAS`, `N_TROZAS`, `AB_M2` (área basimétrica), `INCLIN`, `CEPA`, `BROTES`, `H_BIF`, `PUNTOS` y `AVISOS`. El archivo `…_trozas.csv` recoge cada troza del tronco y de las ramas.

##### Cepas y troncos bifurcados

La regla para los troncos múltiples es la altura del diámetro (1,30 m). Si dos troncos están separados a 1,30 m, son brotes de una cepa (eucalipto, chirpial): cada uno es un árbol, con su diámetro a 1,30 m y su volumen, y comparten el número de cepa `CEPA`, y `BROTES` cuenta cuántos tiene. Si a 1,30 m son uno y se bifurcan por encima, es un árbol bifurcado con la altura de la bifurcación en `H_BIF`. Lo que está por debajo de la bifurcación, la base común de la cepa, se reparte entre los brotes en proporción al cuadrado del diámetro de cada uno. Los avisos `BIFURCADO` y `BROTE` marcan unos y otros.

##### Avisos y límites

`AVISOS` lleva, separados, los motivos por los que una cifra merece una segunda mirada: `BORDE` (árbol cortado por el borde de la escena), `PEQUENO` (sin tronco en la franja), `ESTIMADO` (volumen estimado en buena parte), `SIN_MEDIDA` (no se midió el diámetro), `BASE_ANCHA` (contrafuertes o base muy ensanchada: el diámetro a 1,30 m no es fiable), `SUELO_SUPUESTO`, `BIFURCADO`, `BROTE` y `DN_DESPLAZADO`. Tras cada ejecución, el informe resume cuántos árboles tiene cada aviso.

Hay límites que conviene conocer. Con mucho matorral en una cepa, la base común se estima y no se mide. El volumen de las ramas finas es una estimación: el escáner no ve lo que oculta el follaje. Un tronco visto desde un solo lado se mide peor que uno rodeado de escaneos. Un poste o un objeto vertical puede salir como un tronco. Y todo lo que hay por debajo de 7 cm de diámetro cuenta como madera fina, no como fuste.

##### Troncos y ramas clasificados

Con *Guardar la nube con troncos (clase 64) y ramas (clase 65)* (o `--stem-classes` en la consola) se escribe una nube con el tronco de cada árbol en la clase 64 y el resto de su madera en la 65, para editar a mano en el visor. Con *Guardar ejes y cilindros* (`--axes`) salen el esqueleto como líneas 3D y los cilindros del modelo, y con *Guardar nube del modelo* (`--model-cloud`), puntos cada 2 cm sobre los cilindros, que sirven para comparar el modelo con la nube. Si la nube es un solo árbol suelto, `--single` evita exigir el `treeID`.

Las tres herramientas se encadenan en el flujo de ejemplo *Inventario TLS* (clasificar, numerar y cubicar), que se abre desde *Flujos*. En la línea de comandos: `hipso tls-volume nube_arboles.laz --csv`.

Con esto se cierra el capítulo de procesos. El hilo común de todas las herramientas es el mismo: leer la nube como un flujo, producir un archivo nuevo junto al original y dejar en el informe la cifra que permite juzgar si el resultado es fiable.

### 7.7 Infraestructuras

Este grupo reúne las herramientas que parten de una nube ya clasificada para vigilar una obra lineal.

#### Corredores eléctricos

Esta herramienta no clasifica: mide el peligro de la vegetación sobre una línea eléctrica que ya tiene los cables (clase 14) y los postes (clase 15) clasificados. Quién es cable y quién es poste lo decide la clasificación (Clasificar → *Cables y postes*), y la herramienta lee esas clases sin repetir esa búsqueda. Reconstruye cada conductor con los puntos de cable que se tocan (a menos de 2,5 m). Los conductores que corren en paralelo a menos de esa distancia (las fases de una línea, a uno o tres metros entre sí) quedan en el mismo grupo de puntos, y se separan siguiéndolos de tramo en tramo por su posición lateral y su altura (a más de 1 m uno de otro son distintos); cada uno se traza con la altura y el desplazamiento medianos cada 2 m a lo largo de su dirección. Los huecos de hasta 30 m sin puntos se rellenan con la parábola ajustada a los puntos de los lados, que sigue la catenaria en lugar de cortarla en línea recta. Los postes son los grupos de puntos de clase 15 de al menos 6 m de alto, y los vanos de un conductor son los tramos entre los postes que están a su lado (hasta 8 m).

Después recorre la vegetación (clases 3, 4 y 5) a menos de 30 m de un conductor, mide su altura sobre el MDT y agrupa los puntos en celdas de 3 m. Una celda es un riesgo por invasión si algún punto está a menos de la distancia de seguridad (3 m por defecto) del conductor, y un riesgo por caída si su altura más un margen (1 m) alcanza la posición horizontal del conductor. Salen los conductores (polilíneas 3D), los postes, los puntos de riesgo y dos tablas: el informe por vano (longitud, flecha, celdas en riesgo, distancia mínima y altura máxima de lo que está en riesgo) y la lista de riesgos. **La distancia de seguridad depende de la tensión y de la normativa que se aplique, y debe ajustarse a cada caso.**

El resultado vale lo que valga la clasificación de cables y postes. Los clasificadores automáticos confunden las copas de los árboles con cables, y en nubes de baja densidad (PNOA) los cables apenas tienen puntos. Por ese motivo se descartan los conductores de menos de 25 m y los postes de menos de 6 m o más anchos de 8 m, y la herramienta se niega (y lo dice) si todo lo que hay es ruido de ese tipo. Se ha comprobado con una línea sintética (conductores, huecos, postes y árboles de riesgo conocidos) y se ha ejecutado sobre una tira real de 290 puntos/m² (una línea con cinco o seis conductores): saca nueve trazos de conductor, con flechas de 0,6 a 1,7 m en vanos de 50 m, y la distancia a la vegetación de cada vano; no se ha comprobado cuánto se ajusta cada trazo a los puntos. Con el inventario de apoyos de una línea real (nueve apeos) solo se pudo comprobar dos con la nube del dron, porque los otros siete quedan fuera de ella; con las hojas del PNOA de la zona (12 puntos/m²) sí caen los nueve. La clasificación de postes encuentra los dos (el centro de los puntos de poste queda a 1,8 y 2,0 m de cada apeo) y no marca ninguna torre más; el corredor reconoce uno, porque el otro no tiene ningún cable clasificado cerca y un poste solo cuenta si hay un conductor a menos de 8 m, y los conductores salen en trozos de unos 100 m de los 400 m entre apoyos, porque la nube solo trae cables en algunos tramos. Sobre las hojas del PNOA, con la clasificación del proveedor, el corredor reconoce ocho de los nueve apeos (a 1,1 a 4,3 m) sin ninguna torre de más, con 33 trazos de conductor para una línea de unos tres kilómetros; con la clasificación de HIPSO reconoce cinco. **No se ha contrastado con medidas de campo de las distancias ni de la flecha**, así que los números de peligro son los de la geometría de la nube y no los de una inspección. Los cortes por huecos de más de 30 m se avisan, puesto que ahí no se ha medido nada.

## 8. Ráster

Las herramientas de ráster tratan imágenes y modelos que ya están en celdas: se pueden componer, medir con índices, igualar entre sí, unir en mosaicos, transformar y, si son modelos de elevaciones, analizar. El capítulo sigue los grupos de la familia *Ráster* (apartado 4.7), con un título por herramienta; el de aprendizaje automático es el último apartado (8.4). Su punto común es que leen por ventana y escriben por franjas comprimidas, de manera que el tamaño de la imagen apenas condiciona la memoria necesaria.

### 8.1 Imagen

El grupo *Imagen* trabaja con las bandas: cómo se combinan en pantalla, qué índices se derivan de ellas y cómo se juntan o se ajustan entre sí varios rásteres.

#### Composición de bandas

Permite color natural, falso color infrarrojo y otras combinaciones, con estirado del contraste, brillo y gamma. El estirado puede ser sin estirar, mínimo–máximo, percentiles 2–98 %, ±2 desviaciones, ecualizado o cortes manuales: se escriben el valor mínimo y el máximo que se pintan (los mismos para las tres bandas; por ejemplo, de 0 a 3000 en una reflectancia de Sentinel-2) y lo que queda fuera se satura. Al elegirlos parten de los límites que se estaban usando.

El estirado *Ecualizado* da a cada celda el tono que corresponde a su posición entre los valores ordenados de la banda (la ecualización del histograma), con lo que los intervalos más poblados reciben más tonos y el contraste aumenta precisamente donde hay más datos. A cambio, las diferencias de tono dejan de ser proporcionales a las diferencias de valor, por lo que sirve para ver y no para comparar magnitudes. Los rásteres de una banda tienen la misma opción en la casilla *Ecualizar* de su simbología. El *Balance de blancos* sigue la hipótesis del mundo gris, según la cual la media de una escena es neutra, y desplaza el blanco de cada canal hasta que las tres medias coinciden. La hipótesis falla cuando un color domina realmente la imagen (una masa forestal continua, por ejemplo), y en ese caso conviene dejarlo desmarcado.

#### Índices espectrales

Están disponibles NDVI (Rouse et al., 1974), GNDVI (Gitelson et al., 1996), NDWI (McFeeters, 1996), EVI (Huete et al., 2002), SAVI (Huete, 1988), NDMI (Gao, 1996), NBR (Key y Benson, 2006), VARI (Gitelson et al., 2002), ExG (Woebbecke et al., 1995) o una expresión propia con `B1…Bn` o `RED`, `GREEN`, `BLUE`, `NIR`, `SWIR1`, `SWIR2`. El índice sale como capa ráster y se guarda en GeoTIFF. La elección depende de lo que se quiera medir. NDVI y GNDVI sirven para vigor y cobertura verde (el NDVI se satura con vegetación muy densa, y el GNDVI es más sensible a la clorofila). SAVI es preferible cuando el suelo desnudo pesa, y EVI en vegetación densa. NDWI y NDMI se usan para agua y humedad de la vegetación, y NBR para zonas quemadas. VARI y ExG funcionan con imágenes solo RGB (ortofotos), sin infrarrojo, aunque con menos fiabilidad.

#### Mosaico

Une rásteres con el mismo número de bandas. Donde se solapan se elige qué hacer: *primero*, *último*, *media*, *mínimo*, *máximo*, *mediana*, *suma* o *número de capas*. También se fijan la zona que cubre (unión, intersección o la del primero), el remuestreo (vecino, bilineal, media, cúbico o moda), el tipo de dato, el tamaño de píxel y el valor de 'sin datos'.

Estas herramientas leen las imágenes por ventana y escriben un Cloud Optimized GeoTIFF (teselas de 512 × 512, vistas reducidas hasta caber en una tesela y todos los directorios al principio), por lo que se pueden unir imágenes de varios gigabytes con poca memoria y el resultado se abre al instante en QGIS o en un visor web. La compresión es JPEG (calidad 90, YCbCr, como las ortofotos del PNOA) para las imágenes de 8 bits y tres bandas, y deflate (sin pérdida) para todo lo demás (bandas de satélite, clases, alturas); en la línea de comandos se elige con `--compress deflate|jpeg` y `--quality`. Como referencia, el mosaico de tres hojas de ortofoto PNOA de 0,25 m (1,7 GB) ocupa 2,4 GB en JPEG frente a 14,7 GB sin pérdida, y sus colores difieren de los originales en menos de medio nivel sobre 255. Todos los rásteres deben estar en el mismo sistema de coordenadas, porque no se reproyecta.

#### Mosaico virtual

Escribe un mosaico virtual en el formato VRT de GDAL, que leen también QGIS y las demás herramientas basadas en esa biblioteca. A diferencia de *Mosaico*, no genera píxeles, sino que anota en un texto qué rectángulo de cada archivo ocupa cada rectángulo del conjunto. De ahí se derivan sus ventajas (es inmediato y no duplica datos) y sus condiciones. Todos los rásteres deben estar en el mismo sistema de coordenadas, ninguno puede ser a su vez un VRT y, si los originales se mueven o se borran, el mosaico deja de abrirse. Cuando los originales están en la carpeta del `.vrt` o por debajo, las rutas se escriben relativas, de modo que la carpeta se puede mover entera. Si las resoluciones difieren, cada celda toma la más cercana. Para elegir otra regla de solape o de remuestreo, o para entregar un archivo autónomo, corresponde usar *Mosaico*.

#### Crear multibanda

Apila en una sola imagen las bandas de varios rásteres, en el orden de la lista (por ejemplo, R, G, B y NIR sueltos). En *Bandas* se eligen las de cada ráster (por ejemplo `1,3`), y vacío significa todas. Admite hasta 64 bandas.

#### Igualar rásteres

Pone varios rásteres sobre las celdas de uno de referencia (mismo sistema de coordenadas, origen, tamaño de celda y dimensiones) para que coincidan celda a celda y se puedan apilar o usar juntos, por ejemplo en el análisis por objetos. Es una sola operación que **reproyecta, ajusta la extensión y remuestrea**: si un ráster está en otro sistema de coordenadas se reproyecta al de la referencia, se recorta o se amplía (con celdas sin datos) a la extensión de la referencia, y sus valores se calculan en las celdas de la referencia. Cada ráster da un archivo nuevo `<nombre>_alineado.tif`, y el original no se toca. La lista muestra la celda, el tamaño y el sistema de coordenadas de cada ráster y avisa de qué se hará con él. Por la línea de comandos es `hipso align referencia.tif ráster.tif…`, y `hipso reproject ráster.tif -o salida.tif --reference referencia.tif` hace lo mismo con un solo ráster.

El **remuestreo** es *automático* por defecto, y la ventana explica cada método al elegirlo:

- *Automático*: si el ráster es de clases o identificadores (de 8 bits, o de números enteros guardados en decimales) conserva los valores (vecino más cercano, o moda si se reduce la resolución); si no, usa la media cuando las celdas de salida son mayores que las de entrada y bilineal en los demás casos. Los enteros de 16 bits se consideran medidas (así vienen, por ejemplo, los modelos SRTM) y se interpolan, puesto que tomar la celda más cercana los dejaría escalonados. Un ráster de clases de 16 bits exige, por tanto, elegir expresamente *Vecino más cercano*.
- *Vecino más cercano*: copia el valor de la celda más cercana, sin inventar valores. Es el que hay que usar con clases, identificadores y máscaras, y el más rápido; en imágenes continuas deja bordes escalonados.
- *Bilineal*: pondera las cuatro celdas vecinas. Es suave y no se pasa de los valores originales; es lo habitual para modelos de elevaciones, temperaturas o índices cuando la celda de salida es igual o mayor que la de entrada.
- *Cúbico*: ajusta una curva (convolución cúbica de Keys, con a = −0,5) por las 16 celdas vecinas. Conserva mejor el detalle al ampliar o girar una imagen, pero puede rebasar ligeramente los valores máximos y mínimos. Es para fotografías e imágenes, no para clases.
- *Media*: promedia todas las celdas de entrada bajo la de salida. Es el que hay que usar al reducir la resolución de datos continuos, porque no pierde información ni crea aliasing; con celdas más pequeñas equivale al vecino más cercano.
- *Moda*: el valor más frecuente bajo la celda de salida; es la «media» de las clases y sirve para reducir la resolución de un ráster de clases.

Cuando los sistemas son distintos, la transformación se calcula exacta en una malla de puntos y se interpola entre ellos, y la malla se afina hasta que el error es menor que una décima de celda de la entrada. Las celdas que el ráster no cubre quedan sin datos, y el valor de «sin datos» de la salida se elige en la ventana. El trabajo se hace por franjas de filas, sin cargar el ráster entero, con todos los núcleos.

### 8.2 Geoprocesos

El grupo *Geoprocesos* actúa sobre los valores y la geometría de los rásteres. Cada herramienta abre su propia ventana, escribe un archivo nuevo y tiene su orden equivalente en la línea de comandos.

#### Reproyectar

Funciona tanto en nubes de puntos (LAS y LAZ) como en rásteres y capas vectoriales, y es capaz de pasar a otro sistema de coordenadas y, si se pide, cambia también la referencia vertical de las alturas. Se añaden los archivos (o se toman de las capas cargadas), se escribe el EPSG de destino y, cuando el archivo no declara el suyo, el de origen. Las alturas se tratan aparte porque son una operación distinta de la horizontal: pasar de alturas elipsoidales (las que da el GNSS) a ortométricas (las que miden las cotas) exige un modelo de geoide, y mezclar unas con otras produce errores de decenas de metros (en Madrid, la diferencia es de unos 51 m). Por eso las alturas solo cambian cuando se elige una *altura de salida*, que puede ser elipsoidal o un código EPSG vertical (5782 para las alturas ortométricas de la Península, 9398 para las de Canarias, 3855 para EGM2008). La *altura de entrada* se toma del propio archivo si la declara; si no la declara y se pide un cambio, la herramienta se niega y pide indicarla, porque no puede adivinarse. Las nubes y los rásteres de salida llevan escrita la referencia vertical (clave 4096 de GeoTIFF), de modo que el camino de vuelta no necesita preguntar nada. Las cotas de un ráster se transforman celda a celda.

El **destino** puede darse de tres maneras: un *código EPSG*; el *sistema de un ráster* de referencia (se toma su EPSG, y los archivos conservan su extensión); o las *celdas de un ráster* de referencia, en cuyo caso los rásteres toman también su extensión, su origen y su celda y coinciden con él celda a celda (las nubes solo toman su sistema). Para los rásteres hay además el mismo *remuestreo* que en *Igualar rásteres*, con su ayuda, y la *celda del resultado*, que por defecto es la del original (o su equivalente en el sistema nuevo si las unidades cambian). La reproyección de rásteres es una sola pasada por franjas, que no depende del tamaño del ráster.

También reproyecta **capas vectoriales** (GeoPackage, shapefile, GeoJSON y KML): se transforman todos los vértices de cada elemento, se conservan los atributos y se escribe la capa en el mismo formato, y su sistema nuevo escrito. El destino puede ser WGS 84, ETRS89, ED50, Web Mercator (3857) o una zona UTM de ETRS89, WGS 84 o ED50; con otro, la herramienta lo dice y no escribe nada. Las alturas de una capa 3D se conservan en shapefile y GeoPackage y pasan a la referencia vertical elegida; un formato que no las guarda las descarta con un aviso, igual que un GeoJSON con alturas, que se lee solo en planta. Un KML solo puede estar en 4326. Si la capa no declara su sistema, hay que dar el de origen (`--from`).

La herramienta es estricta por defecto. Una transformación puede no hacerse con la mejor operación por tres motivos: no existe ajuste de datum entre los dos sistemas (solo se mueven las proyecciones), no hay modelo de geoide que cubra el punto (la altura se queda sin corregir) o la mejor operación necesita una rejilla que falta o que no cubre el punto, y se usa una menos precisa. Cada uno puede suponer metros de error, y por eso se rechaza con un error explícito, que dice cuál ha sido, en lugar de entregar un valor que parezca bueno. Las dos casillas finales de la ventana (en la línea de comandos, `--allow-ballpark` y `--allow-fallback`, o las variables `HIPSO_ALLOW_BALLPARK=YES` y `HIPSO_ONLY_BEST=NO`) aceptan las aproximaciones, y entonces el informe cuenta cuántos puntos pasaron por cada una. Las rejillas de España (ED50 a ETRS89 y los geoides EGM08-REDNAP de la Península y Canarias) van dentro del programa; las demás se buscan en la carpeta `HIPSO_GRID_DIR`, en `PROJ_DATA` y en `PROJ_LIB`, y con `HIPSO_NETWORK=ON` se descargan bajo demanda a la caché del usuario.

#### Calculadora

Calcula una expresión celda a celda sobre uno o varios rásteres, que se llaman `A`, `B`, `C`… en el orden de la lista (en la línea de comandos, con el nombre que se les dé: `NOMBRE=archivo.tif`). Una banda concreta es `A.2`, y un ráster solitario sin nombre tiene las bandas `B1`, `B2`… (por ejemplo, `(B4 - B3) / (B4 + B3)` es el NDVI de una imagen de cuatro bandas).

La expresión admite números, las operaciones `+ - * / % ^`, las comparaciones (`< <= > >= == !=`), `and`, `or`, `not` y las funciones `abs`, `sqrt`, `ln`, `log10`, `exp`, `pow`, `min`, `max`, `floor`, `ceil`, `round`, `sin`, `cos`, `tan`, `atan2`, `clamp`, `if` e `isnan`. Verdadero vale 1, falso vale 0, y cualquier valor distinto de 0 cuenta como verdadero. La precedencia es la habitual: `-2^2` es `-(2^2)`, `2^3^2` es `2^(3^2)`, y `not` se une como el signo menos, de modo que `not A > 0` es `(not A) > 0`.

Una celda vacía da un resultado vacío, salvo dentro de `isnan()`, y una división por cero también.

Para resumir una pila de rásteres (varios años de un MDT o un CHM, varias pasadas) hay funciones que toman los valores de la misma celda en cada ráster: `sum`, `mean`, `median`, `range` (máximo menos mínimo), `std` (desviación típica de población), `percentile(p, A, B, C…)` (el primer argumento es el percentil, de 0 a 100, y el cuantil se interpola entre los dos valores más próximos, como NumPy y R) y `count` (cuántos rásteres tienen valor en la celda). Como `min` y `max`, devuelven vacío si algún ráster tiene la celda vacía; con `nan` delante (`nanmean`, `nanmedian`, `nanrange`, `nanstd`, `nansum`, `nanpercentile`) omiten las vacías y calculan con las que tienen valor, y solo dan vacío si no queda ninguna. `count` siempre omite las vacías. Por ejemplo, la mediana de tres MDT ignorando los huecos es `nanmedian(A, B, C)`, y el rango de alturas de cinco fechas, `range(A, B, C, D, E)`. Se calculan por franjas, como el resto de la calculadora, así que la memoria no depende del tamaño de los rásteres. La ventana trae un menú de *Ejemplos* (diferencia, máscara, quitar los valores negativos, reescalar a 0–255, rellenar los vacíos de A con B y NDVI).

Admite **cualquier número de rásteres a la vez** (se han probado cuatro, con huecos y con celdas distintas, contra numpy: una celda vacía en cualquiera de ellos vacía el resultado de las ramas que la leen). Los rásteres deben tener las mismas celdas. Si no las tienen, se rechaza, salvo que se marque ponerlos sobre las del primero (`--align`, con el remuestreo que se elija); si están en otro sistema de coordenadas, se reproyectan al del primero en el mismo paso (apartado 8.1, *Igualar rásteres*). El resultado es decimal de 32 bits o entero de 8 o de 16 bits (`--dtype f32|u8|u16`), y con un ráster de clases conviene marcar la casilla que evita que las vistas reducidas promedien (`--nearest`).

La expresión se compila una vez y se evalúa por franjas de filas en paralelo, de modo que la memoria sigue a una franja y no al ráster, y un error de la expresión dice en qué columna está. Se escribe `…_calc.tif`. En la línea de comandos: `hipso calc "if(A > 0, A - B, 0)" A=chm_2020.tif B=chm_2015.tif`.

#### Cortar por máscara

Deja sin datos lo que queda fuera de una máscara y, si se quiere, corta el ráster a la caja de la máscara (`hipso clip-raster ráster.tif --mask máscara`). La máscara es una capa de polígonos (GeoPackage, shapefile, GeoJSON o KML), que se pasa al sistema del ráster si declara otro, o **un ráster**, en cuyo caso se conservan las celdas donde tiene datos distintos de cero (si está en otro sistema se transforma celda a celda, más despacio). Una celda se conserva si su centro cae dentro de un polígono, y las celdas son siempre las del ráster original: no se remuestrea nada. *Cortar el ráster a la caja de la máscara* ajusta el tamaño a celdas enteras del original, y *Conservar lo que queda fuera* invierte la máscara (no se corta en ese caso). El valor de las celdas vaciadas es el que declara el archivo o, si no declara ninguno, 0 en los rásteres enteros y −9999 en los decimales; se puede fijar a mano. Si la máscara no toca el ráster, la herramienta lo dice y recuerda comprobar que estén en el mismo sistema. Los rásteres de varias bandas se cortan completos, y conservan sus nombres de banda.

#### Reclasificar

Cambia los valores de una banda de un ráster según una tabla de reglas, y escribe un ráster nuevo `<nombre>_reclass.tif` (por la línea de comandos, `hipso reclass ráster.tif --rules "0..10 = 1; 10..25 = 2; >= 25 = 3"`). Cada regla es una línea (o se separan con `;`) con la forma *condición = resultado*. La condición es un valor (`3`), un intervalo con los dos extremos incluidos (`0..10` o `0 - 10`), una comparación (`< 0`, `<= 5`, `> 100`, `>= 100`) o `nodata` para las celdas vacías; el resultado es un número o `nodata`. **Si varias reglas valen para una celda, manda la primera.** `else = …` da el valor de las celdas que ninguna regla recoge; si no se escribe, la ventana pregunta qué hacer con ellas (conservan su valor, quedan vacías o pasan a un valor) y `--others` hace lo mismo por la línea de comandos. El botón *Ejemplos* trae las reglas más habituales (unir clases, pasar intervalos a clases, quitar negativos, una máscara 1/0, rellenar vacíos) y *Una regla por clase* escribe una regla `valor = valor` por cada clase que tiene el ráster, para cambiar solo las que se quiera.

El resultado usa el **tipo entero más pequeño** que cabe (8 bits si todos los valores son enteros entre 0 y 254, 16 bits hasta 65534, decimal en los demás casos), con 255, 65535 o −9999 como valor de «sin datos» según el tipo, y las vistas reducidas no promedian las clases. Si un valor de clase coincide con el de «sin datos» la herramienta se detiene y pide elegir otro. Se trabaja por franjas de filas.

#### Tamizar

`hipso sieve` elimina las manchas pequeñas de un ráster de clases: cada conjunto de celdas conexas del mismo valor y con menos celdas que `--threshold` toma el valor de su vecino mayor (con preferencia por los vecinos que no son pequeños, y con `--eight` se cuentan también las conexiones por esquina).

Contrastado con `gdal_sieve.py` (GDAL 3.13) sobre un MDT real de 501 × 501 celdas, *Tamizar* deja sin manchas menores que el umbral, como `gdal_sieve.py`, y da el mismo resultado salvo cuando una mancha pequeña toca vecinos de igual tamaño (el desempate es distinto) y en cadenas de manchas pequeñas, un 2,1 % de las celdas con 4 vecinos y un 0,24 % con 8.

#### Proximidad

`hipso proximity` calcula la distancia euclídea exacta de cada celda a la más próxima de las clases pedidas (`--values`, o toda celda distinta de cero), en unidades del mapa o en celdas, con un alcance máximo opcional.

Contrastada sobre el mismo MDT, es exacta y coincide con la transformada de distancia euclídea exacta de SciPy con una diferencia máxima de 8·10⁻⁶ (la de `gdal_proximity.py` es aproximada y se aparta hasta 0,39 m con celdas de 2 m).

#### Rellenar huecos

`hipso fill-nodata` rellena las celdas sin dato con la media ponderada por el inverso del cuadrado de la distancia de la celda con valor más cercana en cada una de las ocho direcciones, hasta `--max-distance` celdas, con `--smoothing` pasadas de suavizado sobre lo rellenado.

El relleno implementa exactamente su fórmula (media ponderada por el inverso del cuadrado de la distancia en ocho direcciones; coincide con una referencia independiente a 2·10⁻⁵) y no cambia ninguna celda con dato, pero no es el algoritmo de `gdal_fillnodata.py`, que rellena menos celdas y da valores distintos (media de 0,37 m y máximo de 6 m en huecos de un MDT de relieve variado).

#### Vectorizar

Convierte un ráster en polígonos. Forman un polígono las celdas contiguas que comparten una clase (el mismo valor entero, que es lo normal), que caen en un rango de valores (`--range desde,hasta`) o que están entre dos cortes (`--breaks 0,5,10`, con un polígono por intervalo). El contorno sigue los bordes de las celdas, o se simplifica con *Simplificar* (`--simplify`, en unidades del mapa; 0 conserva los escalones).

Cada polígono lleva `valor`, `area_m2` y `celdas`, y además `lim_inf` y `lim_sup` si se agrupa por rango o por cortes. *Celdas mínimas por polígono* descarta las manchas pequeñas, y *Las celdas se tocan también por las esquinas* (`--diagonal`) une las que solo se tocan en un vértice. El resultado es un GeoPackage (`…_poligonos.gpkg`).

Sirve para pasar a polígonos una clasificación, una máscara de agua o el resultado de la calculadora. En la línea de comandos: `hipso vectorize clases.tif --classes --min-cells 4`.

#### Rasterizar

*Rasterizar* convierte una capa vectorial en un GeoTIFF: cada celda recibe el valor del campo elegido del último elemento que la cubre, o 1 si no se indica campo. Las celdas se toman de un ráster de referencia (`--reference`) o de un tamaño de celda (`--cell`). Sirve para llevar rodales o parcelas a la calculadora ráster.

Como *Filtro focal* y *Tabular áreas*, abre la ventana que se genera a partir de la orden de la línea de comandos (`hipso rasterize`).

#### Densidad de núcleo

*Densidad de núcleo* (en *Ráster → Medir*, y `hipso kernel-density` en la línea de comandos) convierte una capa de puntos en un mapa de calor: cada punto reparte su peso en un disco de *Radio* con un núcleo que baja suavemente hasta cero en el borde, y el ráster suma lo que aporta cada uno. El *Núcleo* es cuártico por defecto (el habitual en los mapas de calor), y puede ser también triweight, Epanechnikov, triangular o uniforme; todos están normalizados para integrar 1 sobre el disco (Silverman, 1986). El valor de cada celda es el peso por unidad de área del mapa, de modo que la suma de las celdas por su superficie devuelve el número de puntos (o la suma de los pesos, si se elige un *Campo de peso*), salvo lo que cae fuera de la extensión. Esa es la diferencia con los mapas de calor que dan un valor relativo: aquí dos mapas de zonas distintas son comparables.

El *Radio* decide cuánto se alisa, y es la decisión que más pesa. Si se deja vacío, se usa la regla de Scott en dos dimensiones (Scott, 1992), `σ·n^(−1/6)`, con σ la media de las dispersiones robustas en x y en y; es un punto de partida, porque no sabe nada del fenómeno. La *Celda* es por defecto una décima parte del radio. La salida es un GeoTIFF (`<capa>_densidad.tif`) con la extensión de los puntos ampliada en un radio. Se admiten capas de puntos y también nubes LAS/LAZ: cada punto de la nube cuenta con peso 1, sin el ruido (clases 7 y 18) ni los puntos retenidos, y `--class` deja solo los de una clase (por ejemplo, la densidad de los puntos de edificio). Con una nube, todos los puntos se guardan en memoria antes de calcular.

Se contrastó con el mapa de calor de QGIS (núcleo cuártico, radio de 40 m, celda de 4 m): la forma del núcleo es la misma, y el valor de QGIS es el de HIPSO multiplicado por el radio al cuadrado, porque QGIS no divide por el área del disco. Esa relación varía alrededor de un 5 % de un punto a otro (1 570 a 1 675, frente a 1 600), porque las mallas no empiezan en el mismo sitio y los centros de celda caen en puntos distintos del núcleo.

#### Filtro focal

*Filtro focal* sustituye cada celda por la media, la mediana, el mínimo, el máximo, la suma, el rango, la desviación típica, la mayoría o un suavizado gaussiano de las celdas de una ventana a su alrededor (cuadrada o circular, de radio `--radius` en celdas); con `--min-valid` se deja vacía la celda que tiene menos vecinas con valor de las indicadas.

La orden es `hipso focal`.

#### Tabular áreas

*Tabular áreas* mide el área de cada clase de un ráster (`--values`) dentro de cada zona de otro, como tabla CSV.

La orden es `hipso tabulate`. Las estadísticas de un ráster (recuento, mínimo, máximo, media, desviación, mediana, percentiles e histograma) no tienen botón en este grupo: están en el EDA (capítulo 5), y la orden `hipso rstats` las escribe en un CSV (`--bins` intervalos).

### 8.3 Análisis del terreno

En el grupo *Análisis del terreno* de la familia *Ráster* cada producto tiene su entrada y su ventana, con sus propios valores y su ayuda. Las entradas siguen un orden que va del relieve (pendiente, orientación y sombreado) a la forma del terreno (curvaturas, rugosidad, TRI, TPI y *Crestas y drenaje*), la hidrología (profundidad de depresiones, acumulación de flujo, TWI, red de drenaje, subcuencas, *Zonas encharcadas* e *Inundación*), la visibilidad y las rutas (cuenca visual y *Ruta de menor coste*), el sol y el viento (*Radiación solar*, *Tejados solares* y *Exposición al viento*) y los volúmenes (*Volumen sobre MDT*, *Cubicación de pilas* y *Desmonte y terraplén*).

Todas las superficies se escriben como GeoTIFF, y las herramientas que miden (zonas encharcadas, inundación, volúmenes) escriben además capas y tablas. Los seis apartados siguientes son los seis menús.

#### Lo común a los productos derivados

Los productos derivados de un MDT (o de cualquier ráster de alturas) funcionan todos igual: se elige el MDT (un archivo o una capa ya cargada) y la salida, que es un GeoTIFF del mismo tamaño y con el mismo sistema de coordenadas. El ráster debe estar en un sistema métrico (UTM), y en grados el programa se niega a calcular. Las celdas sin dato siguen sin dato. Una celda del borde, o vecina de un hueco, no tiene la ventana de 3×3 completa, y por defecto queda sin dato: no se calcula con alturas que no existen, que es lo que hace `gdaldem` si no se le pide lo contrario. Dos opciones, explícitas, dan valor a esas celdas. *Repetir el borde* (`--edges repeat`) repite la fila y la columna extremas fuera del ráster, y deja sin dato las vecinas de un hueco. *Rellenar con la celda central* (`--edges center`) sustituye cualquier vecina que falte por la altura de la propia celda, con lo que aplana la superficie junto al borde y los huecos y subestima la pendiente allí. En el interior del ráster, lejos de bordes y huecos, las tres opciones dan exactamente el mismo resultado. Contrastado con `gdaldem slope` (GDAL 3.13) sobre un MDT de 501 × 501 celdas, la opción por defecto da las mismas celdas con valor y las mismas vacías que `gdaldem` sin opciones, con una diferencia máxima de 0,0014° (redondeo en coma flotante). Ninguna de las dos opciones de borde equivale a `-compute_edges` de `gdaldem`, que completa las celdas que faltan fuera del ráster extrapolando linealmente las alturas del borde (y trata de otro modo las cuatro esquinas); quien necesite exactamente eso debe usar `gdaldem`. Si las alturas no están en las unidades de la celda, el *factor Z* las corrige.

Todos los productos heredan los defectos del MDT: uno con terrazas, escalones entre hojas o ruido produce curvaturas y pendientes falsas, y la red de drenaje sale entrecortada. D8 reparte todo el flujo de una celda a una sola vecina, lo que da redes limpias pero no representa bien la dispersión en laderas llanas. Además, la mayoría de estos índices dependen de la resolución, y por eso hay que comparar siempre con la misma celda.

Todo se calcula con el ráster completo en memoria (unos 20 bytes por celda las derivadas y 35 la hidrología; un MDT de 25 millones de celdas tarda de 2 a 7 s), por filas en paralelo. Por la línea de comandos: `hipso terrain mdt.tif --product slope`, y `--help` lista los productos y sus parámetros (entre ellos `--edges nodata|repeat|center`).

#### Relieve

Pendiente, orientación y sombreado describen la inclinación del terreno y cómo recibe la luz.

| Producto | Qué es y cuándo sirve |
|---|---|
| Pendiente | Inclinación en grados o porcentaje (Horn, 1981; ventana de 3×3). Base de casi todo lo demás: accesos, erosión, tipos de estación |
| Orientación | Hacia dónde mira la ladera, en grados desde el norte; las celdas llanas quedan vacías. Solana y umbría |
| Sombreado | Iluminación 0–255 con la dirección y la altura de la luz que se elijan (315° y 45° por defecto). Sirve para ver el MDT y detectar defectos |
| Apertura positiva | Cuánto cielo ve la celda (Yokoyama et al., 2002): el promedio, en las direcciones, de 90° menos el ángulo del horizonte sobre la horizontal, hasta el radio. 90° en el llano, más en cumbres y lomas, menos en hondonadas. No depende de la luz, por lo que no deja zonas oscuras donde el sombreado las dejaría |
| Apertura negativa | Lo mismo sobre el terreno invertido: 90° más el ángulo del horizonte más bajo. Alta en vaguadas, hoyos y zanjas, baja en cumbres; sirve para ver cauces, caminos hundidos y huellas del pasado en un MDT de LiDAR |
| Factor de visión del cielo | La fracción de cielo visible (Zakšek et al., 2011): `1 − sen(ángulo del horizonte)` promediado en las direcciones, con el horizonte nunca por debajo de la horizontal. 1 con el cielo entero a la vista, hacia 0 en un barranco estrecho. En un bosque da, sobre el modelo de la superficie, una idea de la luz que llega al suelo |

El horizonte de cada celda se busca en 8 direcciones (16 o 32 si se piden) hasta el radio, que se elige en metros y suele ser de 20 a 100 veces la celda: un radio mayor ve horizontes más lejanos, pero tarda más, porque el coste crece con el radio dividido entre la celda. Un rayo se corta al salir del ráster o al llegar a una celda sin dato, y una celda sin ninguna dirección con datos queda vacía. En un MDT de 4 millones de celdas (0,5 m) con radio de 50 m tardan menos de un segundo, y funcionan también por franjas con rásteres mayores que la memoria.

#### Forma del terreno

Las curvaturas y los índices de rugosidad describen la forma local, *Crestas y drenaje* la convierte en líneas y la *Curva hipsométrica* resume cómo se reparte el área entre las cotas.

| Producto | Qué es y cuándo sirve |
|---|---|
| Curvatura en planta | Zevenbergen y Thorne (1987), en 1/m; positiva en cumbres, lomas y espolones, negativa en vaguadas. Indica si el agua converge o diverge |
| Curvatura de perfil | La misma formulación en el sentido de la pendiente: indica si el agua acelera o frena |
| Curvatura total | La curvatura de la superficie en conjunto, en 1/m |
| Rugosidad | Diferencia entre la celda más alta y la más baja de la ventana de 3×3 |
| Índice de rugosidad (TRI) | Media de las diferencias con las ocho vecinas (Wilson et al., 2007) |
| Posición topográfica (TPI) | Altura menos la media del círculo de radio dado (Weiss, 2001): positivo en lomas, negativo en vaguadas. Se calcula con sumas acumuladas por fila, así que un radio grande apenas cuesta más. El radio no se redondea a celdas: una celda cuenta si su centro está a esa distancia o menos (con 1,5 celdas son las ocho vecinas, como el TPI de GDAL). En el borde del ráster y junto a los huecos la celda queda sin valor, como en `gdaldem TPI`; con `--edges repeat` o `--edges center` se promedian las celdas que hay. El resultado depende del radio: conviene probarlo a varias escalas |

##### Crestas y drenaje

Traza las líneas de cresta o de drenaje de un MDT como líneas 3D. La red de drenaje son las celdas que recogen al menos una superficie mínima (1 000 m² por defecto), seguidas aguas abajo con las direcciones de flujo D8 del análisis hidrológico. Las crestas son el drenaje de la superficie invertida: lo que un cauce es para el terreno, una cresta lo es para su imagen invertida.

La red se corta en tramos, de una cabecera o una confluencia a la siguiente, y cada tramo es una línea con las cotas del MDT y los campos `ID`, `ORDEN`, `LONG` (m) y `PEND_MED` (pendiente media, en %). El orden es el de Strahler: las cabeceras son 1 y dos tramos del mismo orden que se juntan dan el siguiente.

Se ajustan la superficie mínima que recoge, la longitud mínima de un tramo y el suavizado (pasadas de Chaikin; 0 sigue las celdas). En una cresta o un cauce perfectamente llano, con cotas iguales a lo largo de la línea, el flujo se reparte por el centro y la línea sale en dos mitades que se tocan allí. El resultado es `…_crestas.gpkg` o `…_drenaje.gpkg`. En la línea de comandos: `hipso ridges mdt.tif --drainage --min-area 1000`.

##### Curva hipsométrica

Resume cómo se reparte la superficie entre las cotas de un MDT, de todo él o de cada polígono de una capa (un rodal, una cuenca, una finca). Para cada zona da la fracción del área que queda a cada altura o por encima de ella, con el eje de alturas dividido en el número de intervalos que se pida (100 por defecto), y la *integral hipsométrica* (Strahler, 1952), el área bajo la curva con los dos ejes llevados a 0–1, que se calcula como `(media − mínima) / (máxima − mínima)` (Pike y Wilson, 1971). Cerca de 1, casi toda la superficie está alta (una meseta joven); cerca de 0, está baja (un relieve muy erosionado); alrededor de 0,5, el reparto es uniforme.

| En la ventana | Opción | Qué hace |
|---|---|---|
| MDT | `INPUT` | El modelo del terreno. **Obligatorio.** |
| Polígonos (opcional) | `--zones` | Una curva por polígono; sin capa, una del MDT entero. Una celda cuenta en una zona cuando su centro está dentro del polígono. |
| Campo con el nombre de la zona | `--name-field` | Da nombre a cada zona; sin campo, su número. |
| Intervalos de altura | `--bins` | De 10 a 1 000 (100). |
| Factor Z | `--z-factor` | Multiplica las alturas cuando no están en metros. |

El resultado es una tabla CSV (`…_hipsometria`) con una fila por zona y punto de la curva (`Zona`, `Altura`, `Altura_rel`, `Area_rel_sobre` y `Area`), y el registro da, de cada zona, el área, las alturas mínima, máxima y media y la integral. Una zona llana no tiene integral. La orden es `hipso hypsometry`.

#### Hidrología

Todo parte del modelo rellenado y de las direcciones de flujo D8, y dos opciones cambian cómo: el reparto multidireccional del agua en *Acumulación de flujo* y el *Índice de humedad (TWI)*, y el desbaste de las depresiones antes de rellenar (apartado *Reparto del flujo y desbaste de depresiones*).

| Producto | Qué es y cuándo sirve |
|---|---|
| Profundidad de depresiones | Cuánto hay que rellenar cada depresión para que el agua salga del modelo (Priority-Flood, Barnes et al., 2014); sirve también para detectar defectos del MDT |
| Acumulación de flujo | Superficie (m²) que vierte a cada celda, con direcciones D8 (O'Callaghan y Mark, 1984) sobre el modelo ya rellenado, o con el reparto multidireccional de Freeman (1991) |
| Índice de humedad (TWI) | `ln(a / tan β)` (Beven y Kirkby, 1979): alto donde el agua se acumula y la pendiente es baja |
| Red de drenaje | Celdas por las que vierte al menos la superficie mínima indicada (en hectáreas) |
| Subcuencas | Cuenca de cada tramo de la red (de una cabecera o confluencia a la siguiente confluencia), numeradas desde 1 |
| MDT sin depresiones (desbaste) | El modelo con las depresiones de una celda desbastadas (Lindsay y Dhun, 2015; Lindsay, 2016) y las demás rellenadas: un MDT corregido para seguir el agua |
| Altura sobre el cauce (HAND) | Lo que sube cada celda sobre el cauce al que drena (Nobre et al., 2011): 0 en el cauce y, en la ladera, la diferencia de cota con la primera celda de la red a la que llega el agua siguiendo D8. Sirve para delimitar zonas de riesgo de inundación y de suelos que se anegan, que no se ven con la pendiente |

##### Reparto del flujo y desbaste de depresiones

Con D8 toda el agua de una celda baja por la vecina de mayor descenso: las redes salen limpias, pero en una ladera llana o convexa el agua no se dispersa y se junta en líneas que no son reales. Con *Flujo multidireccional (Freeman)* el agua baja por todas las vecinas más bajas, en proporción a su pendiente elevada al exponente (1,1 en Freeman, 1991); en las laderas se dispersa y en los valles se reúne. La superficie drenada así es la de una celda y todas sus vecinas más altas repartidas, de modo que toda la que entra en el ráster sale por su borde (se comprueba en las pruebas del programa). En el TWI, la superficie por metro de curva de nivel sale de ese reparto y la pendiente es la media de las de las vecinas más bajas ponderada igual (Quinn et al., 1991, ponderan por la longitud de contorno; aquí se pondera por la pendiente). La *Red de drenaje*, las *Subcuencas* y la *Altura sobre el cauce* siguen siempre las direcciones D8, aunque se pida el reparto multidireccional.

Rellenar todas las depresiones sube cada una hasta su borde, lo que cuelma un cauce que pasa bajo un puente, una alcantarilla o un terraplén mal clasificado en el LiDAR. Con *Desbastar las depresiones con salida cerca*, de cada depresión de una celda (rodeada de ocho celdas más altas) se busca el camino de menor coste hasta una celda más baja que ella o hasta el borde del mapa, donde el coste de pasar por una celda es lo que sube sobre la depresión, y se excava un canal por ese camino hasta la altura de la depresión (con un descenso mínimo para que el agua avance), sin subir ninguna celda. Es la idea de Lindsay y Dhun (2015) y de Lindsay (2016). Las depresiones que no tienen salida a menos de la *Longitud máxima*, o a las que solo se llega por terreno que habría que bajar más de la *Profundidad máxima*, se dejan y se rellenan después: por eso el resultado nunca tiene depresiones. Valores de partida: 5 m y 100 m, que conviene bajar en un MDT de ladera y subir en uno con terraplenes grandes.

Dos limitaciones. Solo se desbastan las depresiones de una celda, que son las más frecuentes en un MDT de LiDAR; las de fondo llano, de varias celdas iguales, las rellena la inundación como siempre. Y el borde del ráster cuenta como salida sin mirar su cota: una depresión cuya única salida cercana está en el borde puede excavar un canal hacia él, que la profundidad máxima limita. En la línea de comandos: `hipso terrain mdt.tif --product flow-accumulation --multidirectional --breach`, y con `--product breached` se escribe el MDT corregido.

##### Zonas encharcadas

Delimita dónde se queda el agua en un MDT. El modelo se rellena hasta que todas las depresiones drenan (Priority-Flood; Barnes et al., 2014), una celda está bajo el agua cuando la superficie rellena queda por encima del terreno más que la profundidad mínima, y las celdas que comparten un lado forman un charco. El MDT debe estar en un sistema métrico.

De cada charco se miden el área (`area_m2`), la profundidad máxima (`prof_max`) y la media (`prof_med`), el volumen (`vol_m3`), la cota a la que desborda (`cota_desb`), la superficie que vierte a él (`cuenca_m2`) y la pendiente media del terreno bajo él, en grados (`pend_med`).

Se elige el MDT y el tipo de terreno, que fija los valores de partida. *Nivelado (cultivo)* pide una profundidad mínima de 5 cm y un área mínima de 1 m². *Irregular (monte)* pide 15 cm, 4 m² y una pendiente media bajo el charco de 8° como máximo, porque un MDT de monte tiene hoyos que no son charcos. *A medida* deja todo libre.

Además se pueden descartar las balsas y las zanjas con un área máxima y una profundidad máxima. *Suavizar el MDT antes* (gauss, en metros; 0 es no suavizar) alisa el ruido de un MDT fotogramétrico o de pocos retornos, pero en un campo con caballones no conviene, porque borra las calles. Si el MDT no declara el valor de 'sin datos' y trae ceros, los toma por tal solo cuando cubren buena parte del modelo y los demás valores están bien por encima de 0 (`--nodata` lo fija).

Los resultados son el ráster de charcos (`…_charcos.tif`, con el número de cada charco), la profundidad del agua (`…_charcos_profundidad.tif`), y los polígonos (`…_charcos.gpkg`). En la línea de comandos: `hipso ponds mdt.tif --min-depth 0.05 --min-area 1`. Allí, `--method local` encuentra también los huecos que no son depresiones cerradas (el fondo de un surco bajo la cresta del modelo suavizado), con la pendiente y la superficie que vierte comprobadas celda a celda, y `--min-volume`, `--min-catchment` y `--max-slope` descartan charcos por volumen, por superficie que vierte y por pendiente.

En resumen, el resultado depende de los mínimos elegidos, y por eso conviene fijarlos con el tipo de terreno antes de medir.

##### Inundación

Simula el agua de uno o varios niveles sobre un MDT y da, por nivel, el área inundada, el volumen, la profundidad y el número de masas de agua. No inunda nivel a nivel: calcula una sola vez el nivel de agua más bajo con el que se alcanza cada celda desde el origen, con un relleno por prioridad que avanza por las celdas más bajas, y la celda toma el mayor entre el nivel que le llega y su propia cota. Una celda está inundada en un nivel cuando ese alcance no lo supera, y la profundidad es el nivel menos la cota. Una serie de niveles cuesta, por tanto, casi lo mismo que uno solo.

Con conectividad (lo normal) el agua solo llena lo que puede alcanzar desde el origen pasando por celdas que no superan el nivel, y un hoyo detrás de una loma queda seco. Con *Bañera: sin conectividad* se inunda todo lo que está por debajo del nivel, llegue el agua o no. Ese modelo enseña las depresiones del terreno, pero exagera una inundación real.

El origen del agua es uno o varios puntos (un río, una rotura, el mar; un `x y` por línea, con las coordenadas del mapa) o el borde del modelo (y las celdas vecinas a las vacías). Los niveles son uno solo o una serie `desde:hasta:paso` (hasta 1 000 niveles), medidos como cota, como altura sobre la celda más baja del modelo o como altura sobre el origen. El agua pasa por las ocho celdas vecinas, o por las cuatro que comparten un lado si se desmarca la casilla.

Se guardan el ráster de alcance (`…_inundacion_alcance.tif`, con el nivel mínimo del agua que llega a cada celda, útil como mapa de peligro), la profundidad de cada nivel, los polígonos de la extensión de cada nivel y la tabla `…_inundacion.csv` con `Nivel_m`, `Area_m2`, `Volumen_m3`, `Prof_media_m`, `Prof_max_m` y `Masas_de_agua`. En la línea de comandos: `hipso flood mdt.tif --seed 500000,4500000 --levels 100:110:1`.

#### Visibilidad y rutas

El menú reúne lo que se ve desde un punto y por dónde conviene ir de un punto a otro.

##### Cuenca visual

Qué celdas ve un observador (X, Y del mapa, altura de los ojos, altura que debe verse y alcance): 1 las ve, 0 no, vacío fuera del alcance. No aplica la curvatura terrestre ni la refracción (despreciables a pocos kilómetros) La orden es `hipso terrain`, con el producto de cuenca visual.

##### Ruta de menor coste

Busca el camino más barato sobre un MDT entre un origen y un destino, con paradas intermedias si se quiere. Se mueve por las ocho celdas vecinas, de modo que sigue algo la retícula y puede resultar hasta un 8 % más larga que la recta. El coste de pasar de una celda a la vecina es la distancia por el coste medio de las dos celdas, y la ruta es la de menor suma total (Dijkstra). No se cruzan las celdas vacías, las más pendientes que el límite ni las de dentro de una barrera.

El coste puede ser la pendiente, el tiempo de marcha a pie, nada o un ráster propio. Con la pendiente, el coste por metro es `1 + (pendiente / referencia) ^ potencia`, con la pendiente en %, potencia 2 y referencia 10 % por defecto, de modo que a la pendiente de referencia el coste por metro es el doble. El tiempo de marcha es el de la función de Tobler, que distingue subida y bajada y da segundos. Con *Nada* la ruta es la más corta, y con un ráster de costes por metro (con las celdas del MDT) el coste es el de ese ráster.

Se puede fijar una pendiente máxima que no se cruza, una capa de polígonos de barreras y una capa de zonas preferidas, donde el coste se multiplica por un factor (0,5 por defecto). Con varios destinos y *Varios destinos: ir al más barato*, la ruta va al que cuesta menos. Las coordenadas son las del mapa.

La ruta es una línea 3D (`…_ruta.gpkg`) con `ID`, `LONG_2D`, `LONG_3D` (sobre el terreno), `COSTE`, `PEND_MED`, `PEND_MAX`, `ASCENSO` y `DESCENSO`, y con Tobler el informe da el tiempo en horas y minutos. *Guardar también el ráster de coste acumulado desde el origen* escribe `…_ruta_coste.tif`. En la línea de comandos: `hipso leastcost mdt.tif --from 500000,4500000 --to 501000,4501000 --model tobler`.

#### Sol y viento

Tres herramientas que derivan del relieve y de lo que hay sobre él: la energía solar de cada celda, la de cada plano de tejado y la exposición al viento. Las dos primeras comparten el mismo modelo del Sol y de la atmósfera.

##### Radiación solar

La irradiación de una celda en un periodo es la suma, instante a instante, de tres partes. Para fijar los instantes se toma, de cada intervalo de `--day-step` días, un día, y de cada día los instantes separados `--step-min` minutos entre las 0 y las 24 horas solares del lugar (que se cuentan desde el mediodía solar, con lo que la longitud no mueve las horas del día); solo cuentan los instantes con el Sol sobre el horizonte. La posición del Sol sale del algoritmo del Almanaque Astronómico en la forma de Michalsky (1988), y la distancia a la Tierra, de la anomalía media.

La irradiancia directa normal de cielo despejado sigue la formulación del Atlas Europeo de Radiación Solar de Rigollier, Bauer y Wald (2000): `Bn = I₀ · E₀ · exp(−0,8662 · T_L · m · δ_R(m))`, con la constante solar `I₀ = 1367 W/m²`, el factor de excentricidad `E₀`, la turbidez de Linke `T_L`, la masa óptica relativa del aire `m` de Kasten y Young (1989) con la altura solar corregida de refracción y llevada a la presión de la altura de la celda (escala de 8434,5 m), y el espesor óptico de Rayleigh `δ_R` de Kasten (1996). La directa que recibe la celda es `Bn · cos θ`, con `θ` el ángulo entre el Sol y la normal de Horn (1981) de la celda, y solo se suma si `cos θ` es positivo y el Sol está sobre el horizonte de la celda en su azimut. Ese horizonte sale de la mayor pendiente hacia lo que rodea a la celda, medida en `--directions` direcciones hasta `--radius`, con los rayos espaciados al alejarse (cada celda hasta las 16 primeras y, después, saltos del 6 % de la distancia, porque un obstáculo lejano tapa un ángulo menor), e interpolada entre las dos direcciones que rodean al azimut del Sol.

La difusa horizontal de cielo despejado es la de Rigollier et al. (2000), `G_d = I₀ · E₀ · T_n(T_L) · F_d(h)`, y se reparte de forma isótropa: se multiplica por el factor de visión del cielo de la celda, la media de `cos²` del ángulo del horizonte en las direcciones (con el horizonte nunca bajo la horizontal), que ya incluye la inclinación de la propia celda al salir del modelo. La reflejada, que solo entra en el total y en su propio producto, es el albedo por la global horizontal y por la fracción de suelo que ve una superficie inclinada, `(1 − cos β) / 2`, sin interreflexiones. `--clear` multiplica la suma entera: es una nubosidad media uniforme, sin datos de tiempo reales.

El índice de carga de calor es el de la ecuación 3 de McCune y Keon (2002), `0,339 + 0,808 · cos L · cos S − 0,196 · sen L · sen S − 0,482 · cos A′ · sen S`, con `L` la latitud, `S` la pendiente y `A′` la orientación plegada, `|180° − |orientación − 225°||`, de modo que el máximo mira al suroeste y el mínimo al noreste. No lleva sombras, y en el hemisferio sur se pliega sobre 315° y se toma la latitud en valor absoluto, que es una adaptación y no una fórmula del artículo.

Qué tiene de fiable y qué no. La posición del Sol coincide con la del algoritmo NREL SPA (pvlib) hasta 0,01° en altura y 0,03° en azimut en 240 instantes de cuatro latitudes. La irradiancia global horizontal de cielo despejado difiere del modelo de Ineichen (pvlib, sin la corrección de Perez) entre +1 y +5 % a nivel del mar y entre 0 y −10 % a 2 500 m con el Sol a 30° o más, y más a alturas solares bajas, que pesan poco en el total. La directa sobre un relieve sintético de 80 × 80 celdas coincide con una implementación independiente (otra marcha de rayos, de media celda de paso) en un 0,03 % de media (0,28 % en valor absoluto por celda, correlación 0,9995), y las horas de sol difieren un 1,5 %. No se ha contrastado con una herramienta de radiación sobre un relieve real. El modelo es de cielo despejado: con cielo real el error del total anual de una celda al aire libre es del orden del 5 al 10 %, y mayor en periodos cortos. El ráster se trabaja por franjas con el margen del alcance de la sombra, con un resultado idéntico al de leerlo entero. En un MDT de 1 m de un millón de celdas, con un año (un día de cada diez, cada 30 minutos: 889 instantes), 36 direcciones y 1000 m de alcance, tarda 1,2 s en un equipo de 10 núcleos y ocupa 45 MB. La orden es `hipso solar`.

##### Tejados solares

El método tiene tres pasos. Primero se estima, de cada punto de edificio, la normal y la variación de superficie (el menor autovalor de la covarianza de sus vecinos a menos de `--neighbourhood`, entre la suma de los tres). Después se segmenta por crecimiento de regiones con restricción de suavidad (Rabbani, van den Heuvel y Vosselman, 2006): se siembra por los puntos más lisos (los de menor variación, y solo aquellos cuyo entorno cabe en la banda de tolerancia `--distance`, de modo que la arista de una cubierta a dos aguas no siembra nada) y la región crece a los vecinos cuya normal gira menos de `--angle` y que están a menos de `--distance` del plano, que se reajusta cada vez que la región dobla su tamaño. Los planos de más de 75° de pendiente se descartan por ser paredes. Por último, la energía se calcula con el mismo modelo que *Radiación solar* sobre el modelo de superficie de la propia nube (el punto más alto de cada celda), pero con la normal del plano en las celdas que ocupa, y no la que saldría de escalonar el tejado con celdas grandes.

La superficie real de un plano es el número de celdas del modelo que tocan sus puntos, por la celda al cuadrado, dividido entre el coseno de la pendiente. La superficie útil es la de las celdas que llegan a `--min-kwh`, y la energía eléctrica estimada es la superficie útil por la irradiación media de esas celdas, por el rendimiento y por uno menos las pérdidas. El contorno que se dibuja es el casco convexo de los puntos del plano.

Es un estudio previo, no un proyecto. No coloca paneles, ni calcula conexiones, temperatura o nieve, y la calidad de los planos depende de la densidad: conviene una nube de 10 puntos/m² o más. Sobre una cubierta a dos aguas sintética recupera las dos vertientes con 30,0° de pendiente y las orientaciones exactas, y la vertiente al sur recibe más de 1,3 veces la energía de la del norte a 40° de latitud; pierde una franja de unos 0,5 m junto a la cumbrera, donde el entorno de un punto abarca las dos vertientes, lo que baja la superficie de cada plano alrededor de un 10 %. La orden es `hipso solar-roofs`.

##### Exposición al viento

El índice de Winstral, Elder y Davis (2002) para una dirección de la que sopla el viento es la mayor pendiente, como arcotangente de `(altura − altura de la celda) / distancia`, hacia los puntos de un rayo que sale de la celda hacia el barlovento hasta `--radius`. Es positivo cuando algo más alto la resguarda y negativo cuando todo lo que tiene a barlovento es más bajo. El valor de una dirección es el promedio de los rayos de un sector de `--window` grados a cada lado, uno cada 5°, como en el artículo, y los rayos se espacian al alejarse como en la radiación solar. Sobre un muro de 10 m el índice a sotavento es el de la arcotangente de 10 entre la distancia, y en la cima de un cono es negativo en cualquier dirección (las dos cosas se comprueban en las pruebas del programa). El ráster se trabaja por franjas con el margen de la distancia máxima, con un resultado idéntico al de leerlo entero. La orden es `hipso wind-exposure`.

#### Volúmenes

Las tres herramientas miden volúmenes, y se distinguen por la superficie con la que comparan.

##### Volumen sobre MDT

Calcula el volumen entre una superficie y el terreno, celda a celda: V = Σ (altura de la superficie − MDT) · celda². Las celdas por encima del terreno suman al volumen sobre él, y las que quedan por debajo, al volumen bajo él (vaciados). Cada nube es una hoja y busca sus rásteres en su carpeta de resultados (o se eligen a mano). La superficie puede ser de tres tipos. El CHM de cada nube ya contiene alturas sobre el suelo y no necesita MDT; da el volumen de la vegetación o de lo que sobresale del terreno. El MDS menos MDT toma la superficie y el terreno de la nube, y el MDT se muestrea en el centro de cada celda del MDS; las celdas que el MDT no cubre no se miden (se cuentan aparte). El MDS sobre una cota horizontal mide el volumen por encima de un plano a la elevación indicada (acopios, por ejemplo).

La altura mínima que cuenta descarta las celdas más cerca del terreno que ese valor, y quita así el ruido de la superficie. Las zonas son todo el ráster, las AOI dibujadas (un volumen por AOI) o los polígonos de un archivo vectorial; si se solapan, se miden una a una.

Para el volumen de copas segmentadas se eligen como zonas la capa de copas que da *Segmentar con CHM* (`…_individuos.gpkg`) y como superficie el CHM (no el ráster de copas, que guarda los números de árbol y no alturas). La columna `Region` de la tabla lleva el `TREEID` de cada copa, el mismo número que la columna `id` de la tabla de árboles y que el campo `TREEID` de la capa de copas, y por él se une el volumen de cada árbol a su altura, su área de copa y su posición.

El resultado es un único `…_volumen.csv` (con una columna `Hoja` si hay varias nubes) con, por zona, `Area_m2`, `Vol_sobre_m3`, `Vol_bajo_m3`, `Vol_neto_m3`, `H_media_m` y `H_max_m` (de las celdas sobre el terreno) y `Celdas_sin_MDT`. La precisión es la del ráster, y cuando es posible conviene usar la misma celda para el MDS y el MDT. El volumen de una copa por este método es el volumen envolvente bajo la superficie del CHM, no el de madera.

Cuando las zonas son los polígonos de un archivo, el resultado es una copia de esa capa con los volúmenes en su tabla de atributos (`Area_m2`, `Vol_sobre`, `Vol_bajo`, `Vol_neto`, `H_media`, `H_max`, `Sin_MDT`); con las AOI dibujadas o todo el ráster sigue siendo una tabla CSV.

##### Cubicación de pilas

Mide el material que hay sobre una superficie base dentro del contorno de cada pila: volumen, área en planta y sobre la pendiente, altura media y máxima y, con la densidad, la masa. Hacen falta un modelo de superficie (MDS) en un sistema métrico y una capa de polígonos con el contorno de cada pila.

El contorno debe rodear el pie de la pila, porque lo que valga la superficie a lo largo de él se toma como suelo. Un contorno dibujado por dentro de la pila sube la base y resta volumen.

La base se construye para cada pila de una de seis formas: un plano ajustado al contorno por mínimos cuadrados (el valor por defecto), la cota más baja del contorno, la cota mediana del contorno, una superficie interpolada desde el contorno, una cota fija, o un MDT del terreno de partida, el que había antes de la pila. *Altura mínima* descarta las celdas más cerca de la base que ese valor, y con *Densidad del material* (t/m³) la capa y la tabla llevan también la masa.

El volumen se decide por el centro de cada celda. Su error es del orden del perímetro por media celda por la altura del borde, y baja con celdas más finas.

Se guardan una capa de polígonos con el contorno de cada pila (`…_pilas.gpkg`), con los campos `area_2d`, `area_3d` (sobre la pendiente), `base_z`, `vol_sobre`, `vol_bajo`, `h_media`, `h_max`, `perimetro` y `masa_t`, y la tabla `…_pilas.csv` (`Id`, `Nombre`, `Area_2D_m2`, `Area_3D_m2`, `Cota_base_m`, `Volumen_m3`, `Vol_bajo_m3`, `H_media_m`, `H_max_m`, `Perimetro_m`, `X`, `Y` y `Masa_t`). Si se marca, se escriben también la superficie base y la altura sobre la base como rásteres. En la línea de comandos: `hipso piles mds.tif --piles pilas.gpkg --base plane --density 1.6`.

En resumen, el volumen de una pila depende de la base y del contorno, y el contorno debe rodear su pie.

##### Desmonte y terraplén

Calcula la tierra que hay que quitar (desmonte) y la que hay que añadir (terraplén) para llevar un terreno existente a un diseño. La diferencia es `diseño − terreno`, celda a celda: positiva es terraplén (falta tierra) y negativa es desmonte (sobra). El volumen de una celda es el valor absoluto de la diferencia por el área de la celda, y las diferencias de hasta la tolerancia (5 cm por defecto) cuentan como sin cambio.

El terreno existente es un ráster (un MDT). El diseño puede ser otro ráster (un MDT de diseño), un plano horizontal a una cota o un plano inclinado, que se define con la cota en un punto de origen, la pendiente en % y la orientación hacia la que baja (grados desde el norte, en sentido horario, como correría el agua).

Con una capa de polígonos opcional se mide además cada polígono por separado, y el total del ráster entero se da siempre. El resultado es el ráster de la diferencia (`…_cutfill.tif`), una tabla (`…_cutfill.csv`) con una fila `Total` y una por polígono (`Desmonte_m3`, `Terraplen_m3`, `Neto_m3`, `Area_desmonte_m2`, `Area_terraplen_m2` y `Area_sin_cambio_m2`) y, si se pide, un ráster de clases (`…_cutfill_clases.tif`, con 1 para desmonte, 2 para terraplén y 0 para sin cambio). En la línea de comandos: `hipso cutfill existente.tif --design level:152.5 --regions parcelas.gpkg`.

El volumen neto indica si la obra necesita aportar tierra (positivo) o retirarla (negativo), y las áreas dicen dónde.

### 8.4 Aprendizaje automático

El grupo *Aprendizaje automático* de la familia *Ráster* (apartado 4.7) agrupa los píxeles sin muestras, o entrenan modelos con muestras y los aplican a rásteres enteros. Todo el código es propio y no depende de ninguna biblioteca de aprendizaje: los modelos se guardan en un JSON con versión, y un modelo de una versión posterior a la del programa se rechaza en lugar de interpretarlo mal.

#### Una rejilla común

Los rásteres de entrada pueden tener distinta celda, extensión y sistema de coordenadas. Se igualan a una rejilla común que se define con tres decisiones: la celda (la más fina, la más gruesa o un número), la zona (intersección o unión) y el sistema (el que comparten más rásteres, y en caso de empate el del primero). Un ráster se remuestrea solo al leerlo: con la media si hay que reducir su resolución, con interpolación bilineal si hay que aumentarla, y con la moda o el vecino más cercano si sus valores son clases. No se escribe ninguna pila intermedia, y se lee por franjas, así que la memoria depende del ancho de la rejilla y no de su altura. Con imágenes Sentinel-2 en JPEG 2000, que se decodifican por teselas de 1024 filas, las franjas se alinean con las teselas para no decodificarlas dos veces.

#### Comprobar datos

Se usa con muestras, antes de entrenar. Informa de las celdas vacías, del equilibrio entre clases, de la normalidad (Shapiro–Wilk, asimetría y curtosis), de la correlación entre variables, de la colinealidad (VIF), de si el rango de la prueba cabe en el del entrenamiento y de la autocorrelación espacial (I de Moran). Las conclusiones dependen del método. Al agrupar, el registro da la misma comprobación sobre la muestra de píxeles, sin la parte de la respuesta. El bosque y el boosting no suponen normalidad ni se estropean por la correlación entre variables, aunque esta reparte la importancia entre las variables correlacionadas. K-medias e ISODATA sí son sensibles a la escala y a la correlación, y por eso estandarizan las variables y el informe avisa de las que no son normales o están muy correlacionadas. La autocorrelación explica por qué el reparto por elemento da métricas más honestas que el reparto por celda.

Por la línea de comandos: `hipso ml-check bandas/*.tif --samples parcelas.gpkg --field clase` (la capa y el campo son obligatorios).

#### Agrupación

*K-medias* siembra con k-means++, itera con el algoritmo de Lloyd y se queda con la mejor de varias siembras. *ISODATA* (Ball y Hall, 1965) parte de k-medias y, en cada vuelta, deshace los grupos con pocos píxeles, divide los que tienen demasiada dispersión y une los que tienen los centros muy próximos, hasta que el número de grupos se estabiliza entre el mínimo y el máximo. Los grupos se aprenden con una muestra de píxeles y se asignan después a todo el ráster por franjas. Con la muestra se calculan la silueta y el índice de Calinski–Harabasz, que van al registro. La salida es un ráster de 8 bits con los grupos numerados desde 1 y el 0 para los píxeles sin datos.

Por la línea de comandos: `hipso ml-cluster bandas/*.tif --method isodata -k 8 --model grupos.json`.

#### Clasificación/regresión

El *bosque aleatorio* (Breiman, 2001) crece sus árboles con una muestra con reemplazo, prueba unas pocas variables en cada división y da una estimación de error con las muestras que no entraron en cada árbol. Para clases usa el criterio de Gini, y para valores, la varianza. El *boosting* sigue el esquema de XGBoost (Chen y Guestrin, 2016): árboles que se añaden de uno en uno ajustando el gradiente y el hessiano de la pérdida (cuadrática para valores, logística para dos clases y softmax para varias), con regularización L2, submuestreo de filas y de variables y parada temprana con una parte de las muestras. Las variables se cuantifican en 255 intervalos como máximo, lo que acelera mucho el cálculo y no cambia apreciablemente el resultado.

Las muestras son puntos (la celda bajo el punto) o polígonos (las celdas cuyo centro está dentro). Si la capa tiene otro sistema de coordenadas se reproyecta. Para repartirlas entre entrenamiento y prueba hay tres maneras. *Por elemento*, el valor por defecto, lleva todos los píxeles de un polígono al mismo lado, de modo que la prueba nunca contiene píxeles vecinos de los de entrenamiento. *Por bloques* hace lo mismo con bloques cuadrados de la rejilla. *Por celda* reparte píxel a píxel y, con polígonos, infla la exactitud porque los píxeles de un mismo polígono se parecen mucho (Roberts et al., 2017). El reparto es estratificado por clase.

Con la prueba se calculan la exactitud, el kappa, la exactitud por clase y la matriz de confusión (para clases), o el R², la raíz del error cuadrático medio y el error absoluto medio (para valores). El informe sale en el registro. La importancia de cada variable se mide por permutación sobre la prueba, que sirve para cualquier modelo. Si se pide, por ejemplo, el 95 %, se conservan las variables que suman ese porcentaje de la importancia y el modelo se reentrena solo con ellas; el informe dice cuáles se han quedado.

Por la línea de comandos: `hipso ml-train bandas/*.tif --samples parcelas.gpkg --field clase --method boost --importance 95 -o modelo.json`.

#### Aplicar modelos

El modelo guarda las variables en su orden, la celda y el sistema con que se entrenó y las clases. Al aplicarlo, la rejilla toma por defecto esa celda y ese sistema, de modo que un modelo entrenado con 20 m da un mapa de 20 m aunque se le pasen imágenes más finas. Las variables se unen a los rásteres por el nombre de la banda; si los nombres no coinciden se unen por posición y el programa lo avisa. Se predice por franjas y en paralelo. La salida es un ráster de clases (8 bits, con el 0 para los píxeles sin datos y la clase numerada desde 1), o de valores en coma flotante, junto con una tabla `.csv` que dice qué clase es cada número. Con *Confianza* se escribe además `…_confianza.tif`, con la probabilidad de la clase elegida.

Por la línea de comandos: `hipso ml-apply escena/*.tif --model modelo.json --confidence`.

## 9. Vectorial

El tratamiento vectorial cubre lo necesario para acompañar a las nubes LiDAR: abrir capas, crearlas, consultar y editar sus tablas, dibujar sus elementos y combinarlas entre sí. El capítulo empieza por las capas, la tabla de atributos y la edición, y sigue con los grupos de herramientas de la familia *Vectorial* (apartado 4.6), con un título por herramienta.

### 9.1 Capas

Las capas se abren con *Abrir* de la cabecera (o *Mapa → Archivos → Añadir nubes y capas*), y admiten imágenes y rásteres (GeoTIFF, JPEG 2000, PNG y JPEG con archivo de coordenadas, ENVI, SRTM), GeoPackage, shapefiles, GeoJSON y KML/KMZ; también se pueden arrastrar a la ventana.

La simbología puede ser de color único, por categorías (cada valor tiene su botón de color, que se cambia uno a uno), por rampa o de tamaño proporcional, con clasificación y etiquetas, y se describe en el apartado 4.9. Las capas de polígonos visibles alimentan además la herramienta de unidades de muestreo (apartado 7.5, *Extraer muestras*).

#### Nueva capa

*Mapa → Archivos → Nueva capa* crea una capa vacía de puntos, líneas o polígonos, con los campos de su tabla y el tipo de cada uno. Se rellena después con *Dibujar* (apartado 9.3), y se guarda con la proyección de la nube como GeoPackage o, si se elige otra extensión al guardar, como shapefile, GeoJSON, GML o KML/KMZ. Con *Elegir…* la capa queda asignada desde el principio a un GeoPackage, que puede ser uno existente al que se añade como tabla.

#### Crear malla

Una malla es una capa de polígonos que cubre una extensión con celdas iguales: rectángulos (cuadrados si no se da otra altura) o hexágonos. Cada celda trae `ID`, `COLUMNA` y `FILA` (contadas desde el noroeste) y las coordenadas `X`, `Y` de su centro. La extensión sale de una capa, de un ráster o de cuatro números, y la malla la cubre entera, de modo que la última fila y columna pueden sobresalir si la extensión no es múltiplo de la celda. Con una capa de polígonos de recorte solo quedan las celdas cuyo centro cae dentro de alguno (o, marcando *Conservar las que tocan los polígonos*, las que los tocan); se pide así para repartir unidades de muestreo solo por una finca o un rodal.

Los hexágonos se disponen con una punta hacia el norte, las filas alternadas media celda (con `--flat-top`, con el lado plano hacia el norte y las columnas alternadas, como en QGIS), de modo que no dejan huecos ni se solapan; su tamaño es la distancia entre los centros de dos vecinos de una misma fila, y cada hexágono mide `(√3 / 2)·d²`. Frente a los cuadrados, todos los vecinos de un hexágono están a la misma distancia, lo que da un muestreo y unas estadísticas de vecindad más parejos (Birch et al., 2007). Una malla no puede pasar de 5 millones de celdas: con más, el programa pide celdas mayores o una extensión menor. La orden es `hipso grid`.

#### Tabla a puntos

Pasa una tabla con coordenadas a una capa de puntos: cada fila con su X y su Y es un punto, y todas las columnas, incluidas las de coordenadas, quedan como atributos. Las columnas se eligen en las listas de la ventana o, si no, se buscan entre los nombres habituales (`x`, `coord_x`, `este`, `easting`, `lon`, `longitude`…; `y`, `coord_y`, `norte`, `northing`, `lat`, `latitude`…). Admiten coma o punto decimal, y con las dos a la vez (`1.234,5`) la última es la decimal. Las filas sin las dos coordenadas se dejan fuera y se cuentan en el informe. La tabla no dice en qué sistema están las coordenadas: sin el *Código EPSG* la capa queda sin sistema, y las herramientas que combinan capas lo avisarán al compararla con otras. La orden es `hipso table-to-points`. Además de esos nombres se reconocen los que añaden el sistema o la palabra coordenada (`X_UTM`, `UTM_Y`, `Coord_X`, `X_ETRS89`, `Este`), y las coordenadas pueden venir en grados, minutos y segundos (`40º25'30,5"N`, `3° 42' 13.9" W`) además de en grados decimales. Si, con el sistema indicado, las coordenadas no caben (una X de 4 474 000 en UTM, que es un norte, o una latitud de más de 90°), la herramienta lo avisa y pregunta si están cambiadas la X y la Y, en lugar de producir una capa fuera de sitio.

#### Puntos aleatorios

*Puntos aleatorios* (`hipso random-points`) reparte puntos al azar. En una capa de polígonos caen dentro de ellos; el total se reparte entre los polígonos en proporción a su área (el método del mayor resto, de modo que suman exactamente el total), o se pone el mismo número en cada uno con *Por elemento*. En una capa de líneas se reparten a lo largo de ellas, en proporción a su longitud; en una de puntos caen en su caja. Una distancia mínima descarta los puntos que quedarían demasiado cerca de otro ya puesto. Cada punto lleva su número (`id`) y el del elemento en el que cae (`orig`). El generador es propio y se inicia con una semilla, de modo que la misma orden da siempre los mismos puntos. Si el espacio no da para tantos puntos con esa distancia, se escriben los que caben.

#### Puntos regulares

*Puntos regulares* (`hipso regular-points`) pone puntos en una cuadrícula regular dentro de los polígonos (los que quedan sobre el borde no cuentan), uno cada separación a lo largo de las líneas, o la cuadrícula completa sobre la caja de una capa de puntos. La cuadrícula parte de la esquina inferior izquierda de la caja de la capa; QGIS la parte de la superior izquierda, así que los puntos coinciden en X y se desplazan en Y cuando la altura de la caja no es múltiplo de la separación. Con *Centrar* los puntos quedan en el centro de las celdas. Cada punto lleva su número (`id`) y el del elemento en el que cae (`orig`).

#### Tipos de campo

Cada campo de una capa vectorial tiene un tipo, que se elige al crear la capa (*Nueva capa*) o el campo (*Añadir campo* en la tabla de atributos) y se muestra al pasar el ratón por el encabezado de la columna. Los tipos son:

- *Texto*: cualquier texto.
- *Número entero*: números sin decimales, como `12` o `-3`.
- *Número decimal*: números con decimales; se admite la coma o el punto.
- *Sí / No*: se guarda como `Sí` o `No`, y se entiende también sí, no, s, n, true, false, 1 y 0.
- *Fecha*: se guarda como `AAAA-MM-DD`, y se entiende también `31/03/2025`; no se admiten fechas que no existen (el 31 de febrero).
- *Hipervínculo*: una dirección web (`https://…`) o la ruta de un archivo. En la tabla se muestra subrayado y un clic lo abre (el doble clic lo edita; el número de fila sigue seleccionando la fila).

Al escribir en una celda, el valor se comprueba contra el tipo de su campo cuando se sale de ella: si no encaja, la celda queda como estaba y debajo de la tabla se explica qué se esperaba. El botón derecho sobre un encabezado permite **cambiar el tipo** de un campo; el cambio solo se hace si todos los valores valen para el tipo nuevo, y si no, se dice cuál falla. Los números y las fechas se alinean y se ordenan por su valor (las fechas por día), y el texto por orden alfabético sin distinguir mayúsculas. *Seleccionar por atributo* lee el valor escrito según el tipo del campo (un desplegable *Sí / No* en los campos sí/no, una fecha en los de fecha) y avisa si no es del tipo. La simbología graduada solo ofrece los campos numéricos y de fecha, aunque un campo de texto tenga valores que parezcan números.

Los tipos se conservan al guardar. En un *shapefile* los campos son numéricos (enteros o con decimales), lógicos, de fecha o de carácter, de modo que otros programas los leen con su tipo; el shapefile no distingue un hipervínculo de un texto, así que los hipervínculos se anotan en `<nombre>_tipos.txt` junto a él. En un *GeoPackage* las columnas se declaran `INTEGER`, `REAL`, `BOOLEAN`, `DATE` y `TEXT`, y los hipervínculos como `TEXT_HYPERLINK` (otros programas pueden leerlos como texto). En *GeoJSON* los números y los sí/no se escriben como números y como `true`/`false`, y las fechas y los enlaces como texto; al leerlo, una columna cuyos valores son todos fechas `AAAA-MM-DD` se toma como de fechas. Cuando un archivo no declara tipos (KML, o una capa de otro programa) cada campo se tipifica por sus valores: entero o decimal si todos son números, y texto si no.

#### Métodos de clasificación

Una capa con *Colores graduados* y un ráster de una banda con *Clasificar* reparten sus valores en clases con uno de seis métodos, que se eligen en el desplegable *Método* de la pestaña *Simbología* (apartado 4.9). Un valor igual a un límite interior pasa siempre a la clase de arriba.

- **Intervalos iguales:** el rango entre el mínimo y el máximo se parte en tantas clases de la misma anchura como se pidan. Es el único que ignora cómo están repartidos los valores, y por eso sirve para comparar mapas entre sí.
- **Cuantiles:** cada clase recibe el mismo número de elementos. Reparte bien los colores, pero puede separar valores casi iguales y juntar otros muy distintos.
- **Cortes naturales (Jenks):** busca los límites que hacen mínima la suma de las varianzas dentro de las clases (Jenks, 1967), es decir, que dejan los valores parecidos juntos y los distintos en clases separadas. HIPSO calcula el óptimo exacto por programación dinámica (Fisher, 1958), no una aproximación por intercambios, de modo que el resultado no depende del orden de los datos. Con más de 10 000 valores distintos trabaja sobre una muestra fija de 10 000, repartida a intervalos regulares de los valores ordenados.
- **Desviación típica:** una clase centrada en la media, con la anchura del *Intervalo* (en desviaciones típicas, 1 por defecto), y clases iguales a cada lado hasta cubrir el rango. El número de clases lo decide el rango, con un tope de doce: si hiciera falta más, el intervalo se duplica. Es el método que conviene cuando importa saber cuánto se aleja un valor de lo habitual.
- **Cabeza y cola:** pensado para datos con cola larga, en los que unos pocos valores son enormes y casi todos pequeños (Jiang, 2013). Se parte por la media; lo que queda por encima es la cabeza, y mientras la cabeza sea menos del 40 % de lo que se partió, se repite con ella. El número de clases lo decide la propia distribución, con un tope de doce.
- **Manual:** los límites se escriben en un campo, separados por «;», de menor a mayor, y el primero y el último son el mínimo y el máximo. Al pasar a este método los límites que había se conservan como punto de partida, y no se recalculan hasta que se cambia de método.

El método, el intervalo y los límites manuales se guardan en el proyecto y con el estilo copiado de una capa a otra. Un proyecto anterior que marcaba *Cuantiles* se abre con ese método.

#### Guardar capas

Una capa se guarda sobre su archivo (*Guardar cambios*, que no interrumpe la edición) o en otro (*Guardar como…*). El formato lo da la extensión: GeoPackage, que es el propuesto, shapefile, GeoJSON, GML, KML, KMZ, FlatGeobuf, GPX, DXF o GeoParquet.

**Texto de las tablas de un shapefile.** Un `.dbf` no dice con certeza en qué codificación está su texto. Al leerlo se decide en este orden, como hacen GDAL y QGIS: el archivo `.cpg`, el byte de página de códigos de la cabecera y, si ninguno la dice, los propios bytes (UTF-8 si es válido y Windows-1252 si no, que es lo que sale de un programa de Windows en España). Así las eñes y las tildes de un shapefile viejo se leen bien, y al guardar el texto va en UTF-8 y el `.cpg` lo dice a los demás programas.

**GeoJSON.** Un GeoJSON sin miembro `crs` está en WGS 84 (EPSG:4326) según el RFC 7946, pero solo se toma así si sus coordenadas caben en longitud y latitud; uno en metros que no declara su sistema se queda sin sistema y se pregunta. También se entiende `CRS84`. El lector toma solo X e Y: si un GeoJSON trae alturas, quien reescribe la capa avisa de que se descartan y recomienda shapefile o GeoPackage, que las conservan.

En un GeoPackage guardar no es reescribir. HIPSO compara la capa con lo que leyó e inserta, cambia o borra solo las filas que difieren, dentro de una única transacción, de modo que las demás tablas, los estilos de otros programas, las filas sin geometría o de otro tipo y las alturas de los vértices que no se han movido quedan como estaban, y un corte a mitad del guardado deja el archivo con su contenido anterior. Un vértice movido o nuevo toma la altura del vértice original más próximo. La capa se escribe en el sistema de coordenadas en que estaba la tabla. Si otro programa tiene el archivo en edición, el guardado no se hace y el programa lo dice, para repetirlo cuando lo suelte.

Las capas con alturas (un shapefile PolyLineZ, PolygonZ o PointZ, o un GeoPackage con vértices en 3D) conservan sus cotas al editarlas: el editor trabaja en planta y guarda las alturas aparte, por posición, así que un vértice que no se ha tocado recupera la suya y uno movido o añadido toma la del vértice original más cercano.

*Guardar como…* sobre un GeoPackage que ya existe no lo borra: la ventana *Tabla del GeoPackage* pide el nombre de la tabla, que se añade (*Añadir la tabla*) o, si se elige una de las que tiene, la sustituye (*Sustituir la tabla*). En la tabla `hipso_styles` del propio archivo va la simbología de HIPSO, y por ello la capa se abre igual desde cualquier proyecto; los estilos de otros programas no se tocan, pero tampoco ellos leen los de HIPSO.

En los demás formatos la capa se escribe entera. Un shapefile o un GeoJSON se escriben aparte y sustituyen al anterior solo cuando están completos, de modo que un fallo a mitad de escritura conserva la capa. Antes de escribir sobre un GML, un KML, un KMZ, un GPX o un DXF leídos, el programa avisa de lo que se perdería (estilos, carpetas, elementos de otro tipo) y deja *Reescribir* o *Guardar como…*. Los textos de un shapefile admiten hasta 254 bytes, que es el límite del formato; si alguno es más largo, el programa no lo recorta, sino que lo dice y deja el archivo como estaba (un GeoPackage o un GeoJSON no tienen ese límite).

*Editar* pone la capa en edición y *Parar edición* la cierra; varias capas pueden estar en edición a la vez. Si al parar hay cambios sin guardar, la ventana *Cambios en la capa* ofrece cinco salidas.

| Botón | Qué hace |
|---|---|
| Guardar | Escribe sobre la capa editada (en un GeoPackage, solo las filas que cambian de su tabla). |
| Guardar como capa nueva… | Escribe los cambios en otro archivo u otra tabla. |
| Descartar los cambios | Devuelve la capa a como estaba al empezar a editar. |
| Dejar sin guardar | Mantiene los cambios en la capa, marcada con un asterisco. |
| Seguir editando | Cierra la ventana y vuelve a la herramienta. |

#### Tablas de un GeoPackage

Un GeoPackage puede guardar muchas capas. Al abrir uno con varias, el programa pregunta cuáles se cargan (si se abren varios a la vez, las preguntas salen una tras otra). Los que escribe un proceso, como el de ápices y copas de *Segmentar con CHM*, se abren enteros, sin preguntar, porque son el resultado que se pidió, también cuando el proceso se ha hecho sobre varias hojas. Después, *Tablas del GeoPackage…* (botón derecho sobre la capa en *Contenido*) abre una ventana con todas sus tablas de objetos.

| Botón | Qué hace |
|---|---|
| Abrir | Carga la tabla como capa. |
| Cambiar nombre | Renombra la tabla, con su índice y sus estilos. No se permite con cambios sin guardar. |
| Borrar… | Borra la tabla y sus datos, previa confirmación. No se puede deshacer. |
| Guardar simbología | Guarda en el archivo el aspecto actual de la capa abierta. |
| Nueva capa en este archivo… | Abre *Nueva capa* con este GeoPackage ya elegido. |

#### Filtrar una capa

*Filtrar…* (botón derecho sobre una capa vectorial en *Contenido*) deja en la capa solo los registros que cumplen una condición, sin tocar el archivo. La condición es la cláusula `WHERE` de SQL, con la sintaxis de SQLite, y es la misma en todos los formatos, por ejemplo `provincia = 27 AND uso_sigpac IN ('FO', 'PA')`. Cada botón con el nombre de un campo lo añade a la condición entre comillas dobles. Los campos de sí o no valen 1 o 0, y las fechas se comparan como texto `AAAA-MM-DD`. *Aplicar* filtra la capa y *Quitar el filtro* la devuelve entera. Si la condición no es válida, la ventana lo dice y la capa queda como estaba.

Lo filtrado manda en todo el programa: el mapa, la tabla de atributos, la selección, las estadísticas y las herramientas solo ven esos registros. Las herramientas reciben una copia temporal de la capa que contiene únicamente los registros filtrados, con el mismo nombre que el original, y sus resultados van a la carpeta del original. Escribir esa copia lleva un tiempo que crece con el número de registros que pasan el filtro.

La primera vez que se abre un archivo la capa se carga entera. El filtro se guarda en el proyecto y, al reabrirlo, en un GeoPackage solo se leen las filas que lo cumplen, de modo que la apertura es más rápida y ocupa menos memoria; en los demás formatos se lee todo y se descarta lo que sobra.

Una capa de un GeoPackage filtrada se puede editar, porque al guardarla solo se insertan, cambian o borran filas de las que se habían leído, y las ocultas quedan como estaban. En los demás formatos guardar reescribe el archivo entero, y por ello hay que quitar el filtro antes de editar. Por el mismo motivo, el programa no deja guardar una capa filtrada sobre su propio archivo ni sustituir con ella su propia tabla. *Guardar como…* con otro nombre escribe solo los registros filtrados, y la capa pasa a ser ese archivo nuevo, ya sin filtro. Con cambios sin guardar o en edición no se puede cambiar el filtro.

#### Capas grandes

Una capa con muchos objetos (más de 4 000, o más de 150 000 vértices) se dibuja como una sola imagen en lugar de un dibujo por objeto, y por ello el coste depende del tamaño de la pantalla y no del número de vértices. Mientras se mueve la vista se desplaza y escala la última imagen, y se redibuja cuando la vista lleva un instante quieta, repartiendo el trabajo en franjas horizontales entre los núcleos del procesador. Un shapefile de 41 mil objetos pasó de 4,5 GB de memoria a 233 MB y dejó de colgar el equipo. Para seleccionar y consultar, las capas usan un índice espacial R-tree en memoria.

#### Servicio web

Un servicio WMS devuelve una imagen del mapa para la extensión que se le pide. HIPSO lo usa como el mapa base: pide a la vista las teselas de Web Mercator de 256 píxeles que la cubren y, para cada una, hace una petición `GetMap` en EPSG:3857 con su extensión, de modo que las teselas encajan y se reutilizan de la caché. Un WMTS ya sirve teselas hechas: se pide cada una por su nivel, columna y fila, por parámetros o por la ruta que da el servicio, y solo valen los conjuntos de teselas en Web Mercator cuyos niveles son los zooms de siempre (cada uno con la mitad de escala que el anterior). Un WFS devuelve elementos: se piden en GeoJSON, en longitud y latitud, si el servicio lo ofrece y, si no, en GML, en el sistema propio de la capa (véase *GML* en el capítulo 10); el cuadro de la zona se manda con el orden de ejes que corresponde a cada formato. La ventana de servicios web está descrita en el apartado 4.10.

#### Etiquetas y reglas de solape

Las etiquetas de una capa se colocan una a una, en un orden: el de la capa o, si se elige un campo de prioridad, de mayor a menor valor (y en polígonos, los más grandes primero si se pide). Cada etiqueta busca su sitio y la regla de solape dice qué pasa cuando ese sitio ya lo ocupa otra, de esta o de cualquier capa dibujada antes: *Ocultar las que se pisan* deja fuera la que llega después; *Probar otras posiciones* busca otro sitio (alrededor de un punto, a lo largo de una línea, algo más arriba o abajo en un polígono) y solo la deja fuera si no hay ninguno libre; *Permitir que se pisen* las dibuja todas. Hay además tres filtros: no repetir el mismo texto, etiquetar un polígono solo si el texto cabe en su ancho y, en líneas, escribir el texto girado siguiendo el trazo (siempre legible, de izquierda a derecha). El texto sale de un campo o de una expresión de la calculadora de campos, con sus variables y funciones.

#### Capas en grados

Cuando una capa está en coordenadas geográficas (por ejemplo, EPSG:4326 o 4258), las distancias, tamaños y superficies que se piden o se calculan son **metros** y metros cuadrados, no grados. HIPSO pasa la capa a su huso UTM, mide o construye allí, devuelve el resultado al sistema de la capa y lo dice en el registro. Vale para la malla, el búfer, simplificar, paralelas, comprobar y reparar la topología, puntos aleatorios y regulares, cercanía, envolventes, métricas de forma, Voronoi, líneas a polígonos, dividir polígonos, quitar huecos, transformar elementos, el radio y el lado de las parcelas del búfer de puntos y del recorte, y para `$area`, `$perimeter`, `$length`, `distance_to`, `area_overlap` y `length_inside` en la calculadora y las consultas (`$x`, `$y` y las extensiones siguen en grados). Tres salvedades: *Rasterizar* con un tamaño de celda deja el ráster en UTM, porque devolverlo a grados obligaría a remuestrearlo; una capa que abarque mucho más que un huso (un país entero) se mide con algo de error en sus extremos, y conviene reproyectarla antes a un sistema propio para ese ámbito; y un archivo que no declara su sistema se mide en sus propias unidades. Los ráster en grados no se convierten: las herramientas de terreno piden reproyectarlos antes.

### 9.2 Tabla de atributos

La tabla de atributos es la otra cara de una capa vectorial: cada fila es un elemento del mapa y cada columna un campo. Se abre **acoplada bajo las vistas**, a la derecha del panel lateral, de modo que la tabla y el mapa se ven a la vez y comparten la selección. Lo que se marca en cualquiera de los dos queda marcado en ambos.

Se abre de cuatro maneras: con *Vectorial → Tabla → Tabla de atributos*, con el icono de la tabla que aparece al pasar el ratón sobre la capa en *Contenido*, con el botón derecho sobre ella (*Tabla de atributos*) y con el buscador de comandos (Ctrl+K). El borde superior se arrastra para cambiar la altura, y la × de la derecha la cierra. Al pie se lee cuántos elementos hay seleccionados, cuántos campos tiene la capa y si quedan cambios sin guardar.

#### La barra de herramientas

A la izquierda figuran el nombre de la capa y el contador de seleccionados, y después los iconos.

| Control | Qué hace |
|---|---|
| Seleccionar por atributos | Selecciona las filas que cumplen una condición sobre un campo (véase *Seleccionar filas*). |
| Seleccionar todo | Selecciona todos los elementos. |
| Invertir la selección | Selecciona los que no lo estaban y suelta los que sí. |
| Limpiar la selección | No deja ninguno seleccionado. |
| Zoom a la selección | Encuadra en el mapa los elementos seleccionados. |
| Elimina los elementos seleccionados | Borra de la capa los elementos seleccionados. |
| Deshacer, Rehacer | Recorren las ediciones de la capa. |
| Guardar los cambios de la capa | Escribe la capa. Solo se activa si hay cambios sin guardar. |
| Añadir campo | Crea un campo nuevo con su nombre y su tipo. |
| Solo seleccionados | Muestra únicamente las filas seleccionadas. |
| Filtrar filas… | Deja a la vista las filas que contienen el texto en algún campo, sin distinguir mayúsculas. No selecciona nada. |
| × | Cierra la tabla. |

#### Seleccionar filas

Un clic en una fila (en su número o en cualquier celda) la selecciona y suelta las demás. Con Ctrl (Cmd en macOS) y clic se añade o se quita esa fila, y con Mayús y clic se selecciona todo lo que hay entre la última pulsada y la nueva. La excepción son los hipervínculos, porque un clic en ellos abre el enlace, y la fila se selecciona entonces por su número.

*Seleccionar por atributos* construye una condición con tres piezas: el campo, la comparación (`=`, `≠`, `<`, `≤`, `>`, `≥` o *contiene*) y el valor. El valor se lee según el tipo del campo, de modo que los números y las fechas se comparan como tales y el texto sin distinguir mayúsculas; en un campo *Sí / No* se elige de una lista. Un valor que no es del tipo del campo no selecciona nada, y la ventana lo avisa antes de aplicar. El resultado se combina con tres botones: *Nueva selección* sustituye la que hubiera, *Añadir* la amplía y *Dentro de la selección* se queda con los que cumplen la condición entre los ya seleccionados. Para condiciones con varios campos o con cálculos está *Seleccionar por expresión* (apartado 9.3).

#### Ordenar y ajustar columnas

Un clic en la cabecera de una columna ordena la tabla de menor a mayor, el segundo clic de mayor a menor y el tercero devuelve el orden original. Los números y las fechas se ordenan por su valor, y el texto por orden alfabético sin distinguir mayúsculas. El borde derecho de la cabecera se arrastra para cambiar la anchura, y un doble clic sobre él la ajusta al contenido. Al dejar el ratón sobre la cabecera se muestra el tipo del campo.

#### Editar celdas

Un doble clic en una celda la abre para escribir. El valor se acepta con Intro o al pulsar en otro sitio, y Esc lo descarta. Antes de guardarlo se comprueba contra el tipo del campo (apartado 9.1, *Tipos de campo*): si no encaja, la celda queda como estaba y bajo la tabla se explica qué se esperaba. Cada cambio se puede deshacer.

#### Añadir, renombrar, cambiar el tipo y eliminar campos

*Añadir campo* pide el nombre y el tipo, explica qué admite ese tipo y no deja repetir un nombre existente. Las demás operaciones sobre un campo están en el menú del botón derecho sobre su cabecera.

| Opción | Qué hace |
|---|---|
| Cambiar a… | Cambia el tipo del campo. Solo se hace si todos los valores sirven para el tipo nuevo; si no, se dice qué fila lo impide y no cambia nada. |
| Renombrar | Da al campo otro nombre. Un nombre vacío o repetido se rechaza. |
| Eliminar el campo | Quita la columna y sus valores. La simbología y las etiquetas que la usaban se quedan sin campo. |

Para hacer lo mismo sobre un archivo, o sobre muchos desde un flujo, está *Quitar y renombrar campos* (apartado 9.5). Para rellenar un campo a partir de otros, la *Calculadora de campos* (apartado 9.3).

#### Guardar los cambios

Las ediciones de la tabla modifican la capa abierta, no el archivo, hasta que se guardan con el icono de guardar de la tabla o con *Guardar cambios* en el panel *Edición*. Una capa con cambios sin guardar se marca con un asterisco.

### 9.3 Edición de elementos

Dibujar, seleccionar y retocar elementos se hace sobre la capa abierta, desde el panel *Edición*, y todo se puede deshacer.

#### Dibujar, mover y editar vértices

La edición de elementos está en el panel lateral, pestaña *Edición*, con la capa vectorial elegida en *Contenido* y puesta en edición con *Editar*. *Dibujar* traza elementos nuevos en la capa activa, un clic por vértice, con ajuste a los vértices de las capas visibles; Intro termina el elemento, Retroceso quita el último vértice y Esc cancela el trazo. *Vértices* permite arrastrar un vértice, crear uno nuevo con un doble clic sobre un lado y quitarlo con el botón derecho. Ctrl+Z deshace y Ctrl+Y rehace. Los controles del panel se listan en el apartado 4.9.

#### Ajuste del cursor

Al digitalizar y al mover vértices, el cursor salta a un punto de las capas visibles cuando está a menos de diez píxeles de él. El desplegable *A qué se ajusta* del panel *Edición* elige las clases de punto:

| Clase | Marcador | A qué salta |
|---|---|---|
| Vértice | Cuadrado | Cualquier vértice de una línea o un polígono. |
| Extremo | Cuadrado con un punto | El primer y el último punto de cada línea. |
| Intersección | Aspa | Donde se cruzan dos segmentos, aunque no haya un vértice allí; también un lazo de un mismo elemento. |
| Punto medio | Triángulo | El punto medio de cada segmento. |
| Centro | Círculo con un punto | El centroide de un polígono y el punto de media longitud de una línea. |
| Borde | Rombo | Cualquier punto de un segmento, solo cuando no hay ningún otro punto a tiro. |

Entre varios puntos a tiro gana el más cercano; si empatan, el de la clase que da más precisión (intersección, vértice, extremo, punto medio, centro). Más abajo, el desplegable elige a qué capas: *Todas las visibles*, *Solo la capa activa* o una a una. El elemento que se está moviendo no cuenta para sí mismo. Por defecto están activos los vértices, los extremos y las intersecciones.

#### Rectángulo, rectángulo girado y círculo

El desplegable *Forma* de *Edición* cambia lo que hace *Dibujar* en capas de líneas y de polígonos (en una de puntos, cada clic es un punto). El rectángulo se dibuja con dos clics en esquinas opuestas, el rectángulo girado con tres (los dos extremos de un lado y un punto que da el ancho, a uno u otro lado de ese lado) y el círculo con dos (el centro y un punto de la circunferencia). Mientras se dibuja se ve la forma con el cursor; un doble clic en el mismo punto no cuenta, y el botón derecho o Esc la cancelan. El círculo es un polígono de 96 lados con sus vértices sobre la circunferencia, y sus clics se ajustan como cualquier otro punto.

#### Adosar y cortar polígonos

Con una capa de polígonos en edición y *Dibujar* activo, un trazo que empieza y termina dentro de polígonos (del mismo o de varios distintos) añade, como elemento nuevo y pegado a todos ellos, lo que cubre fuera de los polígonos. Cualquier otro trazo que atraviese polígonos corta todos los que parte de una vez (cada parte conserva los atributos del original), empiece y termine donde empiece y termine.

#### Reformar

*Reformar* vale para capas de polígonos y actúa con *Dibujar*. Un trazo que cruza el contorno de un polígono al menos dos veces sustituye el tramo de borde más corto entre el primer y el último cruce por el trazo: si pasa por dentro, corta una esquina, y si sale y vuelve a entrar, añade un saliente. Se reforman los polígonos seleccionados o, si no hay selección, los que toca el trazo. Mientras el botón está activo, el trazo nunca crea un polígono nuevo.

#### Unir, separar y agrupar

En el panel *Edición* con una capa vectorial elegida, *Unir seleccionados* une los polígonos seleccionados en uno solo (el resultado ocupa el lugar y conserva los atributos del primero; si no se tocan, queda un elemento de varias partes). *Separar partes* convierte cada parte de un elemento de varias partes en un elemento propio, con los mismos atributos, y *Agrupar en multiparte* hace lo contrario sin unir la geometría. Todo se puede deshacer.

#### Transformar selección

*Transformar selección* abre una ventana para desplazar, girar y escalar los elementos seleccionados. El giro (en grados, en sentido antihorario) y la escala se aplican alrededor del centro de la selección entera, de modo que los elementos conservan su disposición, y el desplazamiento va en las unidades de la capa (metros si el mapa está en grados). Se puede deshacer.

#### Copiar y pegar

*Copiar* guarda los elementos seleccionados con sus atributos, *Pegar* los añade a la capa activa y *Pegar como capa* crea con ellos una capa nueva. Solo se pega en una capa del mismo tipo de geometría, y los campos se emparejan por nombre sin distinguir mayúsculas: los que la capa de destino no tiene se descartan y los que la copia no trae quedan vacíos.

#### Seleccionar por expresión

*Seleccionar por expresión…* selecciona los elementos para los que una expresión es verdadera, con los campos de la capa y las variables `$area`, `$perimeter`, `$length` y `$npoints`; por ejemplo, `"especie" = 'Pino'` o `"n" >= 3 and $area < 5000`. La sintaxis es la de la *Calculadora de campos*, y el resultado puede sustituir a la selección, ampliarla o reducirla.

#### Seleccionar por localización

*Seleccionar por localización…* selecciona los elementos de la capa activa que intersectan, están dentro de, contienen, tocan (solo por el borde), cruzan o no tocan a algún elemento de otra capa cargada, y la selección puede ser nueva, ampliarse o reducirse.

#### Calculadora de campos

*Calculadora de campos…* rellena un campo (que se crea si no existe) con una expresión, en todos los elementos o solo en los seleccionados. La expresión admite números, textos entre comillas simples, campos (`"especie"`, o el nombre a secas), las variables `$area`, `$perimeter`, `$length`, `$x`, `$y`, `$id` y `$npoints`, las operaciones `+ - * / % ^`, `||` para unir textos, comparaciones, `and`, `or` y `not`, los valores `true` y `false`, y las funciones `round`, `floor`, `ceil`, `abs`, `sqrt`, `ln`, `log10`, `pow`, `min`, `max`, `upper`, `lower`, `trim`, `len`, `concat`, `left`, `right`, `substr`, `replace`, `if` y `coalesce`, y para las fechas `date('2025-03-31')`, `today()`, `year`, `month` y `day`. Cada campo se lee **según su tipo**: los números como números, las fechas como fechas (se comparan por día, también con un texto que se lea como fecha, `fecha > '2025-01-01'`; una fecha más o menos días es una fecha, y la resta de dos fechas da días), los campos sí/no como verdadero o falso, y los de texto y los hipervínculos como texto (`"codigo" = 7` no selecciona un código `007`, y `'10'` va antes que `'7'`). Un valor vacío sigue vacío sea cual sea el tipo. Si el campo ya existe se respeta su tipo y cada valor se comprueba contra él (un texto en un campo numérico, o un decimal en un campo entero, da un error con el número de fila y no cambia nada; `round()` lo resuelve); si el campo se crea, toma el tipo de los valores (fecha, sí/no, entero, decimal o texto). Por ejemplo, `$area / 10000` da la superficie en hectáreas en un sistema proyectado. Las superficies y longitudes están en las unidades de la capa. *Probar* muestra el resultado en las tres primeras filas sin cambiar nada, y si la expresión falla en alguna fila no se modifica ninguna.

Las expresiones, la selección por expresión, las etiquetas y las consultas SQL ven también las demás capas abiertas y las relaciones. **Funciones espaciales**, que miran lo que hay en otra capa (se nombra entre comillas): `overlay_intersects('capa')`, `overlay_within`, `overlay_contains`, `overlay_touches`, `overlay_crosses` y `overlay_disjoint` dan sí o no; con un campo como segundo argumento, `overlay_intersects('capa', campo)` da el valor de ese campo en el primer elemento que cumple. `overlay_count`, `overlay_sum`, `overlay_mean`, `overlay_min`, `overlay_max` y `overlay_concat` agregan un campo de los elementos que intersectan; `overlay_nearest('capa', campo)` da el campo del elemento más cercano y `distance_to('capa')` la distancia al más cercano; `area_overlap('capa')` es la superficie compartida con una capa de polígonos y `length_inside('capa')` la longitud de una línea que cae dentro de ellos. **Funciones de relación**, desde el padre: `rel_count('relación')`, `rel_sum('relación', campo)`, `rel_mean`, `rel_min`, `rel_max`, `rel_concat('relación', campo, separador)` y `rel_first`; desde un hijo, `parent('relación', campo)` da el campo del padre; y `lookup('capa', campo_clave, valor, campo)` busca un valor en otra capa. **Variables** nuevas: `$xmin`, `$xmax`, `$ymin`, `$ymax` y `$num_parts`. Los nombres de campo admiten `tabla.campo`. **Agregados** de un grupo de filas, para las consultas: `count`, `sum`, `avg`, `min`, `max`, `stddev`, `variance`, `median` y `group_concat`.

#### Comprobar topología

*Comprobar topología* abre una ventana que revisa la capa activa. En polígonos busca los **solapes** (superficie común a dos polígonos), los **huecos** (zonas rodeadas de polígonos que ninguno cubre) y las **autointersecciones** (contornos que se cruzan consigo mismos); en líneas, los **cabos sueltos**, es decir, extremos que no tocan ningún otro extremo ni línea. La tolerancia fija la superficie mínima que cuenta como solape o hueco y, en líneas, la distancia a la que dos extremos se tienen por unidos. Pulsar un incumplimiento de la lista selecciona los elementos implicados y acerca el mapa. En la línea de comandos, `hipso topology capa.gpkg` escribe el informe en un CSV (regla, elementos, coordenadas y superficie).

### 9.4 Geometría

El grupo *Geometría* comprueba y modifica la forma de los elementos. Cada herramienta abre su ventana, conserva la tabla de atributos y escribe una capa nueva.

#### Comprobar validez

*Comprobar validez* revisa las reglas habituales de validez (anillos cerrados, sin autointersecciones, huecos dentro de su polígono, partes que no se solapan) y lista las entidades que fallan con el motivo. La orden es `hipso is-valid`.

#### Reparar geometrías

*Reparar geometrías* corrige los polígonos no válidos con la regla par-impar (Ledoux et al., 2014): un lazo se convierte en dos partes y los bordes repetidos se cancelan; las válidas no se tocan. La orden es `hipso make-valid`.

#### Reparar topología

*Reparar topología* (*Vectorial → Geometría*, el panel *Edición* sobre la capa activa y `hipso fix-topology`) corrige los defectos en lugar de listarlos. En **polígonos** hace, por este orden: reparar los no válidos; unir los vértices de polígonos vecinos que están a menos de la *distancia de ajuste* (se agrupan y todos van a su centro) y apoyar en el borde del vecino los que quedan cerca de él, de modo que los bordes comunes coincidan; quitar los solapes según la regla elegida (se queda el polígono mayor, el menor, el primero de la tabla o no se tocan); y rellenar los huecos de superficie igual o menor que *Rellenar huecos hasta* con el vecino con el que comparten más borde. Tras cada operación los vértices que quedan casi iguales se vuelven a unir, y el relleno de huecos se repite hasta que no quede ninguno que se pueda rellenar, porque un hueco rellenado puede dejar otro pequeño a su lado. Al final se vuelve a quitar los solapes que hayan salido. Lo que no se toca queda dicho: los huecos mayores que el máximo (pueden ser un claro real) se cuentan y se dejan, y las superficies diminutas de ruido numérico no se cuentan como defecto. En **líneas**, cada extremo que queda a menos de la distancia de ajuste de otra línea se lleva a su vértice más cercano, o a un vértice nuevo sobre el segmento si está más cerca. Los atributos se conservan, y los elementos que se queden sin geometría se descartan y se cuentan. Conviene empezar con distancias pequeñas, comprobar con *Comprobar topología* qué queda y subirlas si hace falta: una distancia grande mueve vértices que no debían moverse.

Desde el panel *Edición* se abre una ventana sobre la capa activa con la distancia de ajuste, el tamaño máximo de los huecos que se rellenan y la regla de los solapes. Al terminar dice cuántos vértices movió o insertó, cuántos polígonos reparó, en cuántos quitó solapes y cuántos huecos rellenó, y todo se deshace de una vez.

#### Envolvente mínima

De todos los vértices de la capa (o de los de cada elemento) se calcula una de cuatro envolventes. La *convexa* es el polígono convexo más pequeño que los contiene (la cadena monótona de Andrew, 1979). El *rectángulo* es el girado de menor área, que siempre tiene un lado sobre uno de la envolvente convexa (calibres rotatorios, Toussaint, 1983). El *círculo* es el más pequeño que los contiene, que se encuentra con el algoritmo incremental de Welzl (1991) y se dibuja con 128 vértices. La *caja* es el rectángulo alineado con los ejes. Para toda la capa, la capa nueva tiene un polígono con los campos `N` (elementos) y `AREA_M2`; por elemento, un polígono con los atributos de cada uno. Un elemento sin envolvente (un punto suelto, o tres puntos alineados en la convexa y el rectángulo) se deja fuera y se cuenta. La orden es `hipso bounding`.

#### Dividir polígonos con líneas

Cada polígono se parte por las líneas que lo cruzan de lado a lado, una a una y cada una sobre todos los trozos que ya hay: el contorno del trozo y la línea se parten en todos sus cruces y contactos, se quitan los cabos sueltos y cada recinto cerrado cuyo punto interior está en el trozo es un trozo nuevo (y los que caen en un hueco no). Así, dos líneas que solo juntas encerrarían un recinto no lo parten. Una línea que entra y no sale no divide, un polígono que ninguna línea cruza se queda entero y los huecos siguen siéndolo. Cada trozo es un elemento con los atributos del polígono y el campo `PARTE`. Dos puntos, o un punto y una línea, a menos de la tolerancia (1 mm por defecto) son lo mismo, lo que absorbe los redondeos de líneas que debían tocarse y no lo hacen del todo, como los bordes que comparten dos parcelas vecinas dibujadas por separado; una tolerancia mayor une cruces cercanos, y una menor deja sin cerrar lo que quedó a una distancia mayor. La orden es `hipso split-polygons`.

#### Quitar huecos

Un hueco es un anillo contenido en otro, sea cual sea el sentido en que se dibujó. Sin área máxima se quitan todos; con ella, solo los de esa área o menos, que es lo que hace falta para limpiar los huecos pequeños que deja una clasificación, un recorte o una vectorización sin tocar los claros ni los lagos grandes. Los atributos no cambian. La orden es `hipso remove-holes`.

#### Suavizar líneas

Cada pasada sustituye cada segmento por los dos puntos que están a un cuarto y a tres cuartos de su longitud (Chaikin, 1974): los vértices casi se duplican y el trazo converge a una curva suave, de pendiente continua, que queda dentro de la quebrada original. Las líneas conservan sus dos extremos, y los segmentos de los extremos aportan solo el punto del lado del interior (el de tres cuartos), de modo que el trazo no se acorta, como lo suavizan QGIS y otros programas; los anillos de un polígono se suavizan cerrados, y el polígono encoge un poco en cada esquina. Los bordes que comparten dos polígonos solo siguen coincidiendo donde ambos tienen los mismos vértices: en un punto donde se juntan tres vecinos, cada uno corta la esquina a su manera y se abre un hueco; para un mosaico de polígonos conviene simplificar o suavizar antes de formarlo. Pasadas de 1 a 8. La orden es `hipso smooth`.

#### Métricas de forma

Añade a cada polígono diez campos que miden su forma, calculados con su contorno tal cual, sin generalizarlo: una línea muy quebrada tiene más perímetro que la misma forma suavizada, y los índices que lo usan cambian con la escala del dibujo.

| Campo | Qué es |
|---|---|
| `AREA_M2` | Área, sin los huecos |
| `PERIM_M` | Perímetro: el contorno exterior más el de los huecos |
| `PERIM_AREA` | Perímetro entre área (1/m): crece cuanto más borde por unidad de superficie |
| `GRAVELIUS` | Coeficiente de compacidad de Gravelius, `P / (2·√(π·A))`: 1 en un círculo, más cuanto más irregular |
| `POLSBY` | Compacidad de Polsby y Popper (1991), `4·π·A / P²`: 1 en un círculo, hacia 0 cuanto más alargado o con más borde |
| `FRACTAL` | Dimensión fractal del borde, `2·ln(P/4) / ln(A)` (McGarigal y Marks, 1995): 1 en una forma simple, hacia 2 en una compleja; vacío si el área no pasa de 1 m² |
| `EJE_LARGO`, `EJE_CORTO` | Los lados del rectángulo mínimo girado que envuelve al polígono (m) |
| `ELONGAC` | Elongación, `1 − eje corto / eje largo`: 0 en un cuadrado, hacia 1 en una forma lineal |
| `R_GIRO` | Radio de giro: la raíz del momento polar de inercia del área respecto a su centroide entre el área (m); `r/√2` en un círculo de radio `r` |

El rectángulo mínimo se busca con los calibres rotatorios sobre la envolvente convexa, de modo que uno de sus lados va sobre un lado de la envolvente; un polígono múltiple se mide como un conjunto (la suma de sus áreas y perímetros, y un solo rectángulo para todas las partes). Los polígonos sin área reciben los campos vacíos, y un campo del mismo nombre que ya estuviera se sustituye. Un shapefile corta los nombres a 10 caracteres, y todos los de la tabla caben. La orden es `hipso shape-metrics`.


#### Poner altura

Cada vértice toma el valor del ráster en su posición, interpolado entre los cuatro centros de celda más próximos (bilineal), más el desplazamiento que se pida; con `--nearest`, el de la celda que lo contiene, que es lo que hace QGIS y da escalones en un ráster de celda grande. Un vértice fuera del ráster o sobre una celda vacía queda sin dato (`-10³⁸`, el valor de «sin dato» del formato). La capa se escribe en 3D, como GeoPackage o como shapefile (`PointZ`, `PolyLineZ` o `PolygonZ`), con los mismos atributos; en otros formatos no se guardan alturas por vértice. La capa y el ráster han de estar en el mismo sistema de coordenadas.

#### Casco cóncavo

Se triangula con Delaunay el conjunto de vértices y se quitan, desde fuera, los triángulos de borde cuyo lado más largo supera un umbral, empezando por los de lado más largo. El umbral es `mínimo + razón × (máximo − mínimo)` entre los lados de la triangulación: con razón 1 no se quita nada y sale el casco convexo. Un triángulo solo se quita si el contorno sigue siendo un anillo sin tocarse, de modo que no se abren huecos ni se pellizca el casco; por eso el resultado son anillos exteriores sin huecos, y puede haber más de uno si el conjunto tiene piezas sueltas. No hay un único casco cóncavo: la razón se ajusta a la escala de los datos, y conviene probar varias.

#### Simplificar

*Simplificar* (`hipso simplify`) quita vértices con el método de Douglas y Peucker (1973): un vértice se queda solo si se aleja de la recta entre sus vecinos más de la tolerancia, que se da en las unidades de la capa (metros si está en grados). En polígonos, el borde que comparten dos vecinos se simplifica **una sola vez** y los dos lo usan, y los vértices donde se juntan tres o más polígonos no se mueven; así no se abren huecos ni solapes que antes no había. La casilla *Cada contorno por separado* (`--independent`) lo simplifica sin esa precaución, más deprisa pero con la posibilidad de huecos.

#### Paralela

*Paralela* (`hipso parallel`) traza la línea paralela de cada línea a la distancia dada, a su izquierda según se recorre si es positiva y a su derecha si es negativa. Las esquinas exteriores se resuelven con una inglete, que se corta con un bisel si pasa de `--miter` veces la distancia, y los lazos que quedan en las interiores se recortan. Escribe una capa nueva con los atributos de la original.

#### Recortar capa

*Recortar capa* conserva de una capa de puntos, líneas o polígonos lo que cae dentro de los polígonos de otra, o con `--erase` lo que cae fuera; cada pieza conserva los atributos de su elemento y el que no deja nada se descarta. La orden es `hipso clip-vector`.

### 9.5 Tabla

El grupo *Tabla* une columnas a una capa y quita y renombra campos. Sus herramientas abren la ventana que se genera a partir de la orden de la línea de comandos, son además nodos del constructor de flujos y avisan si las capas y los rásteres que combinan están en sistemas distintos, en lugar de mezclarlos.

#### Unir tabla

*Unir tabla* añade a una capa las columnas de una tabla CSV, de texto o de Excel, o los campos de otra capa vectorial, por un campo clave (`--layer-key` y `--table-key`), y reconoce la coma decimal. La geometría del resultado es siempre la de la primera capa, y la de la segunda no interviene (para eso está *Unir por localización*). De cada clave se toma la primera fila que la tenga, de modo que la unión no multiplica elementos; cuando se quiere una fila por cada pareja, la respuesta es una consulta con `JOIN` (apartado 9.8). La orden es `hipso join-table`.

#### Quitar y renombrar campos

*Quitar y renombrar campos* (`hipso fields`, y el menú de la cabecera de cada columna en la tabla de atributos) elimina los campos elegidos y cambia el nombre de otros, y conserva los demás con sus tipos y sus valores. Los campos se eligen en listas con los que tiene la capa, no se escriben. El programa se niega a quitar y renombrar el mismo campo, a dar un nombre vacío y a dar uno que ya existe (sin distinguir mayúsculas). En la tabla de atributos, la simbología y las etiquetas que usaban un campo renombrado siguen usándolo con su nombre nuevo, y las que usaban uno quitado se quedan sin campo.

### 9.6 Geoprocesos

El grupo *Geoprocesos* reúne los procesos entre capas y los que cruzan una capa con un ráster. Todos escriben una capa nueva. Las operaciones booleanas entre polígonos se niegan con entradas inválidas y piden repararlas antes, porque una operación sobre una geometría rota da resultados que parecen correctos y no lo son; la casilla *Reparar antes* (`--make-valid`) lo hace en el mismo paso. Las capas deben estar en el mismo sistema de coordenadas, y la distancia del búfer se da en sus unidades (grados, si es geográfico).

#### Estadística zonal

Para cada polígono, resume las celdas de un ráster cuyo centro cae dentro de él (el CHM medio de cada rodal, por ejemplo): número de celdas, mínimo, máximo, media, suma, desviación típica (de población, dividida entre el número de celdas) y mediana. El resultado es una capa de polígonos, no una tabla aparte: conserva la geometría y todos los campos de la original, y añade un campo por estadístico (`count`, `min`, `max`, `mean`, `sum`, `stddev` y `median`), con un prefijo opcional (`chm_` da `chm_mean`) que además evita pisar campos ya existentes, como exige el límite de 10 caracteres de un shapefile. Un polígono sin celdas queda con recuento 0 y los demás valores vacíos. Con `--positions` se añaden `min_x`, `min_y`, `max_x` y `max_y`, las coordenadas del centro de la celda más baja y de la más alta (la primera, de norte a sur y de oeste a este, si hay empate), que dan la posición de la cima de una copa o del punto más bajo de una parcela. Ráster y polígonos deben estar en el mismo sistema, y si no, el programa lo avisa. En la ventana, con un ráster de varias bandas, se elige la que se resume; la línea de comandos resume rásteres de una banda. La orden es `hipso zonal chm.tif --regions rodales.shp --prefix chm_`.

#### Extraer valores

*Extraer valores* añade a una capa un campo por banda de uno o varios rásteres, con el valor bajo cada elemento (en el punto, o en un punto interior de la línea o del polígono; con `--bilinear` se interpola entre las cuatro celdas más cercanas). La orden es `hipso extract`.

#### Búfer

El *búfer* amplía cada polígono la distancia indicada, o lo reduce si es negativa, con esquinas redondeadas; las entidades que desaparecen al reducirse no se escriben, porque el formato shapefile no admite una forma vacía. Sobre una capa de puntos, el búfer da un círculo de esa distancia alrededor de cada punto, y una distancia de 0 o negativa se rechaza con un mensaje. La orden es `hipso buffer --distance`.

#### Disolver

*Disolver* une las entidades que comparten el valor de un campo (o todas, si no se indica) y añade el campo `n` con cuántas se unieron. La orden es `hipso dissolve --field`.

#### Unión

*Unión* superpone dos capas y entrega las piezas que están en las dos (con los campos de ambas, los de la segunda precedidos por `b_`), solo en la primera y solo en la segunda. La orden es `hipso union`.

#### Intersección

*Intersección* se queda solo con las piezas que están en las dos capas, con los campos de ambas (los de la segunda, con el prefijo `b_`). La orden es `hipso intersect`.

#### Diferencia

*Diferencia* quita de la primera capa lo que cubre la segunda (las piezas conservan los campos de la primera). Exige polígonos válidos. La orden es `hipso difference`.

#### Diferencia simétrica

*Diferencia simétrica* deja lo que está solo en una de las dos (lo de la segunda con sus campos precedidos por `b_`). Exige polígonos válidos. La orden es `hipso sym-difference`.

#### Centroides

*Centroides* da una capa de puntos con el centroide de cada elemento (polígono o línea) y sus mismos atributos. En un polígono cóncavo o con huecos el centroide puede caer fuera de él, y para eso están los *Puntos en superficie*. La orden es `hipso centroids`.

#### Puntos en superficie

*Puntos en superficie* da una capa de puntos con un punto que cae siempre dentro de cada polígono (o sobre cada línea), aunque sea cóncavo o tenga huecos, con los mismos atributos. Sirve para etiquetar o para extraer valores de un ráster. La orden es `hipso surface-points`.

#### Unir por localización

*Unir por localización* copia a cada elemento de la primera capa los campos de los elementos de la segunda que intersectan, contiene, tocan o cruzan (el primer coincidente, o la suma y la media de los campos numéricos), con el campo `n_coinc` que cuenta cuántos coinciden. La orden es `hipso spatial-join`.

#### Voronoi

*Voronoi* (en *Vectorial → Geoprocesos*, y `hipso voronoi` en la línea de comandos) toma una capa de puntos y da una capa de polígonos con la celda de Voronoi de cada punto, es decir, la zona que está más cerca de él que de ningún otro, con los atributos del punto. Sirve, por ejemplo, para repartir el territorio entre estaciones o para medir el área que le toca a cada árbol.

Las celdas de los puntos del borde del conjunto no tienen fin. Sin recorte se dejan fuera, y con *Una caja algo mayor que los puntos* o con una capa de polígonos se cortan por ella. Los puntos repetidos (mismas x e y) cuentan como uno, de modo que el primero conserva la celda y los demás no tienen.

Con *Guardar también las aristas de Delaunay* (`--delaunay`) se escribe otra capa (`…_voronoi_delaunay.gpkg`) con las líneas entre los puntos vecinos de la triangulación. El resultado es un GeoPackage, un shapefile o un GeoJSON, según la extensión.

#### Grupos por densidad

*Grupos por densidad* (en *Vectorial → Geoprocesos → Derivar*, y `hipso dbscan` en la línea de comandos) agrupa los puntos de una capa con DBSCAN (Ester y otros, 1996): un punto con al menos `--min-points` vecinos (él incluido) a una distancia no mayor que `--eps` es núcleo de un grupo; los núcleos que se alcanzan entre sí forman el mismo grupo, y cada punto que queda junto a un núcleo, sin serlo, se une al del núcleo más cercano. Lo que no cumple nada de eso es ruido. A diferencia de las k-medias (*Agrupación*), no hay que decir cuántos grupos son, y encuentra formas cualesquiera, no solo manchas redondas. La capa nueva (`<capa>_dbscan`) lleva todos los campos de la original y un campo entero `cluster`: 0, 1, 2… por orden de aparición del primer núcleo de cada grupo, y −1 para el ruido. La original no se toca. Se agrupan capas de puntos (para líneas o polígonos se calculan antes los centroides) y nubes LAS/LAZ: con una nube sale una capa de puntos, sin el ruido ni los retenidos de la nube, con los campos `cluster` y `clase`, y `--class` agrupa solo una clase. Con `--hulls` se escribe además una capa de polígonos (`<capa>_dbscan_cascos`) con el casco cóncavo de cada grupo, su área y su número de puntos; `--hull-ratio` (0,3 por defecto) va de 0, el más ceñido, a 1, el convexo. El ruido no forma polígono.

Se contrastó con la herramienta equivalente de QGIS (*Agrupamiento DBSCAN*) sobre 710 puntos sintéticos con tres manchas y ruido, con un radio de 12 m y cinco puntos mínimos: los dos programas dan la misma partición (grupos de 298, 201, 116, 6 y 5 puntos, y 84 de ruido); solo cambia la numeración, que en QGIS empieza en 1.

#### Combinar capas

*Combinar capas* junta capas del mismo tipo de geometría en una, con la unión de sus campos y, si se pide, un campo con el archivo de origen de cada elemento. La orden es `hipso merge`.

#### Cercanía

*Cercanía* añade la distancia al elemento más cercano de otra capa, su número de orden y, si se pide, uno de sus campos. La orden es `hipso near`. El resumen estadístico por grupos de un campo ya no tiene botón: está en la pestaña *Estadísticas* del EDA (capítulo 5), y la orden es `hipso summary`.

### 9.7 Conversión

Pasan una capa de un tipo de geometría a otro. Todas conservan los atributos que pueden y escriben una capa nueva.

#### Polígonos a líneas

Cada anillo de un polígono (el contorno exterior y el de cada hueco) pasa a ser una línea cerrada, con los atributos de su polígono y el campo `HUECO`: 0 el contorno exterior, 1 el de un hueco. Sirve para medir o dibujar solo el borde, y para trabajar después con las líneas. Los bordes que dos polígonos comparten salen dos veces, una por cada polígono. La orden es `hipso polygons-to-lines`.

#### Líneas a polígonos

Las líneas de la capa se parten en todos sus cruces y contactos (también cuando una acaba sobre otra, en una T), se quitan los cabos sueltos (las líneas que no cierran nada, de las que se van quitando los extremos mientras haya alguno suelto) y se recorren las caras del grafo plano que queda: cada recinto cerrado es un polígono. Si dentro de un recinto hay otro grupo de líneas sin tocarlo, su contorno exterior es un hueco del primero y su interior, un polígono aparte. Los atributos de las líneas no pasan a los polígonos, porque un recinto lo forman varias líneas: la capa nueva tiene `ID` y `AREA_M2`. Dos puntos, o un punto y una línea, a menos de la tolerancia (1 mm por defecto) son lo mismo: sin eso, los bordes que comparten dos parcelas vecinas dibujadas por separado, que suelen diferir en una fracción de milímetro, dejarían entre ellas cuñas finísimas con su propia fila en la tabla. En una prueba con cinco parcelas catastrales que comparten bordes, pasadas a líneas y devueltas a polígonos, dan las cinco con 1 mm de tolerancia salvo una cuña de 0,1 m² entre dos de ellas, cuyos bordes difieren hasta unos 4 mm a lo largo de 100 m: con 5 mm desaparece, y es lo que conviene subir en un catastro con ese defecto. Una red de 60 × 40 celdas (4 800 segmentos que se cruzan y se tocan en T) da sus 2 400 polígonos en unas milésimas de segundo. La orden es `hipso lines-to-polygons`.

#### Dividir por campo

*Dividir por campo* escribe una capa por cada valor distinto de un campo, por ejemplo un archivo por rodal. La orden es `hipso split`.

#### Vértices a puntos

Cada vértice de una línea o de un polígono es un punto, con los atributos del elemento y los campos `PARTE` (el número de la parte, contado desde 1) y `ORDEN` (el del vértice dentro de la parte). En un polígono no se repite el vértice que cierra el anillo. Con *Solo los extremos* se obtienen únicamente el primero y el último de cada línea (en un polígono no tiene sentido y se rechaza). La orden es `hipso vertices`.

#### Celdas a puntos

Cada celda con valor es un punto, en su centro (*Celdas a polígonos*, en cambio, escribe el cuadrado de la celda). Los atributos son `value`, `col` y `row` (columna y fila desde la esquina superior izquierda, empezando en 0). Las celdas vacías no pasan, y `--min` y `--max` acotan los valores. Una entidad por celda es una capa enorme en un ráster grande: por encima de 20 millones de celdas la orden se niega y pide acotar los valores o recortar antes.

#### Celdas a polígonos

Cada celda con valor es el cuadrado de la celda, con los mismos atributos y los mismos límites que *Celdas a puntos* (`value`, `col` y `row`, `--min` y `--max`, y la negativa por encima de 20 millones de celdas). Las celdas contiguas de una misma clase se juntan en un solo polígono con *Vectorizar*. La orden es `hipso cells-to-polygons`.

### 9.8 Consultas y relaciones

#### Consultas

La ventana *Consultas* reúne tres formas de preguntar a las capas abiertas, *Consulta SQL*, *Estadísticas por grupos* y *Tabla dinámica*; las dos últimas arman por ti una consulta que luego se puede retocar. Las *Relaciones* no son una consulta: se definen aparte (grupo *Tabla*) y se usan en las expresiones.

#### Consulta SQL

Las consultas trabajan sobre las capas abiertas tal como están en memoria, con las ediciones sin guardar. Se entiende un subconjunto de `SELECT` que cubre lo que se hace con tablas de atributos: `SELECT [DISTINCT] columna [AS nombre], …`, `FROM "capa" [AS alias]`, cualquier número de `[INNER | LEFT] JOIN "otra" ON a.clave = b.clave`, `WHERE`, `GROUP BY`, `HAVING`, `ORDER BY expresión [ASC | DESC]` y `LIMIT n`. Los nombres de capa con espacios o signos van entre comillas dobles; `*` y `alias.*` expanden los campos. Las columnas, las condiciones y los criterios de orden son expresiones de la calculadora de campos (apartado 9.3), con sus variables y sus funciones espaciales y de relación.

El `JOIN` por igualdad (`a.x = b.y`) se resuelve con una tabla de claves, y es la forma de recorrer una relación de uno a muchos: cada fila de la tabla de la izquierda se repite por cada fila relacionada de la derecha, y con `LEFT JOIN` se conservan las que no tienen pareja, con las columnas de la derecha vacías. Las claves se comparan como en las relaciones: sin distinguir mayúsculas y los números como números. Con otra condición (`ON a.parcela = p.id AND a.altura > 10`) se prueban los pares, hasta dos millones, y solo con `INNER JOIN`. Los campos de una tabla se citan como `alias.campo` y, si el nombre no se repite, también a secas; el campo de otra tabla de igual nombre se ve solo con su alias.

Una consulta con agregados (`count`, `sum`, `avg`, `min`, `max`, `stddev`, `variance`, `median`, `group_concat`) o con `GROUP BY` da una fila por grupo, en el orden en que aparecen los grupos; sin `GROUP BY`, una sola fila para toda la tabla, también cuando no queda ninguna fila (`count` da 0). Los agregados ignoran los valores vacíos, y `count(*)` cuenta filas. Un agregado puede ir dentro de una operación (`sum(altura) / count(*)`). `ORDER BY` admite el alias de una columna. La geometría de la primera tabla se lleva al resultado con `geometry` o `*`; con un `JOIN` por cada fila resultante se lleva la del padre, repetida.

#### Estadísticas por grupos

*Estadísticas por grupos* es una consulta que arma la ventana. Da `count(*)` (la columna `n`) y cada estadística de cada campo, agrupando por los campos elegidos y ordenando por ellos.

#### Tabla dinámica

La *tabla dinámica* es otra consulta armada por la ventana. Pide los valores distintos del campo de columnas y arma una columna por cada uno con `agregado(if(columna = valor, campo, ''))`, de modo que un agregado como la media solo cuenta las filas de esa columna; la columna *Total* agrega todas las filas del grupo. El texto de la consulta que sale se puede retocar en *Consulta SQL*.

#### Relaciones

Las relaciones de uno a muchos son una lista de nombres con su capa y su campo del padre y su capa y su campo de los hijos; se guardan en el proyecto. En la línea de comandos se dan con `--relation NOMBRE=PADRE.campo>HIJA.campo`. Desde una capa padre, `rel_*` agrega un campo de las filas hijas que comparten clave; desde una hija, `parent` lee un campo del padre. Un valor de clave vacío no empareja con nada.

En la línea de comandos: `hipso query` (con `--layer` por cada capa, que se llama como su archivo sin la extensión), `hipso group-stats` y `hipso pivot` escriben un CSV o, si la consulta pide la geometría, una capa.

## 10. Rutas y formatos

Este capítulo reúne las reglas de dónde se escribe cada resultado y qué formatos se leen y se escriben, porque de ambas cosas depende que un flujo de trabajo sea repetible.

Los resultados van a la misma carpeta que la entrada, con otro nombre, salvo que se elija otra: todas las ventanas de herramientas tienen la fila *Guardar en*, con una carpeta de resultados que es la misma para todas (la que se fija en el catálogo para el proyecto; vacía, significa junto al original), y en la línea de comandos se indica con `--results-dir`. Los procesos que necesitan el MDT, el CHM o el MDS de una nube (las métricas, el CHM, el corredor, los volúmenes…) los buscan por nombre (`nube_mdt…`, `nube_chm…`, `nube_mds…`; el de otra nube no vale nunca). Miran en la carpeta de resultados del proyecto, en la carpeta de la propia nube y entre los rásteres cargados en el mapa, y se quedan con el más reciente de los que encuentren. Así un MDT guardado en cualquier otra carpeta se encuentra con solo cargarlo. Una ejecución nunca hereda la ruta de otra ni sobrescribe sin avisar. Si se elige a mano una ruta que ya existe, la ventana pide confirmación o pide otro nombre, y una salida que coincida con una de las entradas se rechaza siempre. Las tablas (métricas, árboles, unidades de muestreo) se escriben como capa vectorial, con el sistema de coordenadas de la nube, como CSV o como ambos. Las capas de resultados son GeoPackage, un archivo por resultado, con los nombres de campo completos y sin límite práctico de tamaño. Quien necesite shapefile lo pide dando a la salida la extensión `.shp` (o con `--shapefile`), y entonces los nombres de campo se acortan a 10 caracteres y `<nombre>_campos.txt` explica cada uno. Toda salida de métricas lleva la fecha de captura (`Date`), sacada del tiempo GPS de los puntos (o de la hora Unix, si el escáner la usa, como GeoSLAM: una fecha futura no puede ser la de captura).

### Formatos que se leen

Las nubes admitidas son LAS/LAZ (incluido COPC, que además se lee solo en la parte que hace falta), PLY (ASCII o binario) y E57, el formato de intercambio de los escáneres terrestres y móviles. En E57 cada escaneo se coloca con su pose, las coordenadas esféricas se pasan a cartesianas, el color y la intensidad se guardan en 16 bits y cada punto lleva el número de su escaneo como ID de fuente. PLY y E57 se convierten a LAZ, con *Abrir* en el programa o con `hipso import`. También se leen ASCII `x y z` y, entre los vectores, GeoPackage, shapefile y GeoJSON. Un PLY con las propiedades de escala, giro, opacidad y color de grado cero (`scale_0`, `rot_0`, `opacity`, `f_dc_0`) no es una nube de puntos, sino una escena de Gaussian Splatting, y se abre en el visor de escenas en lugar de convertirse a LAZ; lo mismo ocurre con el formato `.splat` (32 bytes por gaussiana). De un LAS 1.4 se lee el sistema de coordenadas y los atributos adicionales aunque el archivo los guarde en un registro extendido tras los puntos, y los archivos que se escriben a partir de él los llevan como registros normales. Un registro de atributos adicionales no admite más de 341 atributos: con más, HIPSO lo dice y no escribe el archivo.

Entre los rásteres, el GeoTIFF se lee también en sus variantes Cloud Optimized y BigTIFF, y el ASCII grid. Los mosaicos virtuales de GDAL (`.vrt`) se abren como un ráster más, y solo se leen los archivos de origen que toca la ventana pedida. Se admiten los que unen o apilan rásteres, pero no los VRT deformados, las bandas calculadas o filtradas, las tablas de color aplicadas a una fuente, un VRT dentro de otro, las rutas `/vsi` ni las imágenes giradas o de píxeles no cuadrados. El JPEG 2000 (`.jp2`, `.j2k`, `.j2c`) es la forma en que vienen las bandas de Sentinel-2, y se lee con código propio en Rust, sin librerías externas: se admiten la georreferencia GMLJP2 (la de Sentinel-2) y GeoJP2, las bandas de 8 a 16 bits y el color de las imágenes TCI. Solo se decodifican las teselas de la ventana pedida, y se usan las vistas reducidas que el propio archivo lleva (cada nivel divide el tamaño por dos), de modo que abrir una banda de 10 m es inmediato. Los valores salen tal cual vienen (en Sentinel-2, el número digital; el 0 es 'sin dato' pero no se enmascara). En el ASCII grid, un valor infinito cuenta como celda sin dato, igual que en los GeoTIFF.

El PNG y el JPEG se leen con su archivo de coordenadas (`.pgw`/`.pngw`/`.wld` y `.jgw`/`.jpgw`/`.wld`; el `.prj` da el sistema). ENVI admite `.bil`, `.bsq`, `.bip`, `.img` y `.dat` con su `.hdr`, y los `.flt` de Esri, y las teselas SRTM `.hgt` se reconocen por su nombre (tipo `N37W006`). Estos formatos se leen enteros en la memoria, por lo que son para imágenes de tamaño normal, y una ortofoto enorme conviene en GeoTIFF o JPEG 2000.

No se leen ECW (formato propietario: solo se lee con un SDK que no es de código abierto, y un programa en Rust puro no puede llevarlo; se convierte con QGIS, GeoLibre o RustGis, por ejemplo en QGIS con *Ráster → Conversión → Traducir*), MrSID, Imagine `.img`, NetCDF, HDF o GRIB. Un JPEG 2000 con cambios de progresión (POC) o cabeceras de paquetes empaquetadas tampoco se lee (no los usa Sentinel-2), y una imagen girada o con píxeles no cuadrados exige remuestrearla antes.

### Tablas

Los archivos CSV, TSV y XLSX (la primera hoja) se abren con *Abrir* como una capa **sin geometría**: no se dibuja en el mapa, pero está en el panel *Contenido*, se ve y se edita en la tabla de atributos, se grafica en el EDA y puede usarse en las herramientas que piden una tabla. El separador se detecta solo, y se aceptan la coma decimal y el punto decimal. Cada columna toma el tipo que dicen sus valores (número, fecha, texto…), y un valor que no encaja en él queda vacío. Las tablas de texto se leen con cualquier fin de línea, también el de las exportaciones «CSV (Macintosh)» de las hojas de cálculo, que usan solo el retorno de carro.

### GeoPackage

La lectura de un `.gpkg` con varias tablas de objetos abre la ventana *Tablas del GeoPackage*, donde se elige cuáles se cargan (con varios archivos a la vez, la ventana sale una vez por archivo; un resultado de un proceso se abre con todas sus tablas). Cada una es una capa (`archivo · tabla`) con sus atributos, y cada tabla se reproyecta desde su propio sistema de coordenadas, aunque las tablas del mismo archivo tengan sistemas distintos. Sirven como unidades de muestreo o de gestión en el recorte, las métricas y el resto de herramientas. El archivo se lee entero en memoria (límite de 2 GB).

La escritura se produce al guardar una capa vectorial (o una capa nueva) con la extensión `.gpkg`. Se escribe un GeoPackage con la tabla de objetos, sus atributos, su geometría y su sistema de coordenadas (EPSG), y un índice espacial R-tree (`rtree_*`). El escritor es propio, en Rust puro, sin SQLite ni GDAL, y el resultado se ha validado abriéndolo con SQLite y con GDAL. Un archivo nuevo lleva una tabla, con el nombre del archivo; una capa leída de un GeoPackage se guarda sobre su propia tabla (véase *Guardar la edición*).

### GML

Se leen archivos GML 2 y GML 3 (3.1 y 3.2, el de INSPIRE) con colecciones de elementos (`featureMember`, `member`): puntos, líneas, polígonos con huecos, curvas y superficies de segmentos rectos y sus colecciones, con los atributos simples y los anidados, que se aplanan. El sistema de coordenadas sale del `srsName` de la geometría. Un `srsName` en forma de `urn:ogc:def:crs:EPSG::4258` o de dirección de `opengis.net` da las coordenadas geográficas en latitud y longitud, como fija EPSG, y se ponen en el orden de x e y; con el nombre corto `EPSG:4326` vienen en longitud y latitud. Un archivo con elementos de más de un tipo de geometría deja fuera los que no son del tipo del primero y los cuenta. Un GML de más de 1 GiB no se lee entero. Esta lectura es la que usan los servicios WFS.

### KML y KMZ

Se leen y se escriben `.kml` y `.kmz` (un zip con un `doc.kml`). KML va siempre en longitud y latitud (WGS 84, EPSG:4326), así que al abrirlo se pasa al sistema de la nube como cualquier otra capa, y al guardar se pasan los vértices a longitud y latitud. Se leen los *Placemark* con puntos, líneas y polígonos (con huecos), también dentro de *MultiGeometry*; `name` y `description` pasan a campos con esos nombres, y los datos de `ExtendedData` (`Data` y `SimpleData`) a un campo cada uno. Como una capa tiene un solo tipo de geometría, se queda con el del primer elemento y cuenta los demás como omitidos. Las altitudes, los estilos, las carpetas, las superposiciones y los modelos 3D no se leen ni se escriben. Una capa sin sistema de coordenadas conocido y con coordenadas proyectadas no se puede guardar como KML: se guarda como GeoPackage o se le asigna antes un sistema.

### GPX

Se leen y se escriben `.gpx` (GPX 1.1, el formato de los receptores GPS). Va siempre en longitud y latitud (WGS 84, EPSG:4326), así que al abrirlo se pasa al sistema de la nube como cualquier otra capa. Un GPX mezcla puntos de paso (`wpt`), rutas (`rte`) y trazas (`trk`), y una capa tiene un solo tipo de geometría: se lee lo que más pesa, trazas si las hay, si no rutas y si no puntos de paso. Cada traza es un elemento, con una parte por cada `trkseg`. Los campos son `name`, `cmt`, `desc`, `src`, `type`, `sym`, `number`, y `ele` y `time` en los puntos de paso. Al guardar, los puntos pasan a puntos de paso y las líneas a trazas, con los vértices en longitud y latitud; un polígono no tiene equivalente en GPX y se rechaza con un mensaje. Las alturas de los vértices de una traza no se leen ni se escriben.

### FlatGeobuf

Se leen y se escriben `.fgb` (FlatGeobuf 3), un formato binario que guarda las geometrías con un índice espacial en el propio archivo. HIPSO lo lee entero, sin usar el índice, y lo escribe con un árbol R empaquetado en orden de Hilbert (nodos de 16), el que esperan otros programas para filtrar por una caja sin leer todo el archivo; por eso los elementos salen en un orden distinto al de la capa de origen. Se conservan el sistema de coordenadas (cuando es un código EPSG), los huecos de los polígonos, las geometrías de varias partes y los campos con su tipo: entero, decimal, sí/no, fecha y texto. Las alturas y las medidas no se leen, ni tampoco las geometrías curvas y los poliedros, que se rechazan con un mensaje. Los elementos de otro tipo de geometría que el de la capa se cuentan como omitidos.

### GeoParquet

Se leen y se escriben `.parquet` y `.geoparquet`, con un lector y un escritor propios de Apache Parquet. La capa necesita una columna de geometría en WKB, la que nombra el metadato `geo` de GeoParquet o, sin él, una llamada `geometry`, `geom`, `wkb_geometry` o `the_geom`. El sistema de coordenadas sale del metadato (un `id` EPSG en PROJJSON; si no hay clave `crs`, GeoParquet dice que es WGS 84; si es `null`, la capa queda sin sistema y se pregunta como en cualquier otra). Se leen las columnas planas de tipo entero, decimal, sí/no, texto, fecha, marca de tiempo y decimal fijo, con los valores nulos como campos vacíos; las columnas anidadas (listas y estructuras, como la caja `bbox` de GeoParquet 1.1) se dejan fuera. La compresión puede ser ninguna, Snappy, Gzip o Zstandard, y las páginas, planas, con diccionario o RLE; un archivo con otra compresión (LZ4, Brotli) o con codificaciones delta se rechaza diciendo cuál. No se lee la geometría nativa de GeoParquet 1.1 (coordenadas en estructuras), solo WKB. Los grupos de filas se decodifican en paralelo, por lo que un archivo escrito con varios (lo habitual) se lee más deprisa. Se escribe también: sin compresión y con codificación plana, que cualquier lector admite, con un grupo de filas por cada 131 072 elementos, los campos como columnas opcionales (los vacíos son nulos; el entero, el decimal, el sí/no y la fecha conservan su tipo) y la geometría en WKB en la columna `geometry`, con los huecos y las partes de cada polígono. El sistema de coordenadas va en PROJJSON completo para WGS 84 (que se omite, como manda la especificación), ETRS89, ED50 y las zonas UTM de ETRS89, WGS 84 y ED50; para cualquier otro código el archivo declara `crs` nulo y guarda el código en una clave propia (`hipso_epsg`) que HIPSO lee al abrirlo, pero que otros programas ignoran, así que en ellos hay que asignar el sistema a mano. Cuando solo hace falta mover datos entre programas, GDAL copia de Parquet a Parquet sin pasar por el modelo de entidades y es bastante más rápido (0,7 s frente a 3,6 s con dos millones de puntos).

Se contrastó con GDAL sobre 710 puntos con enteros, decimales, textos con nulos, fechas y sí/no, escritos con las cuatro compresiones y varios grupos de filas, y sobre polígonos con huecos: todos los valores y coordenadas coinciden. Con dos millones de puntos con Zstandard (102 MB), leer el archivo y escribirlo como GeoJSON tarda 5,0 s en HIPSO y 8,0 s en la herramienta de GDAL.

### DXF

Se leen y se escriben los `.dxf` en ASCII; los binarios se rechazan, con la indicación de guardarlos como ASCII, y los `.dwg` no se leen. Un dibujo mezcla de todo y una capa tiene un solo tipo de geometría, así que se queda con el que más pesa (polígonos si dominan las figuras cerradas, si no líneas, si no puntos) y cuenta como omitido el resto. Se leen puntos, líneas, polilíneas (con sus arcos, que se parten en segmentos de 5°), círculos, arcos, elipses, caras 3D y sólidos, rellenos (`HATCH`, con sus huecos, cuando el contorno es de polilíneas, rectas o arcos) y textos (`TEXT` y `MTEXT`, como puntos con el texto, sin los códigos de formato). Los bloques se expanden donde se insertan, con su escala, giro y punto base, hasta ocho niveles de profundidad. Las splines, las cotas y las alturas no se leen. Los campos son `Layer`, `Color`, `Linetype` y `Text`. Un DXF no declara su sistema de coordenadas, así que la capa queda sin sistema y se pregunta, como un shapefile sin `.prj`.

También se escribe (AutoCAD 2000, ASCII): los puntos como `POINT`, las líneas como `LWPOLYLINE` y los polígonos como `HATCH` sólido con un camino por anillo, de modo que los huecos siguen siéndolo al volver a leerlo. El campo `Layer`, si la capa lo tiene, da la capa del dibujo de cada elemento (sin los caracteres que el formato prohíbe ni los que no son ASCII, que pasan a «_») y `Color` (de 1 a 255), su color; el resto de los atributos no caben en un DXF y se pierden, y por eso guardar una capa que se leyó de otro formato avisa antes. Las coordenadas van tal cual, sin sistema de coordenadas. Se comprobó con GDAL: los polígonos con hueco, las líneas y los puntos se leen con la misma geometría.

### Formatos que se escriben

Se escriben LAS/LAZ, COPC (*Exportar puntos* en formato COPC, o `hipso copc`), escenas de Gaussian Splatting en `.splat` (*Exportar puntos* en formato *Gaussian Splatting*), GeoTIFF, GeoPackage, shapefile, GeoJSON, GML, KML/KMZ, GPX, FlatGeobuf, GeoParquet, DXF, CSV y PNG, además de los mosaicos virtuales `.vrt`. Para el GeoTIFF, *Mosaico*, *Crear multibanda*, *Igualar rásteres* y `hipso cog` escriben Cloud Optimized GeoTIFF, con teselas de 512 y vistas reducidas con todos los directorios al principio del archivo, y `cog` acepta también imágenes de varias bandas, de cualquier tamaño. La compresión del COG es JPEG (imágenes de 8 bits y tres bandas) o deflate (todo lo demás). **No se admiten zstd ni LERC**: ambas exigirían una dependencia escrita en C, y HIPSO está escrito en Rust sin ellas para que se compile y se distribuya en cualquier sistema sin bibliotecas externas. Un COG con zstd o LERC se puede producir fuera de HIPSO a partir del GeoTIFF que escribe.

El GeoJSON se obtiene guardando una capa con esa extensión, o con `hipso geojson`, que convierte una capa a GeoJSON y un GeoJSON a GeoPackage, y lleva el sistema de coordenadas en el miembro `crs`.

Los archivos que están solo en la nube (OneDrive, iCloud) y no se han descargado no se pueden leer, y el programa lo indica; hay que descargarlos antes.

### Sistemas de coordenadas

Si lo que se combina está en sistemas distintos (nubes entre sí, con el MDT, con rásteres o con unidades de muestreo y muestras en GeoPackage, shapefile o GeoJSON), HIPSO lo pasa al sistema de la primera nube y lo dice en el informe: '"mdt.tif" estaba en ETRS89 / UTM 29N (EPSG:25829) y se ha pasado a ETRS89 / UTM 30N (EPSG:25830)'. Las nubes y los rásteres se convierten en copias temporales (que se borran al acabar) y las unidades de muestreo en memoria, y si todo está ya en un sistema no se hace nada. Las transformaciones son las de PROJ, con las mallas del IGN y del ICGC para ED50 a ETRS89 (Península, Baleares y Cataluña) y el geoide EGM08-REDNAP (Península y Canarias) incluidos en el programa. El motor es global, y fuera de España se comprueba contra PROJ con `scripts/check_world_crs.py` (Estados Unidos, Canadá, Portugal, Francia, Alemania, Reino Unido, Japón, Chile y Australia, con diferencias de 0,001 m como máximo en los casos que no necesitan rejillas adicionales). Cuando una transformación no puede hacerse con la mejor operación (falta una rejilla, el punto cae fuera de su cobertura, no hay ajuste de datum), no entrega un valor aproximado en silencio: se detiene con un error, salvo que se acepten las aproximaciones.

**Por defecto solo cambian X e Y**, y las alturas se conservan; para cambiarlas se pide expresamente una referencia vertical (apartado 8.2, *Reproyectar*, con `--vertical-in` y `--vertical-out`). Entre husos, un ráster mantiene su celda (por ejemplo 1 m) y se remuestrea con el método elegido (por defecto, bilineal, o vecino más cercano si sus valores son enteros: clases), por franjas y con todas las bandas. Una nube convertida cuesta una pasada sobre ella, de modo que para trabajar mucho con ella conviene convertirla una vez con `hipso reproject nube.laz -o nube_25830.laz --to 25830` (también vale para rásteres; con `--from` se indica el sistema de un archivo que no lo declara). En las nubes LAS 1.4 con formato de punto 6 o superior, cuando se pide una referencia vertical, el sistema se escribe como WKT compuesto (horizontal y vertical, con el bit de WKT de la cabecera), que es lo que ese formato prevé; en los formatos anteriores se declara en las claves GeoTIFF, como hasta ahora.

#### Rejillas de otros países

HIPSO lleva incorporadas solo las rejillas de España (ED50 a ETRS89 y el geoide EGM08-REDNAP). Los ajustes de datum y los geoides de otros países (por ejemplo, NAD27 a NAD83 en Estados Unidos con NADCON, o OSGB36 a ETRS89 en Reino Unido con OSTN15) necesitan sus rejillas, y no se prueban dentro del programa. Quien las necesite en su distribución las añade así:

1. Descargar la rejilla del repositorio PROJ-data (<https://cdn.proj.org>), que ofrece GeoTIFF (`.tif`), NTv2 (`.gsb`) y GTX (`.gtx`); por ejemplo, `us_noaa_conus.tif` para NAD27 a NAD83 en Estados Unidos continentales, y `uk_os_OSTN15_NTv2_OSGBtoETRS.tif` para OSGB36 a ETRS89 en Reino Unido.
2. Guardarla en una carpeta y añadirla en *Proyecto → Ajustes → Rejillas de transformación → Carpetas con rejillas* (una por línea), o apuntar a ella con la variable de entorno `HIPSO_GRID_DIR` (varias carpetas, separadas como en `PATH`) antes de abrir HIPSO o de lanzar `hipso`. También se leen las carpetas de `PROJ_DATA` y `PROJ_LIB`, y el directorio de usuario de PROJ donde escribe `projsync`.
3. Alternativamente, con *Descargar las rejillas que falten de la CDN de PROJ* en *Sí* (o `HIPSO_NETWORK=ON`) el programa descarga la rejilla que le falta, leyendo solo los bloques necesarios; con *Descargarlas enteras* (o `HIPSO_GRID_DOWNLOAD=YES`) la descarga entera a la *Carpeta de las rejillas descargadas* (`HIPSO_GRID_CACHE`) y las siguientes veces la encuentra allí.
4. Comprobar el resultado: sin la rejilla, la herramienta rechaza la transformación o, si se aceptan las aproximaciones, cuenta cuántos puntos pasaron por una operación menos precisa (véase *Reproyectar*). Con la rejilla instalada no debe aparecer ese aviso.

Los límites son los siguientes. *Igualar rásteres*, *Reproyectar*, *Apilar*, *Mosaico* y la *Calculadora* reproyectan al sistema de la referencia (o del primer ráster) los rásteres que estén en otro, siempre que ambos lo declaren; si uno no lo declara, no se puede comprobar y el resultado lo advierte. No se convierten nubes desde o hacia grados. ED50 en Canarias no está definido y no debe usarse. Si un archivo no declara su sistema, no se puede comprobar y el resultado lleva un aviso, y ETRS89 y WGS 84 del mismo huso se consideran equivalentes y solo avisan (difieren en torno a un metro). En la lista de capas, un ⚠ marca la nube o la capa cuyo sistema no coincide con el de la primera nube.

## 11. Rendimiento y memoria

El rendimiento de HIPSO descansa en una decisión de diseño, que consiste en no cargar nunca la nube entera, y todo lo que sigue es una consecuencia de ella.

Las nubes grandes no se cargan enteras: la vista dibuja una muestra (*Máx.* en *Ver → Visualización*) y los procesos leen en flujo. Un LAZ que necesita varias pasadas se descomprime una vez a un archivo temporal que se borra al terminar, y por eso hay que dejar espacio libre en el disco temporal (la nube sin comprimir). El tamaño de tesela y el búfer se ajustan en *Teselas y rendimiento*, y la memoria es aproximadamente (núcleos × tesela). Con teselas de 250 m y 30 m de búfer, un equipo de 16 GB trabaja sin problema con nubes de cualquier tamaño.

### Tamaño máximo de un ráster

Un ráster en memoria admite hasta 2^29 celdas (unos 537 millones, 2 GiB de datos). Con una celda de 1 m son unos 23 000 × 23 000 m, mucho más que una hoja o que el área de un inventario por masas. Si una zona o una celda más fina lo supera, HIPSO lo dice y pide usar una celda mayor o dividir la zona en teselas (capítulo 12); no está previsto trabajar con rásteres mayores.

Los pasos se reparten en dos grupos según su consumo. Son en flujo (memoria casi constante) la información, el MDT por *media por celda*, el CHM por máximo, el MDS por máximo, las métricas, el recorte, la exportación (también a LAZ y normalizada), el adelgazado y los duplicados. Son por teselas (memoria = núcleos × tesela) la clasificación, el MDT por TIN o IDW, el MDS por TIN o IDW y el CHM *pit-free*. Para trabajar solo con lo que está en pantalla, se seleccionan los puntos y el proceso se aplica solo a ellos.

Las capas vectoriales grandes se dibujan como una imagen y se seleccionan con un índice R-tree (capítulo 9). En la vista en planta, la nube se dibuja con un lienzo atómico compartido, y mover la vista pasó de 49,5 ms a 18,4 ms. En OBIA, las claves de borde se cuentan por bloques, sin acumular un gigabyte de memoria.

Un archivo COPC es un LAZ cuyos bloques son los nodos de un octree. Al recortar con unidades de muestreo se leen solo los nodos que tocan las unidades de muestreo (en una nube de 50 millones de puntos, una ventana de 100 × 100 m lee el 4 % de los puntos), y al mostrarla con decimación se leen solo los primeros niveles del árbol (89,9 millones de puntos en 0,25 s en lugar de recorrerlos todos). Al acercar la vista, la ventana se vuelve a leer a más detalle en segundo plano (apartado 4.2), y ese mecanismo sirve también para cualquier LAS/LAZ gracias a la copia COPC que el programa guarda en su caché. El resto de las herramientas lo leen como un LAZ normal.

## 12. Trabajar con miles de teselas

Un vuelo es una colección de cientos o miles de hojas (por ejemplo, las de 2 × 2 km del PNOA), y el programa las trata con ocho reglas que conviene conocer antes de lanzar un lote.

Cada hoja se procesa por separado y da su propio resultado. Si una hoja falla, el proceso se detiene con el mensaje del error y se borra lo parcial de esa hoja (las hojas ya terminadas se conservan), y no hay límite de hojas porque nunca se mantienen varias en memoria a la vez. Solo se cargan como hojas las que se quieran ver, ya que para procesar no hace falta abrirlas: en la línea de comandos se pasa la lista de archivos y no se dibuja nada, y la interfaz sirve para probar los parámetros en una o dos hojas. Antes de lanzar el lote se prueba en una hoja representativa (con relieve, bosque cerrado y claros), donde se elige el método de suelo, el tamaño de celda y las alturas. Como entrada conviene usar LAZ, que pesa unas 5 veces menos y se descomprime en paralelo.

Las salidas llevan el nombre de la hoja (`hoja_mdt_1m_tin.tif`) y van a la carpeta de cada hoja. Una ejecución nueva no sobrescribe, sino que crea `_2`, `_3`…, y para repetir un lote se usa otra carpeta de resultados o se borra lo anterior. Respecto a la alineación entre hojas, los centros de las celdas de las métricas están en múltiplos del tamaño de celda, de modo que el borde de la hoja cae casi siempre a mitad de una celda: esa celda sale en las tablas de las dos hojas, cada una con la mitad de sus puntos, y sus recuentos, percentiles y cobertura no valen. Se resuelve con `--neighbors` (véase *Sin costura en los bordes*), que da a cada celda todos sus puntos y la escribe una sola vez.

El MDT y el CHM pueden dar además un mosaico de todas las hojas (casilla o `--mosaic`), y para el resto de rásteres se usa *Mosaico* en Ráster; los mosaicos de miles de hojas se escriben por franjas comprimidas, sin cargar las imágenes enteras. En cuanto a los bordes, la clasificación por teselas usa un búfer alrededor de cada tesela *interna* de la hoja, pero en el borde de la hoja no hay vecinos al otro lado. Para que los bordes salgan como los daría todo el bloque está la opción de las hojas vecinas, que se explica más abajo.

### Antes de lanzar el lote: `hipso catalog`

Lee solo las cabeceras de las hojas (sin leer ningún punto, así que mil hojas tardan un segundo) y dice si forman un teselado que se pueda procesar: sistema de coordenadas distinto o sin declarar, referencia vertical distinta, hojas idénticas que contarían los puntos dos veces, solapes (y si son tan grandes que parecen pasadas de vuelo y no un teselado), huecos rodeados de hojas, formatos de punto distintos que pierden hora GPS o color, y LAZ sin índice espacial. Acepta archivos o una carpeta, y acaba con código 1 si hay errores (sistemas distintos, hojas repetidas, archivos ilegibles). `--tolerance` (1 m) es lo que pueden solaparse o separarse las hojas sin que cuente.

### Sin costura en los bordes

Con `--neighbors M` (en la interfaz, *Hojas vecinas hasta (m)*; 50 por defecto; 0 apaga la opción) en `classify`, `dtm`, `dsm`, `chm` y `metrics`, cada hoja se calcula con las hojas que están a menos de M metros y se queda solo con lo suyo: los bordes salen como los habría dado todo el bloque. Está activada por defecto, con 50 m, y cuesta leer también las vecinas (a lo sumo ocho por hoja; la memoria sube lo de una hoja y sus vecinas, no la del vuelo). Qué hace en cada herramienta:

- **Clasificar:** el filtro de suelo, el de ruido y el de edificios ven lo que hay al otro lado del borde (un edificio cortado por el borde no se toma por suelo, ni un pájaro partido en dos por ruido aislado). Solo se clasifican y se escriben los puntos de la hoja. Con M igual al búfer de las teselas (30 m) basta.
- **MDT, MDS y CHM por triangulación (TIN, IDW, sin huecos):** la triangulación llega más allá del último punto de la hoja, y el resultado se recorta a su extensión. El CHM usa también los MDT de las vecinas para el suelo de sus puntos (si una vecina no tiene MDT, se sigue sin ella).
- **MDS y CHM por máximo:** el máximo de una celda no depende de las vecinas, así que solo se usa la opción si se rellenan las celdas vacías o se suaviza; sin ellas el resultado sería idéntico y no se lee nada de más.
- **Métricas:** cada celda es de una sola hoja (la que contiene su centro; en la franja entre dos extensiones, la más cercana) y recibe todos sus puntos, también los de la vecina; el MDT se amplía con los de las vecinas. Se usa al menos una celda de distancia.
- **Coste medido** (cuatro hojas PNOA de 1 km, 51 millones de puntos, 10 núcleos): sin la opción no cambia nada, y con `--neighbors 30` la memoria es la misma y el tiempo sube una lectura de cada hoja (en un bloque grande es una sola, no una por vecina, porque antes de procesar se cortan de cada hoja las franjas que sus vecinas necesitan): clasificar de 11 s a 14 s, MDT de 6 s a 9 s, MDS por TIN de 6 s a 9,5 s, CHM sin huecos de 6,5 s a 10 s y métricas de 4,5 s a 7 s.
- **Límite:** en el borde exterior del bloque no hay vecinas, y los huecos rellenados por interpolación allí siguen dependiendo de lo que haya dentro. Las hojas deben estar en el mismo sistema de coordenadas (`hipso catalog` lo comprueba) y no solaparse (un solape cuenta dos veces los puntos).

El ejemplo siguiente usa la línea de comandos en PowerShell (en Linux y macOS es igual, con comodines).

```
$hojas = Get-ChildItem hojas\*.laz
hipso info $hojas
hipso catalog hojas\
hipso classify $hojas --ground csf --noise isolated
hipso dtm $hojas --surface tin --cell 1
hipso dsm $hojas --method tin --cell 0.5
hipso chm $hojas --cell 0.5 --method pitfree
hipso metrics $hojas --cell 20 --strata
```

Los comandos que reciben varias hojas dan un resultado por hoja. Para paralelizar entre máquinas, se reparten las hojas en lotes y se lanza un proceso por lote y por carpeta de resultados.

## 13. El constructor de flujos

Encadenar los pasos de un trabajo (clasificar, MDT, CHM, árboles, métricas) obliga a repetirlos con cada zona. La pestaña *Flujos* los dibuja como un grafo: cada herramienta es un **nodo**, cada archivo que una produce y otra consume es un **hilo**, y el flujo entero se guarda en un archivo `.model.json` que se vuelve a ejecutar sobre otros datos.

### La paleta, los nodos y los puertos

A la izquierda está la paleta, con las herramientas en las mismas familias y grupos que el panel de herramientas y un buscador, y las entradas (*Archivo…*, *Carpeta de hojas…* y *Del mapa…*, que toma una capa o nube ya cargada). Un clic añade un nodo en el centro del lienzo. Cada herramienta muestra como **puertos** sus opciones que reciben archivos (la nube, el MDT, el polígono…), con un asterisco los obligatorios; se arrastra desde el puerto de salida de un nodo hasta uno de entrada para conectarlos, o hasta el cuerpo del nodo para usar su primera entrada libre que lo admita, y solo se iluminan los puertos que admiten lo que el nodo produce (una herramienta ráster no recibe lo que produce una vectorial). Un hilo que cerraría un bucle no se crea. Los archivos y carpetas que se arrastran desde el explorador sobre la pestaña *Flujos* entran como nodos de entrada.

Una entrada que recibe varios archivos, como una carpeta de hojas, ejecuta la herramienta una vez por archivo cuando la opción solo admite uno. Cuando son varias las entradas así (el CHM de antes y el de después de *Cambio forestal*, las zonas y las clases de *Tabular áreas*), los archivos se emparejan por el nombre, sin las partes que añaden las órdenes (`hoja_mdt_1m` y `hoja_chm_1m` son de `hoja`), y si alguno no tiene pareja única el flujo se detiene y lo dice. Las nubes y sus MDT se emparejan igual, de modo que el CHM, las métricas y la exportación de cada hoja usan el MDT de esa hoja. En la *Calculadora ráster* con un hilo por letra y varias hojas en cada uno, la expresión se calcula una vez por hoja.

Los identificadores de los nodos de un archivo de flujo solo admiten letras sin tilde, cifras, guiones y guiones bajos, porque cada uno da nombre a una carpeta de trabajo y no puede ser una ruta.

### Opciones de un nodo

A la derecha, el nodo seleccionado muestra sus opciones (las mismas de la línea de comandos, con su ayuda, y las poco usadas plegadas en *Más opciones*). Como en las ventanas de cada herramienta, las opciones de un método o de una casilla solo salen cuando se usan: en *Clasificar*, el método de suelo mostrado es el que se elige (con Kraus-Pfeifer, el de por defecto, solo sus parámetros; con MCC, solo los de MCC), los parámetros de los cables, los postes, los edificios o el solape salen al marcar su casilla y los de ruido, al elegir su método; igual pasa con el MDS, el CHM, el MDT, las sombras y la cuenca visual del terreno, el método de segmentación de árboles y las copas de la medición de troncos. Encima de las opciones está siempre *Salida*: la carpeta de resultados, qué se guarda, cuántas teselas se tratan a la vez y si se abre en el mapa al terminar.

### Parámetros del flujo

Un flujo se vuelve a ejecutar sobre otros datos y, a menudo, con otros valores (otra celda, otra altura mínima de árbol), y buscar cada valor dentro de su nodo es incómodo y se presta a olvidar alguno. La casilla *Parámetro del flujo*, que aparece bajo cada opción que no llega por un hilo, saca esa opción al apartado *Parámetros*, visible en el panel de la derecha cuando no hay ningún nodo seleccionado. Allí están reunidas las entradas, con sus botones para elegir archivo o carpeta, y las opciones expuestas, cada una editable sin abrir su nodo.

El parámetro toma al principio el nombre de la opción en la línea de comandos, y se puede cambiar en el cuadro que queda bajo la casilla (el cambio se aplica al salir del cuadro). Las opciones que comparten nombre comparten también valor: si la celda del MDT y la del CHM se llaman `celda`, la segunda toma el valor de la primera y, desde entonces, cambiar una cambia las dos. Los parámetros se guardan en el archivo del flujo, de modo que quien lo reciba ve directamente qué se espera que ajuste.

### Ejecutar hasta aquí

El botón *Ejecutar hasta aquí*, en las opciones de cada herramienta, ejecuta ese nodo y todos los que lo alimentan, directa o indirectamente, y deja sin ejecutar el resto. El resultado del nodo elegido se guarda aunque no tenga estrella, porque en esa ejecución es el final. Sirve para comprobar un MDT antes de lanzar todo lo que depende de él, y solo exige que estén completos los nodos que intervienen. Cada ejecución, parcial o completa, es independiente, de manera que el flujo completo que se lance después vuelve a calcular lo que la parcial ya había hecho.

### Moverse por el lienzo

En el lienzo se desplaza arrastrando el fondo, se acerca con Ctrl y la rueda o con el gesto de pellizco, y *Ordenar* coloca los nodos en columnas según su distancia a las entradas y *Encuadrar* los pone todos a la vista. Supr quita lo seleccionado, Ctrl+D lo duplica y Ctrl+Z y Ctrl+Y deshacen y rehacen. Un clic selecciona un nodo, Mayús y clic lo añade o lo quita de la selección, y un hilo se selecciona pulsándolo, de modo que Supr lo quita.

### Resultados, problemas y ejecución

Los nodos finales, de los que no sale ningún hilo, son el resultado del flujo y se guardan siempre. La **estrella** de la cabecera de cada nodo marca además los intermedios que se quieren conservar; los demás se borran en cuanto nadie los necesita. Bajo el lienzo se listan los **problemas** a medida que se construye (un bucle, una entrada sin archivo, una opción obligatoria vacía, un hilo entre tipos que no encajan), y *Ejecutar* no empieza hasta que no queda ninguno. Junto a ellos salen **avisos**, que no impiden ejecutar: un modelo de elevaciones conectado donde se espera un CHM, o un CHM o unas métricas sin MDT. La ejecución es en segundo plano: cada nodo muestra su estado (naranja en curso, verde hecho, rojo con error) y *Cancelar* detiene el proceso en marcha. Con más de 20 teselas en un nodo, bajo el programa se ve el avance y los errores; todo lo que dicen las órdenes queda en `registro.log`. El flujo en que se trabaja se guarda solo y se recupera al volver a abrir el programa.

### La salida del flujo

La carpeta de resultados se elige en *Salida*, arriba en el panel de la derecha. Cada ejecución crea dentro una carpeta propia (`ejecucion`, `ejecucion_2`…) con una subcarpeta por nodo guardado, con el nombre del nodo, de modo que no se sobrescribe nada, y los resultados se abren en el mapa si así se pidió. Junto a las carpetas de los nodos quedan la copia del flujo (`flujo.model.json`), el registro completo (`registro.log`), el diario de lo hecho (`flujo.estado`) y, si algo ha fallado, `errores.csv`. Con más de 60 resultados no se abren en el mapa.

### Solo finales y Todo

*Solo finales* quita las estrellas de los intermedios y *Todo* las pone en todos los nodos.

### Teselas a la vez

Cada orden de `hipso` reparte ya su trabajo entre varios núcleos, pero la lectura y la escritura de una tesela dejan parte del equipo parada, de modo que tratar varias teselas a la vez acorta la ejecución. El control *Teselas a la vez* fija cuántas, y con el valor *automático* se deciden según el tamaño de los primeros archivos, los núcleos y la memoria: con nubes grandes son pocas y con archivos pequeños, tantas como núcleos. Más no es mejor. En una medida con 8 hojas PNOA en un equipo de 10 núcleos y 16 GB, el MDT tardó 11,2 s de una en una, 8,4 s de dos en dos y 12,6 s de seis en seis, y la cadena MDT, CHM y árboles pasó de 20,9 s a 17,3 s con el valor automático.

Los resultados son los mismos, con los mismos nombres, sea cual sea el número. Conviene poner 1 si los datos están en un disco lento, donde varias lecturas simultáneas se estorban. Si una tesela cae por falta de memoria, se repite sola y la ejecución sigue de una en una. Los bloques con *Hojas vecinas* o *Mosaico* y la herramienta *Dividir por un campo* van siempre de una en una.

### Cada tesela de principio a fin

Cuando varios nodos seguidos tratan cada tesela por su cuenta (clasificar, MDT, CHM, árboles), el flujo no termina un nodo con toda la entrega antes de empezar el siguiente. Cada tesela recorre la cadena entera, y sus productos intermedios se borran en cuanto los han usado todos los nodos que los necesitan, por lo que el disco ocupado por intermedios depende de cuántas teselas van a la vez y no del tamaño de la entrega. Además, los primeros resultados finales aparecen pronto, lo que permite detectar una opción mal puesta sin esperar horas.

La cadena se interrumpe en las herramientas que necesitan ver todas las teselas juntas (un mosaico, una fusión, la calculadora ráster, un bloque con *Hojas vecinas*). Esas empiezan cuando lo anterior ha terminado por completo. El registro dice qué nodos van encadenados, y todos ellos aparecen en curso al mismo tiempo.

### Reanudar la última ejecución

Sigue la última ejecución sin terminar de este mismo flujo en la carpeta de resultados: la que se canceló, la que cortó un apagón o un disco lleno, o la que acabó con fallos. Lo ya hecho no se repite. Vale mientras no cambien las órdenes, sus opciones, los hilos ni las rutas de las entradas (sí los nombres, las estrellas y la posición de los nodos); las teselas nuevas de una carpeta de entrada y las sustituidas se procesan, junto con lo que dependa de ellas.

### Cortes, fallos y archivos en mal estado

El flujo está pensado para entregas de miles de teselas, donde alguna fallará:

- Las herramientas que tratan cada nube por su cuenta (clasificar, MDT, MDS, CHM, métricas, adelgazar y otras) se ejecutan **una vez por tesela**, igual que cualquier herramienta de una sola entrada que reciba una carpeta. Cada ejecución escribe en una carpeta provisional y solo lo que termina bien pasa a la del nodo: tras un corte no hay archivos a medias que parezcan buenos.
- Antes de empezar se mira el principio de cada archivo de entrada. Los vacíos, los LAS o LAZ sin cabecera válida, los GeoTIFF que no lo son y los shapefile cortados o sin `.shx` se apartan.
- La tesela que falla se anota en `errores.csv` (nodo, archivo y motivo) y **las demás siguen**. Lo que dependía de ella también se anota. Una herramienta que une todo (un mosaico, una fusión) trabaja entonces con lo que sí hay, así que conviene mirar `errores.csv` antes de dar por completo un resultado de conjunto.
- Se detiene la ejecución entera lo que no es culpa de un archivo: disco lleno, que no se pueda lanzar el programa o 25 fallos seguidos (una opción mal puesta, una unidad de red desconectada).
- Corregida la causa, *Reanudar la última ejecución* hace solo lo que falta. Un resultado que haya quedado truncado se detecta por su tamaño y se rehace.
- Los intermedios sin estrella se borran cuando sus consumidores terminan sin fallos (en una cadena, tesela a tesela); donde hubo alguno se conservan, porque hacen falta para reanudar. Si al reanudar vuelve a necesitarse uno ya borrado, se rehace.
- Dentro de una cadena, la tesela que falla en un paso queda anotada también en los siguientes (*no se hace: falló un paso anterior*), de modo que `errores.csv` dice qué resultados faltan.

Con *Hojas vecinas* o *Mosaico* en una herramienta, el bloque entero va en un solo proceso; cada hoja terminada queda apuntada y no se repite al reanudar sin cambios. Si cambia alguna hoja del bloque, se rehace el bloque, porque sus bordes dependen de ella. Un mosaico se rehace siempre.

### Archivos de flujo y línea de comandos

Cada nodo ejecuta el programa `hipso` con las opciones del nodo, de modo que un flujo hace exactamente lo que harían los mismos comandos escritos uno tras otro. Por eso un flujo también se ejecuta sin interfaz: `hipso run flujo.model.json` (con `--input nombre=ruta` para cambiar un nodo de entrada por nombre, `--set nombre=valor` para dar valor a un parámetro, o a cualquier opción nombrada como `nodo.opción=valor`, `--until nodo` para ejecutar solo hasta un nodo, `--jobs n` para las teselas a la vez, `--results-dir` para la carpeta de resultados y `--resume` para seguir la última ejecución sin terminar, que pide los mismos `--set` y `--until` que ella) y `hipso model-validate flujo.model.json`, que lista las entradas, los parámetros y lo que impide ejecutarlo. Un archivo de flujo solo puede nombrar órdenes de `hipso` y sus opciones (nunca una orden de shell ni otro programa), así que ejecutar el flujo de otra persona no ejecuta nada distinto de lo que `hipso` sabe hacer. Las ayudas de las opciones salen del propio programa, de modo que una orden nueva de `hipso` aparece sola en la paleta.

## 14. Línea de comandos

`hipso` hace lo mismo que la interfaz, por lotes, y con `--help` se ve la lista completa de comandos y de opciones. Son 87 órdenes, y todas, con cada una de sus opciones, sus valores por defecto y el grupo del panel de herramientas donde viven, están en la *Referencia de herramientas* de la web (`docs/CLI.md`).

Las capas de resultados salen como GeoPackage. Cuando una entrada o una salida es un GeoPackage con varias tablas, `archivo.gpkg:tabla` nombra la que interesa (sin tabla, se lee la primera). `--append` permite escribir en un GeoPackage que ya existe, añadiendo una tabla sin tocar las demás (una tabla que ya existe solo se sustituye con `--force`), y `--shapefile` deja como shapefile los resultados cuya salida no diga su formato. Un guion escrito para una versión anterior a la 0.9 que espere archivos `.shp` ha de añadir `--shapefile` o nombrar la salida con esa extensión.

```
hipso info nube.laz
hipso thin nube.laz --method density --density 1
hipso classify nube.laz --ground csf --noise isolated --buildings --vegetation
hipso dtm nube.laz --cell 1 --surface tin
hipso dsm nube.laz --cell 0.5 --method tin
hipso chm nube.laz --cell 0.5 --method pitfree
hipso run flujo.model.json --input Nube=hoja.laz --results-dir resultados
hipso model-validate flujo.model.json
hipso terrain mdt.tif --product slope --percent
hipso terrain mdt.tif --product streams --threshold 10000
hipso terrain mdt.tif --product viewshed --observer 504000 4405000 --max-distance 2000
hipso metrics nube.laz
hipso trees chm.tif --method silva --crowns
hipso obia chm.tif --cloud nube.laz --roughness 2 --scale 8 --rules reglas.txt
hipso obia chm.tif --cloud nube.laz --samples muestras.gpkg --class-field clase
hipso obia chm.tif --cloud nube.laz --scale 12 --min-cells 200 --kmeans 4 --strata --plots 30
hipso clip nube.laz --regions muestras.geojson --mode each
hipso metrics nube.laz --cell 20 --structure
hipso change chm_2019.tif chm_2024.tif --years 5 --stands unidades.gpkg --trees
hipso corridor nube_clasificada.laz --dtm mdt.tif --min-distance 4
hipso reproject nube.laz --to 25830 --vertical-in ellipsoidal --vertical-out 5782 -o nube_orto.laz
hipso reproject rodales.gpkg --to 4326
hipso fix-topology rodales.gpkg --snap 0.05 --max-gap 25 --overlaps larger
hipso simplify rodales.gpkg --tolerance 2
hipso parallel eje.gpkg --distance 5
hipso fields rodales.gpkg --drop OBJECTID --rename ESP=especie
hipso zonal chm.tif --regions rodales.gpkg --prefix chm_
hipso buffer rodales.gpkg --distance 25
hipso dissolve rodales.gpkg --field especie
hipso union rodales.gpkg zonas.gpkg
hipso intersect rodales.gpkg zonas.gpkg
hipso is-valid rodales.gpkg
hipso sieve clases.tif --threshold 5 --eight
hipso proximity clases.tif --values 3 --max-distance 200
hipso fill-nodata mdt.tif --max-distance 50
hipso clip nube.laz --regions rodales.gpkg --buffer 10 --mode each --name-field nombre
hipso classify nube.laz --noise elm
hipso import escaneo.ply --epsg 25830 -o escaneo.laz
hipso catalog hojas/ --tolerance 1
hipso dtm hojas/*.laz --surface tin --neighbors 30
hipso classify hojas/*.laz --ground csf --neighbors 30
hipso chm hojas/*.laz --method pitfree --neighbors 30
hipso metrics hojas/*.laz --cell 20 --neighbors 20
hipso trees chm_a.tif --around chm_b.tif --around chm_c.tif --margin 30
hipso fit nube_2.laz --reference nube_1.laz --plane --trim 0.8
hipso import escaneo_tls.e57 --epsg 25830
hipso colorize nube.laz --image ortofoto.tif
hipso intensity nube.laz --trajectory trayectoria.txt
hipso intensity nube.laz --altitude 3200 --exponent 2
hipso copc nube.laz
hipso dtm nube.laz --cell 1 --breaklines bordes_camino.gpkg
hipso geojson capa.gpkg
hipso cog chm.tif
hipso --results-dir D:/resultados chm nube.laz --dtm mdt.tif
hipso tls-classify muestra_tls.laz -o muestra_clases.laz
hipso tls-trees muestra_clases.laz -o muestra_arboles.laz
hipso tls-volume muestra_arboles.laz --csv --log-length 0.5 --top-diameter 0.07
hipso tls-volume muestra_arboles.laz --csv --stem-classes
hipso dedup nube.laz --also class,gps
hipso compare nube2.laz --reference nube1.laz --distance 0.5
hipso fit nube2.laz --reference nube1.laz
hipso swath vuelo.laz --cell 1
hipso stack r.tif g.tif b.tif nir.tif -o multibanda.tif
hipso mosaic a.tif b.tif -o mosaico.tif --overlap mean
hipso mosaic orto1.tif orto2.tif -o orto.tif --compress jpeg --quality 85
hipso vrt hoja1.tif hoja2.tif -o mosaico.vrt
hipso vrt r.tif g.tif b.tif -o compuesto.vrt --separate
hipso cog ortofoto.tif
hipso align chm.tif mdt.tif ortofoto.tif
hipso render nube.laz --view 3d -o vista.png --color class
hipso export nube.laz -o puntos.csv --items x,y,z,class --header
hipso export nube.laz --normalize --dtm mdt.tif -o altura.laz
hipso dtm-validate mdt.tif control_gnss.csv --z-field cota --x-field X --y-field Y
hipso canopy-gaps chm.tif --height 5 --min-area 10
hipso voxel-metrics nube.laz --dtm mdt.tif --cell 2 --dz 1
hipso trees3d nube.laz --dtm mdt.tif --class '~2'
hipso tree-metrics nube_arboles3d.laz --dtm mdt.tif --alpha 2
```

Las órdenes protegen los archivos. La salida que se da con `-o` nunca puede ser uno de los archivos que la orden lee, aunque se escriba de otra forma (`a.las` y `./a.las` son el mismo), y si ya existe un archivo con ese nombre la orden se detiene, salvo que se añada `--force`. Sin `-o`, el nombre se calcula a partir de la entrada y nunca pisa un resultado anterior.

### Servidor MCP

`hipso mcp` arranca un servidor del Protocolo de Contexto de Modelo (MCP) por la entrada y la salida estándar. Con él, un asistente de inteligencia artificial, o cualquier otro cliente MCP, descubre las herramientas de `hipso` y las llama: ejecutar una clasificación, hacer un MDT o medir los árboles de una hoja sin escribir la orden a mano.

Cada orden de `hipso` es una herramienta del servidor, con el mismo nombre que en la línea de comandos. Sus opciones salen del mismo esquema que dibuja las ventanas y el constructor de flujos (`hipso schema`), así que una herramienta nueva aparece sola, con su descripción, el tipo de cada opción, los valores que admite y su valor por defecto. Una llamada lanza este mismo ejecutable con la orden y devuelve lo que escribe, y cada llamada va en su propio hilo, de modo que una orden larga no impide contestar a las demás peticiones. Se ejecutan como mucho cuatro órdenes a la vez, y las siguientes esperan su turno.

Se configura en el cliente como una orden más. Por ejemplo, en un archivo de configuración de servidores MCP:

```
{ "mcpServers": { "hipso": { "command": "hipso", "args": ["mcp"] } } }
```

El servidor no tiene credenciales ni abre ningún puerto, y trabaja con las rutas del equipo en el que corre. Hace lo que haría la persona que lo configura: puede leer los archivos que esa persona lee y escribir donde ella escribe, así que conviene que el cliente pida confirmación antes de las llamadas que escriben. Cada herramienta escribe en la carpeta de resultados de su entrada, o en la que se dé con `results_dir` o `output`, que no admite el nombre de un archivo que ya exista.

## 15. Atajos

Los atajos están también en *Proyecto → Atajos de teclado*. En macOS, Ctrl es la tecla Cmd.

### Generales

| Atajo | Acción |
|---|---|
| Ctrl+O | Abrir (nubes, rásteres y vectores) |
| Ctrl+S | Guardar el proyecto (lo reescribe sin preguntar si ya tiene archivo) |
| Ctrl+Mayús+S | Guardar el proyecto con otro nombre |
| Ctrl+K | Buscar comando |
| F1 | Manual |

### Planta, perfil y vista 3D

| Atajo | Acción |
|---|---|
| Q / W / Z / X | Consultar / Medir / Zoom / Desplazar |
| T | TIN sombreado |
| + / − | Tamaño del punto (sobre el perfil, el de sus puntos) |
| Flechas | Mover el perfil (planta) o girar (3D) |
| [ y ] | Subir o bajar la franja de cotas visible; sobre un pincel de selección, cambiar su tamaño |
| N | Norte arriba en la vista 3D (también, doble clic en la brújula) |
| Re Pág / Av Pág, Inicio | Acercar y alejar la vista 3D; Inicio la encuadra entera |
| Esc | Cancelar la operación en curso (medición, trazo o caja del perfil); después, la herramienta; después, la selección vectorial |
| Espacio + arrastrar | Desplazar la planta sin cambiar de herramienta |

### Edición de puntos

| Atajo | Acción |
|---|---|
| Ctrl+Z / Ctrl+Y | Deshacer / Rehacer |
| Ctrl+A / Ctrl+I | Seleccionar todo / invertir la selección |
| Mayús / Alt / Ctrl (al seleccionar) | Añadir / restar / intersecar |
| Supr | Eliminar los puntos seleccionados |
| Esc | Quitar la selección |

### Edición vectorial y tabla de atributos

| Atajo | Acción |
|---|---|
| Intro, Retroceso, Esc | Al digitalizar: terminar el elemento, quitar el último vértice, cancelar |
| Ctrl+Z / Ctrl+Y | Deshacer / Rehacer en la capa |
| Supr | Eliminar los elementos seleccionados |
| Ctrl y clic / Mayús y clic | En la tabla: añadir o quitar una fila / seleccionar un rango |
| Intro / Esc | En una celda: aceptar / descartar |

### Constructor de flujos

| Atajo | Acción |
|---|---|
| Ctrl+D | Duplicar los nodos seleccionados |
| Supr | Quitar los nodos o el hilo seleccionados |
| Ctrl+Z / Ctrl+Y | Deshacer / Rehacer |
| Ctrl y rueda | Acercar y alejar el lienzo |

## 16. Solución de problemas

Los problemas más frecuentes tienen causas identificables, y cada uno se describe con su síntoma y su solución.

Si el volumen de las copas sale absurdo (cientos de miles de m³) o las alturas son enormes, se ha usado como superficie el ráster de copas, que guarda números de árbol, en vez del CHM. En *Volumen sobre MDT* hay que elegir el CHM (el programa ya no confunde ambos al buscarlos solo). Si un MDT o un CHM antiguo es un rectángulo con valores inventados fuera de la nube, se calculó con una versión anterior; los rásteres nuevos siguen el contorno de la nube, y basta regenerarlos. El mensaje 'No hay MDT de esta nube' se resuelve generando antes el MDT con la herramienta MDT.

Si *Cubicar árboles* avisa de muchos árboles `SIN_MEDIDA` o `ESTIMADO`, el tronco se vio poco: conviene comprobar que la nube se clasificó con *Clasificar árboles y suelo* y que la franja de búsqueda de *Separar árboles* queda dentro de la altura de los troncos (apartado 7.6). Si la nube no se ve completa, se sube *Máx.* en *Ver → Visualización* y se pulsa Intro. Si el mosaico de imágenes dice que los sistemas son distintos, se pasan los rásteres al mismo sistema con `hipso reproject` antes de unirlos. Un resultado a medias tras detener un proceso se borra solo, y si queda algún archivo, se borra a mano.

Cuando la interfaz va lenta o a saltos, lo primero es saber qué usa para dibujar. Con una tarjeta gráfica moderna usa wgpu (DirectX 12, Vulkan o Metal). Con un controlador antiguo (por ejemplo una Intel HD de 2015, que no llega a DirectX 12), wgpu solo ofrece un adaptador por programa, que dibuja con el procesador y va muy lento, y el programa elige entonces OpenGL. Para ver lo que detecta se ejecuta `hipso-gui --gpu-info`. Para medir los fotogramas por segundo con una nube, `hipso-gui nube.laz --bench` (cuenta 8 s y sale). Con una escena de Gaussian Splatting, `hipso-gui escena.splat --splat-bench` gira la cámara del visor y hace lo mismo. Para forzar uno, se usa la variable de entorno `HIPSO_RENDERER` con `glow` (OpenGL) o `wgpu`.

## 17. Bibliografía

Referencias de los métodos descritos en este manual.

### Clasificación y modelos del terreno

- Axelsson, P. (2000). DEM generation from laser scanner data using adaptive TIN models. *International Archives of Photogrammetry and Remote Sensing*, 33(B4), 110–117.
- Evans, J. S. y Hudak, A. T. (2007). A multiscale curvature algorithm for classifying discrete return LiDAR in forested environments. *IEEE Transactions on Geoscience and Remote Sensing*, 45(4), 1029–1038.
- Kraus, K. y Pfeifer, N. (1998). Determination of terrain models in wooded areas with airborne laser scanner data. *ISPRS Journal of Photogrammetry and Remote Sensing*, 53(4), 193–203.
- Rusu, R. B., Marton, Z. C., Blodow, N., Dolha, M. y Beetz, M. (2008). Towards 3D point cloud based object maps for household environments. *Robotics and Autonomous Systems*, 56(11), 927–941.
- Shepard, D. (1968). A two-dimensional interpolation function for irregularly-spaced data. *Proceedings of the 23rd ACM National Conference*, 517–524.
- Pingel, T. J., Clarke, K. C. y McBride, W. A. (2013). An improved simple morphological filter for the terrain classification of airborne LIDAR data. *ISPRS Journal of Photogrammetry and Remote Sensing*, 77, 21–30.
- Qin, N., Tan, W., Ma, L., Zhang, D., Guan, H. y Li, J. (2023). Deep learning for filtering the ground from ALS point clouds: A dataset, evaluations and issues. *ISPRS Journal of Photogrammetry and Remote Sensing*, 202, 246–261.
- Sithole, G. y Vosselman, G. (2004). Experimental comparison of filter algorithms for bare-Earth extraction from airborne laser scanning point clouds. *ISPRS Journal of Photogrammetry and Remote Sensing*, 59(1–2), 85–101.
- Varney, N., Asari, V. K. y Graehling, Q. (2020). DALES: A large-scale aerial LiDAR data set for semantic segmentation. *2020 IEEE/CVF Conference on Computer Vision and Pattern Recognition Workshops (CVPRW)*, 717–726.
- Demantké, J., Mallet, C., David, N. y Vallet, B. (2011). Dimensionality based scale selection in 3D lidar point clouds. *The International Archives of the Photogrammetry, Remote Sensing and Spatial Information Sciences*, XXXVIII-5/W12, 97–102.
- Weinmann, M., Jutzi, B., Hinz, S. y Mallet, C. (2015). Semantic point cloud interpretation based on optimal neighborhoods, relevant features and efficient classifiers. *ISPRS Journal of Photogrammetry and Remote Sensing*, 105, 286–304.
- Zhang, K., Chen, S.-C., Whitman, D., Shyu, M.-L., Yan, J. y Zhang, C. (2003). A progressive morphological filter for removing nonground measurements from airborne LIDAR data. *IEEE Transactions on Geoscience and Remote Sensing*, 41(4), 872–882.
- Zhang, W., Qi, J., Wan, P., Wang, H., Xie, D., Wang, X. y Yan, G. (2016). An easy-to-use airborne LiDAR data filtering method based on cloth simulation. *Remote Sensing*, 8(6), 501.

### Clasificación de valores, densidad y agrupación

- Fisher, W. D. (1958). On grouping for maximum homogeneity. *Journal of the American Statistical Association*, 53(284), 789–798. https://doi.org/10.1080/01621459.1958.10501479
- Jenks, G. F. (1967). The data model concept in statistical mapping. *International Yearbook of Cartography*, 7, 186–190.
- Jiang, B. (2013). Head/tail breaks: a new classification scheme for data with a heavy-tailed distribution. *The Professional Geographer*, 65(3), 482–494. https://doi.org/10.1080/00330124.2012.700499
- Silverman, B. W. (1986). *Density Estimation for Statistics and Data Analysis*. Chapman & Hall.
- Scott, D. W. (1992). *Multivariate Density Estimation: Theory, Practice, and Visualization*. Wiley. https://doi.org/10.1002/9780470316849
- Ester, M., Kriegel, H.-P., Sander, J. y Xu, X. (1996). A density-based algorithm for discovering clusters in large spatial databases with noise. En *Proceedings of the Second International Conference on Knowledge Discovery and Data Mining (KDD-96)*, 226–231. AAAI Press.
- Kamel, I. y Faloutsos, C. (1993). On packing R-trees. En *Proceedings of the Second International Conference on Information and Knowledge Management (CIKM '93)*, 490–499. https://doi.org/10.1145/170088.170403

### Formatos de archivo

- GPX 1.1 Schema Documentation. https://www.topografix.com/GPX/1/1/
- FlatGeobuf, especificación. https://flatgeobuf.org/
- Apache Parquet, formato de archivo. https://parquet.apache.org/docs/file-format/
- GeoParquet 1.1, especificación. https://geoparquet.org/releases/v1.1.0/

### Análisis por objetos

- Baatz, M. y Schäpe, A. (2000). Multiresolution segmentation: an optimization approach for high quality multi-scale image segmentation. En J. Strobl, T. Blaschke y G. Griesebner (eds.), *Angewandte Geographische Informationsverarbeitung XII*, 12–23. Wichmann.
- Blaschke, T. (2010). Object based image analysis for remote sensing. *ISPRS Journal of Photogrammetry and Remote Sensing*, 65(1), 2–16.
- Arthur, D. y Vassilvitskii, S. (2007). k-means++: the advantages of careful seeding. *Proceedings of the 18th Annual ACM-SIAM Symposium on Discrete Algorithms*, 1027–1035.
- Breiman, L. (2001). Random forests. *Machine Learning*, 45(1), 5–32.
- Cochran, W. G. (1977). *Sampling techniques* (3.ª ed.). Wiley, Nueva York.
- Congalton, R. G. (1991). A review of assessing the accuracy of classifications of remotely sensed data. *Remote Sensing of Environment*, 37(1), 35–46.
- Lloyd, S. P. (1982). Least squares quantization in PCM. *IEEE Transactions on Information Theory*, 28(2), 129–137.
- Neyman, J. (1934). On the two different aspects of the representative method: the method of stratified sampling and the method of purposive selection. *Journal of the Royal Statistical Society*, 97(4), 558–625.

### Modelos de transición

- Akaike, H. (1974). A new look at the statistical model identification. *IEEE Transactions on Automatic Control*, 19(6), 716–723.
- Allen, D. M. (1974). The relationship between variable selection and data augmentation and a method for prediction. *Technometrics*, 16(1), 125–127.
- Ambroise, C. y McLachlan, G. J. (2002). Selection bias in gene extraction on the basis of microarray gene-expression data. *Proceedings of the National Academy of Sciences*, 99(10), 6562–6566.
- Baskerville, G. L. (1972). Use of logarithmic regression in the estimation of plant biomass. *Canadian Journal of Forest Research*, 2(1), 49–53.
- Breusch, T. S. y Pagan, A. R. (1979). A simple test for heteroscedasticity and random coefficient variation. *Econometrica*, 47(5), 1287–1294.
- Cook, R. D. (1977). Detection of influential observation in linear regression. *Technometrics*, 19(1), 15–18.
- Hurvich, C. M. y Tsai, C.-L. (1989). Regression and time series model selection in small samples. *Biometrika*, 76(2), 297–307.
- Koenker, R. (1981). A note on studentizing a test for heteroscedasticity. *Journal of Econometrics*, 17(1), 107–112.
- Næsset, E. (2002). Predicting forest stand characteristics with airborne scanning laser using a practical two-stage procedure and field data. *Remote Sensing of Environment*, 80(1), 88–99.
- Ramsey, J. B. (1969). Tests for specification errors in classical linear least-squares regression analysis. *Journal of the Royal Statistical Society B*, 31(2), 350–371.
- Royston, P. (1995). Remark AS R94: a remark on algorithm AS 181: the W-test for normality. *Applied Statistics*, 44(4), 547–551.
- Schwarz, G. (1978). Estimating the dimension of a model. *Annals of Statistics*, 6(2), 461–464.
- Shapiro, S. S. y Wilk, M. B. (1965). An analysis of variance test for normality (complete samples). *Biometrika*, 52(3–4), 591–611.

### Escenas de Gaussian Splatting

- Kerbl, B., Kopanas, G., Leimkühler, T. y Drettakis, G. (2023). 3D Gaussian Splatting for real-time radiance field rendering. *ACM Transactions on Graphics*, 42(4), 1–14.
- Zwicker, M., Pfister, H., van Baar, J. y Gross, M. (2001). EWA volume splatting. *Proceedings Visualization 2001 (VIS '01)*, IEEE, 29–538.

### Estructura del dosel

- MacArthur, R. H. y Horn, H. S. (1969). Foliage profile by vertical measurements. *Ecology*, 50(5), 802–804.
- MacArthur, R. H. y MacArthur, J. W. (1961). On bird species diversity. *Ecology*, 42(3), 594–598.
- Richardson, J. J., Moskal, L. M. y Kim, S.-H. (2009). Modeling approaches to estimate effective leaf area index from aerial discrete-return LIDAR. *Agricultural and Forest Meteorology*, 149(6–7), 1152–1160.
- Monsi, M. y Saeki, T. (1953). Über den Lichtfaktor in den Pflanzengesellschaften und seine Bedeutung für die Stoffproduktion. *Japanese Journal of Botany*, 14, 22–52.
- Van Ewijk, K. Y., Treitz, P. M. y Scott, N. A. (2011). Characterizing forest succession in central Ontario using lidar-derived indices. *Photogrammetric Engineering & Remote Sensing*, 77(3), 261–269.

### Modelo de copas y árboles individuales

- Chen, Q., Baldocchi, D., Gong, P. y Kelly, M. (2006). Isolating individual trees in a savanna woodland using small footprint lidar data. *Photogrammetric Engineering & Remote Sensing*, 72(8), 923–932.
- Dalponte, M. y Coomes, D. A. (2016). Tree-centric mapping of forest carbon density from airborne laser scanning and hyperspectral data. *Methods in Ecology and Evolution*, 7(10), 1236–1245.
- Eysn, L. et al. (2015). A benchmark of lidar-based single tree detection methods using heterogeneous forest data from the Alpine Space. *Forests*, 6(5), 1721–1747.
- Khosravipour, A., Skidmore, A. K., Isenburg, M., Wang, T. y Hussin, Y. A. (2014). Generating pit-free canopy height models from airborne lidar. *Photogrammetric Engineering & Remote Sensing*, 80(9), 863–872.
- Laino, D., Cabo, C., Ordóñez, C., Bolanos, R., Janvier, R., Giulioni, F., Herrmann, M., Hudak, A., Parsons, R. y Santin, C. (2025). SegmentedForests: a labelled dataset of terrestrial LiDAR point clouds for semantic segmentation of forests. *Forestry*, 99(2), cpaf062.
- Li, W., Guo, Q., Jakubowski, M. K. y Kelly, M. (2012). A new method for segmenting individual trees from the lidar point cloud. *Photogrammetric Engineering & Remote Sensing*, 78(1), 75–84.
- Popescu, S. C. y Wynne, R. H. (2004). Seeing the trees in the forest: using lidar and multispectral data fusion with local filtering and variable window size for estimating tree height. *Photogrammetric Engineering & Remote Sensing*, 70(5), 589–604.
- Silva, C. A., Hudak, A. T., Vierling, L. A., Loudermilk, E. L., O'Brien, J. J., Hiers, J. K., et al. (2016). Imputation of individual longleaf pine (*Pinus palustris* Mill.) tree attributes from field and LiDAR data. *Canadian Journal of Remote Sensing*, 42(5), 554–573.
- Vincent, L. y Soille, P. (1991). Watersheds in digital spaces: an efficient algorithm based on immersion simulations. *IEEE Transactions on Pattern Analysis and Machine Intelligence*, 13(6), 583–598.

### Inventario por área y métricas

- Hosking, J. R. M. (1990). L-moments: analysis and estimation of distributions using linear combinations of order statistics. *Journal of the Royal Statistical Society B*, 52(1), 105–124.
- McGaughey, R. J. *FUSION/LDV: Software for LIDAR Data Analysis and Visualization*. USDA Forest Service, Pacific Northwest Research Station.
- Næsset, E. (2002). Predicting forest stand characteristics with airborne scanning laser using a practical two-stage procedure and field data. *Remote Sensing of Environment*, 80(1), 88–99.
- Roussel, J.-R., Auty, D., Coops, N. C., Tompalski, P., Goodbody, T. R. H., Meador, A. S., Bourdon, J.-F., de Boissieu, F. y Achim, A. (2020). lidR: an R package for analysis of airborne laser scanning (ALS) data. *Remote Sensing of Environment*, 251, 112061.
- White, J. C., Wulder, M. A., Varhola, A., Vastaranta, M., Coops, N. C., Cook, B. D., Pitt, D. y Woods, M. (2013). A best practices guide for generating forest inventory attributes from airborne laser scanning data using an area-based approach. *The Forestry Chronicle*, 89(6), 722–723.

### Intensidad

- Höfle, B. y Pfeifer, N. (2007). Correction of laser scanning intensity data: data and model-driven approaches. *ISPRS Journal of Photogrammetry and Remote Sensing*, 62(6), 415–433.

### Estadística de valores raros

- Hyndman, R. J. y Fan, Y. (1996). Sample quantiles in statistical packages. *The American Statistician*, 50(4), 361–365.
- Leys, C., Ley, C., Klein, O., Bernard, P. y Licata, L. (2013). Detecting outliers: do not use standard deviation around the mean, use absolute deviation around the median. *Journal of Experimental Social Psychology*, 49(4), 764–766.
- Rousseeuw, P. J. y Croux, C. (1993). Alternatives to the median absolute deviation. *Journal of the American Statistical Association*, 88(424), 1273–1283.
- Tukey, J. W. (1977). *Exploratory Data Analysis*. Addison-Wesley.

### Análisis de terreno

- Barnes, R., Lehman, C. y Mulla, D. (2014). Priority-flood: an optimal depression-filling and watershed-labeling algorithm for digital elevation models. *Computers & Geosciences*, 62, 117–127.
- Beven, K. J. y Kirkby, M. J. (1979). A physically based, variable contributing area model of basin hydrology. *Hydrological Sciences Bulletin*, 24(1), 43–69.
- Freeman, T. G. (1991). Calculating catchment area with divergent flow based on a regular grid. *Computers & Geosciences*, 17(3), 413–422.
- Horn, B. K. P. (1981). Hill shading and the reflectance map. *Proceedings of the IEEE*, 69(1), 14–47.
- Lindsay, J. B. (2016). Efficient hybrid breaching-filling sink removal methods for flow path enforcement in digital elevation models. *Hydrological Processes*, 30(6), 846–857.
- Lindsay, J. B. y Dhun, K. (2015). Modelling surface drainage patterns in altered landscapes using LiDAR. *International Journal of Geographical Information Science*, 29(3), 397–411.
- Nobre, A. D., Cuartas, L. A., Hodnett, M., Rennó, C. D., Rodrigues, G., Silveira, A., Waterloo, M. y Saleska, S. (2011). Height Above the Nearest Drainage, a hydrologically relevant new terrain model. *Journal of Hydrology*, 404(1–2), 13–29.
- O'Callaghan, J. F. y Mark, D. M. (1984). The extraction of drainage networks from digital elevation data. *Computer Vision, Graphics, and Image Processing*, 28(3), 323–344.
- Pike, R. J. y Wilson, S. E. (1971). Elevation-relief ratio, hypsometric integral, and geomorphic area-altitude analysis. *Geological Society of America Bulletin*, 82(4), 1079–1084.
- Quinn, P., Beven, K., Chevallier, P. y Planchon, O. (1991). The prediction of hillslope flow paths for distributed hydrological modelling using digital terrain models. *Hydrological Processes*, 5(1), 59–79.
- Strahler, A. N. (1952). Hypsometric (area-altitude) analysis of erosional topography. *Geological Society of America Bulletin*, 63(11), 1117–1142.
- Weiss, A. D. (2001). Topographic position and landforms analysis. Póster, *ESRI International User Conference*, San Diego.
- Wilson, M. F. J., O'Connell, B., Brown, C., Guinan, J. C. y Grehan, A. J. (2007). Multiscale terrain analysis of multibeam bathymetry data for habitat mapping on the continental slope. *Marine Geodesy*, 30(1–2), 3–35.
- Yokoyama, R., Shirasawa, M. y Pike, R. J. (2002). Visualizing topography by openness: a new application of image processing to digital elevation models. *Photogrammetric Engineering & Remote Sensing*, 68(3), 257–265.
- Zakšek, K., Oštir, K. y Kokalj, Ž. (2011). Sky-view factor as a relief visualization technique. *Remote Sensing*, 3(2), 398–415.
- Zevenbergen, L. W. y Thorne, C. R. (1987). Quantitative analysis of land surface topography. *Earth Surface Processes and Landforms*, 12(1), 47–56.

### Forma de polígonos

- Andrew, A. M. (1979). Another efficient algorithm for convex hulls in two dimensions. *Information Processing Letters*, 9(5), 216–219.
- Birch, C. P. D., Oom, S. P. y Beecham, J. A. (2007). Rectangular and hexagonal grids used for observation, experiment and simulation in ecology. *Ecological Modelling*, 206(3–4), 347–359.
- Chaikin, G. M. (1974). An algorithm for high-speed curve generation. *Computer Graphics and Image Processing*, 3(4), 346–349.
- McGarigal, K. y Marks, B. J. (1995). *FRAGSTATS: spatial pattern analysis program for quantifying landscape structure*. USDA Forest Service, General Technical Report PNW-GTR-351.
- Polsby, D. D. y Popper, R. D. (1991). The third criterion: compactness as a procedural safeguard against partisan gerrymandering. *Yale Law & Policy Review*, 9(2), 301–353.
- Toussaint, G. T. (1983). Solving geometric problems with the rotating calipers. *Proceedings of IEEE MELECON '83*, Atenas.
- Welzl, E. (1991). Smallest enclosing disks (balls and ellipsoids). En *New Results and New Trends in Computer Science*, Lecture Notes in Computer Science 555, 359–370.

### Exactitud del MDT

- Höhle, J. y Höhle, M. (2009). Accuracy assessment of digital elevation models by means of robust statistical methods. *ISPRS Journal of Photogrammetry and Remote Sensing*, 64(4), 398–406.

### Geometría computacional

- Bowyer, A. (1981). Computing Dirichlet tessellations. *The Computer Journal*, 24(2), 162–166.
- Dijkstra, E. W. (1959). A note on two problems in connexion with graphs. *Numerische Mathematik*, 1, 269–271.
- Edelsbrunner, H. y Mücke, E. P. (1994). Three-dimensional alpha shapes. *ACM Transactions on Graphics*, 13(1), 43–72.
- Watson, D. F. (1981). Computing the n-dimensional Delaunay tessellation with application to Voronoi polytopes. *The Computer Journal*, 24(2), 167–172.

### Segmentación de copas en nubes terrestres

- Tao, S., Wu, F., Guo, Q., Wang, Y., Li, W., Xue, B., Hu, X., Li, P., Tian, D., Li, C., Yao, H., Li, Y., Xu, G. y Fang, J. (2015). Segmenting tree crowns from terrestrial and mobile LiDAR data by exploring ecological theories. *ISPRS Journal of Photogrammetry and Remote Sensing*, 110, 66–76.

### Ráster y vectores

- Douglas, D. H. y Peucker, T. K. (1973). Algorithms for the reduction of the number of points required to represent a digitized line or its caricature. *The Canadian Cartographer*, 10(2), 112–122.
- Felzenszwalb, P. F. y Huttenlocher, D. P. (2012). Distance transforms of sampled functions. *Theory of Computing*, 8, art. 19, 415–428.
- Keys, R. G. (1981). Cubic convolution interpolation for digital image processing. *IEEE Transactions on Acoustics, Speech, and Signal Processing*, 29(6), 1153–1160.
- Ledoux, H., Arroyo Ohori, K. y Meijers, M. (2014). A triangulation-based approach to automatically repair GIS polygons. *Computers & Geosciences*, 66, 121–131.
- Zhang, T. Y. y Suen, C. Y. (1984). A fast parallel algorithm for thinning digital patterns. *Communications of the ACM*, 27(3), 236–239.

### Registro de nubes, estimación de volumen y formatos

- ASPRS (2019). *LAS Specification 1.4 – R15*. American Society for Photogrammetry and Remote Sensing.
- Besl, P. J. y McKay, N. D. (1992). A method for registration of 3-D shapes. *IEEE Transactions on Pattern Analysis and Machine Intelligence*, 14(2), 239–256.
- Chen, Y. y Medioni, G. (1992). Object modelling by registration of multiple range images. *Image and Vision Computing*, 10(3), 145–155.
- Chetverikov, D., Svirko, D., Stepanov, D. y Krsek, P. (2002). The trimmed iterative closest point algorithm. *Proceedings of the 16th International Conference on Pattern Recognition*, 3, 545–548.
- Husch, B., Beers, T. W. y Kershaw, J. A. (2003). *Forest Mensuration* (4.ª ed.). John Wiley & Sons. (Fórmula de Smalian.)
- Kozak, A., Munro, D. D. y Smith, J. H. G. (1969). Taper functions and their application in forest inventory. *The Forestry Chronicle*, 45(4), 278–283.
- Isenburg, M. (2013). LASzip: lossless compression of LiDAR data. *Photogrammetric Engineering & Remote Sensing*, 79(2), 209–217.
- Liang, X., Kankare, V., Hyyppä, J., Wang, Y., Kukko, A., Haggrén, H., et al. (2016). Terrestrial laser scanning in forest inventories. *ISPRS Journal of Photogrammetry and Remote Sensing*, 115, 63–77.
- Umeyama, S. (1991). Least-squares estimation of transformation parameters between two point patterns. *IEEE Transactions on Pattern Analysis and Machine Intelligence*, 13(4), 376–380.

### Índices espectrales

- Gao, B.-C. (1996). NDWI: a normalized difference water index for remote sensing of vegetation liquid water from space. *Remote Sensing of Environment*, 58(3), 257–266.
- Gitelson, A. A., Kaufman, Y. J. y Merzlyak, M. N. (1996). Use of a green channel in remote sensing of global vegetation from EOS-MODIS. *Remote Sensing of Environment*, 58(3), 289–298.
- Gitelson, A. A., Kaufman, Y. J., Stark, R. y Rundquist, D. (2002). Novel algorithms for remote estimation of vegetation fraction. *Remote Sensing of Environment*, 80(1), 76–87.
- Huete, A. R. (1988). A soil-adjusted vegetation index (SAVI). *Remote Sensing of Environment*, 25(3), 295–309.
- Huete, A., Didan, K., Miura, T., Rodriguez, E. P., Gao, X. y Ferreira, L. G. (2002). Overview of the radiometric and biophysical performance of the MODIS vegetation indices. *Remote Sensing of Environment*, 83(1–2), 195–213.
- Key, C. H. y Benson, N. C. (2006). Landscape assessment: ground measure of severity, the Composite Burn Index, and remote sensing of severity, the Normalized Burn Ratio. En *FIREMON: Fire Effects Monitoring and Inventory System*, USDA Forest Service, RMRS-GTR-164-CD.
- McFeeters, S. K. (1996). The use of the Normalized Difference Water Index (NDWI) in the delineation of open water features. *International Journal of Remote Sensing*, 17(7), 1425–1432.
- ITU-T (2019). *Recommendation T.800 | ISO/IEC 15444-1: JPEG 2000 image coding system, Part 1: Core coding system*.
- Taubman, D. S. y Marcellin, M. W. (2002). *JPEG2000: Image Compression Fundamentals, Standards and Practice*. Kluwer.
- Rouse, J. W., Haas, R. H., Schell, J. A. y Deering, D. W. (1974). Monitoring vegetation systems in the Great Plains with ERTS. *NASA SP-351*, 309–317.
- Woebbecke, D. M., Meyer, G. E., Von Bargen, K. y Mortensen, D. A. (1995). Color indices for weed identification under various soil, residue, and lighting conditions. *Transactions of the ASAE*, 38(1), 259–269.

Las comparaciones con otros programas (FUSION, MCC-LIDAR, lidR) están en `docs/REFERENCIA.md`.

### Radiación solar, tejados y viento

- Kasten, F. (1996). The Linke turbidity factor based on improved values of the integral Rayleigh optical thickness. *Solar Energy*, 56(3), 239–244.
- Kasten, F. y Young, A. T. (1989). Revised optical air mass tables and approximation formula. *Applied Optics*, 28(22), 4735–4738.
- McCune, B. y Keon, D. (2002). Equations for potential annual direct incident radiation and heat load. *Journal of Vegetation Science*, 13(4), 603–606.
- Michalsky, J. J. (1988). The Astronomical Almanac's algorithm for approximate solar position (1950–2050). *Solar Energy*, 40(3), 227–235.
- Rabbani, T., van den Heuvel, F. y Vosselman, G. (2006). Segmentation of point clouds using smoothness constraint. *International Archives of Photogrammetry, Remote Sensing and Spatial Information Sciences*, 36(5), 248–253.
- Rigollier, C., Bauer, O. y Wald, L. (2000). On the clear sky model of the ESRA (European Solar Radiation Atlas) with respect to the Heliosat method. *Solar Energy*, 68(1), 33–48.
- Winstral, A., Elder, K. y Davis, R. E. (2002). Spatial snow modeling of wind-redistributed snow using terrain-based parameters. *Journal of Hydrometeorology*, 3(5), 524–538.

## 18. Acerca de

**HIPSO** · Procesamiento y edición de nubes de puntos LiDAR.
Autor: Julio M. Sevilla.
Contacto: julio@jsevilla.es · https://es.linkedin.com/in/juliomsevilla

Se agradecen todas las aportaciones y la detección de errores; los errores se irán corrigiendo en la medida de lo posible.

Uso gratuito. Consulta `LICENSE` para las condiciones y `THIRD_PARTY_LICENSES.md` y `NOTICE` para los componentes de terceros.
