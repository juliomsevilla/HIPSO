//! Las herramientas que no tienen una ventana propia: una ventana genérica que dibuja las
//! opciones de la orden de `hipso` a partir de su esquema (el mismo que usa el constructor de
//! flujos), las ejecuta en segundo plano y abre en el mapa lo que producen. Cada herramienta nueva
//! nace como orden de la línea de comandos y entra aquí sin escribir una ventana.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hipso_core::model::{self, Kind};

use super::*;

/// Las herramientas de esta ventana: orden, icono, rótulo de botón grande y de botón pequeño.
pub const TOOLS: [(&str, &str, &str, &str); 49] = [
    ("extract", "@extract", "Extraer\nvalores", "Extraer valores"),
    ("join-table", "@jointable", "Unir\ntabla", "Unir tabla"),
    ("merge", "@merge", "Combinar\ncapas", "Combinar capas"),
    ("split", "@split", "Dividir\npor campo", "Dividir por campo"),
    ("clip-vector", "@clipvec", "Recortar\ncapa", "Recortar capa"),
    ("near", "@near", "Cercanía", "Cercanía"),
    ("summary", "@summary", "Resumen\nestadístico", "Resumen estadístico"),
    ("rasterize", "@rasterize", "Rasterizar", "Rasterizar"),
    ("focal", "@focal", "Filtro\nfocal", "Filtro focal"),
    ("rstats", "@rstats", "Estadísticas\nráster", "Estadísticas ráster"),
    ("tabulate", "@tabulate", "Tabular\náreas", "Tabular áreas"),
    ("fix-topology", "@fixtopo", "Reparar\ntopología", "Reparar topología"),
    ("simplify", "@simplify", "Simplificar", "Simplificar"),
    ("parallel", "@parallel", "Paralela", "Paralela"),
    ("fields", "@fields", "Quitar y renombrar\ncampos", "Quitar y renombrar campos"),
    ("dtm-validate", "@dtmcheck", "Validar\nMDT", "Validar MDT"),
    ("canopy-gaps", "@gaps", "Huecos\ndel dosel", "Huecos del dosel"),
    ("voxel-metrics", "@voxels", "Métricas de\nvóxeles", "Métricas de vóxeles"),
    ("trees3d", "@trees3d", "Segmentar\ncon puntos", "Segmentar con puntos"),
    ("tree-metrics", "@treemetrics", "Métricas\npor árbol", "Métricas por árbol"),
    ("hypsometry", "@t_hypso", "Curva\nhipsométrica", "Curva hipsométrica"),
    ("shape-metrics", "@shapemetrics", "Métricas\nde forma", "Métricas de forma"),
    ("grid", "@grid", "Crear\nmalla", "Crear malla"),
    ("table-to-points", "@tablepoints", "Tabla a\npuntos", "Tabla a puntos"),
    ("bounding", "@bounding", "Envolvente\nmínima", "Envolvente mínima"),
    ("polygons-to-lines", "@poly2line", "Polígonos\na líneas", "Polígonos a líneas"),
    ("lines-to-polygons", "@line2poly", "Líneas a\npolígonos", "Líneas a polígonos"),
    ("split-polygons", "@splitpoly", "Dividir polígonos\ncon líneas", "Dividir polígonos con líneas"),
    ("vertices", "@vertices", "Vértices\na puntos", "Vértices a puntos"),
    ("remove-holes", "@noholes", "Quitar\nhuecos", "Quitar huecos"),
    ("smooth", "@smooth", "Suavizar\nlíneas", "Suavizar líneas"),
    ("random-points", "@randompoints", "Puntos\naleatorios", "Puntos aleatorios"),
    ("regular-points", "@regularpoints", "Puntos\nregulares", "Puntos regulares"),
    ("drape", "@drape", "Poner\naltura", "Poner altura"),
    ("cells-to-points", "@cellpoints", "Celdas a\npuntos", "Celdas a puntos"),
    ("cells-to-polygons", "@cellpolys", "Celdas a\npolígonos", "Celdas a polígonos"),
    ("concave-hull", "@concavehull", "Casco\ncóncavo", "Casco cóncavo"),
    ("solar", "@solar", "Radiación\nsolar", "Radiación solar"),
    ("solar-roofs", "@solarroofs", "Tejados\nsolares", "Tejados solares"),
    ("wind-exposure", "@wind", "Exposición\nal viento", "Exposición al viento"),
    ("ml-check", "@mlcheck", "Comprobar\ndatos", "Comprobar datos"),
    ("ml-cluster", "@mlcluster", "Agrupación", "Agrupación"),
    ("ml-train", "@mltrain", "Clasificación/\nregresión", "Clasificación/regresión"),
    ("ml-apply", "@mlapply", "Aplicar\nmodelos", "Aplicar modelos"),
    ("kernel-density", "@kde", "Densidad de\nnúcleo", "Densidad de núcleo"),
    ("dbscan", "@dbscan", "Grupos por\ndensidad", "Grupos por densidad"),
    ("tls-classify", "@tlsclassify", "Clasificar\nárboles y suelo", "Clasificar árboles y suelo"),
    ("tls-trees", "@tlstrees", "Separar\nárboles", "Separar árboles"),
    ("tls-volume", "@tlsvolume", "Cubicar\nárboles", "Cubicar árboles"),
];

/// Las opciones de las herramientas TLS que casi nunca hay que tocar y van en «Ajustes avanzados».
fn tls_advanced(tool: &str, id: &str) -> bool {
    match tool {
        "tls-classify" => matches!(id, "voxel" | "keep_ground"),
        "tls-trees" => matches!(id, "voxel" | "stripe_low" | "stripe_high" | "crown_reach" | "tile" | "buffer"),
        "tls-volume" => matches!(
            id,
            "base_height" | "top_diameter" | "log_length" | "thick_diameter" | "fork_height" | "stool_distance"
                | "axes" | "model_cloud" | "stem_classes"
        ),
        _ => false,
    }
}

/// El párrafo de ayuda de la ventana de cada herramienta: qué hace, qué espera y qué escribe.
pub(crate) fn help_for(name: &str) -> &'static str {
    match name {
        "extract" => "Añade a una capa un campo por cada banda de uno o varios rásteres, con el valor que hay bajo cada elemento: el de la celda bajo un punto, o el estadístico de las celdas que cubre una línea o un polígono. Sirve, por ejemplo, para saber el valor del modelo de alturas (CHM) en cada parcela o en cada árbol. Los campos nuevos llevan el prefijo que se escriba y el número de banda. Escribe una capa nueva; la original no se toca.",
        "join-table" => "Une a una capa las columnas de una tabla (CSV, texto o Excel) o de otra capa vectorial comparando un campo clave de la primera con una columna de la segunda. La geometría del resultado es la de la primera capa, y de cada clave se toma la primera fila que la tenga. Sirve, por ejemplo, para pasar a las parcelas el inventario de campo o los datos de los montes a los que pertenecen. Los elementos sin pareja quedan con los campos nuevos vacíos. Escribe una capa nueva; la original no se toca.",
        "merge" => "Junta varias capas del mismo tipo de geometría (todas de puntos, de líneas o de polígonos) en una sola. Los campos de la capa resultante son la unión de los de todas; lo que una capa no tiene queda vacío. Si se pide, se añade un campo con el nombre del archivo de origen de cada elemento.",
        "split" => "Escribe una capa por cada valor distinto de un campo: un archivo por rodal, por especie, por municipio… Los archivos se guardan en la carpeta indicada, con el valor en el nombre, y se abren en el mapa al terminar.",
        "clip-vector" => "Recorta una capa de puntos, líneas o polígonos con los polígonos de otra: se queda con lo que cae dentro o, si se marca la casilla, borra lo que cubren y deja el resto. Las líneas y los polígonos se cortan por el borde. Escribe una capa nueva; la original no se toca.",
        "near" => "Añade a cada elemento de una capa la distancia al elemento más cercano de otra capa, el número de orden de ese elemento y, si se pide, uno de sus campos. Con una distancia máxima, los elementos sin nada a su alcance quedan vacíos. Las distancias van en las unidades del mapa.",
        "summary" => "Calcula el recuento, la suma, la media, el mínimo, el máximo y la desviación típica de los campos numéricos de una capa o tabla, con un grupo por cada valor de un campo si se pide agrupar. Escribe una tabla CSV.",
        "rasterize" => "Convierte una capa vectorial en un ráster: cada celda recibe el valor de un campo del último elemento que la cubre, o 1 si no se elige campo. El tamaño de celda se da a mano o se toma de un ráster de referencia, cuyas celdas y sistema de coordenadas pasan a ser los del resultado. Escribe un GeoTIFF.",
        "focal" => "Calcula para cada celda un estadístico de las celdas de su alrededor: media, mediana, mínimo, máximo, suma, rango, desviación, mayoría o suavizado gaussiano. La ventana es un cuadrado o un círculo del radio indicado, en celdas, y se puede exigir un mínimo de celdas con valor. Sirve para suavizar un modelo, quitar ruido o resumir una clasificación. Escribe un GeoTIFF con las celdas del original.",
        "rstats" => "Calcula el recuento, el mínimo, el máximo, la media, la desviación, la mediana, los percentiles y un histograma de las celdas con valor de un ráster, banda por banda. El resultado sale en el registro y como tabla CSV. No modifica el ráster.",
        "tabulate" => "Calcula el área de cada clase de un ráster dentro de cada zona de otro: por ejemplo, la superficie de cada tipo de cobertura en cada municipio. Los dos rásteres deben tener las mismas celdas. Escribe una tabla CSV con una fila por zona y una columna por clase.",
        "fix-topology" => "Repara la topología de una capa de polígonos o de líneas. En polígonos ajusta a una distancia los vértices cercanos de vecinos (y apoya en el borde de otro el que queda cerca de él), de modo que los bordes que debían coincidir coincidan; quita los solapes, dejando la superficie común al polígono elegido; y rellena con el vecino de más borde común los huecos que no pasen de una superficie. En líneas lleva los extremos que se quedan cortos a la línea más cercana, a una distancia como mucho. Con los ajustes en cero solo se reparan los polígonos no válidos y se quitan los solapes. Escribe una capa nueva con los atributos de la original.",
        "simplify" => "Quita vértices de las líneas y de los contornos de una capa: se conserva el que se aleja de la recta entre sus vecinos más que la tolerancia (Douglas y Peucker). En polígonos que comparten bordes, el borde común se simplifica una sola vez para los dos, de modo que no se abren huecos ni solapes; las esquinas donde se juntan tres vecinos y los extremos de las líneas no se mueven. Escribe una capa nueva con los atributos de la original.",
        "parallel" => "Traza la paralela de cada línea a una distancia: positiva a su izquierda según se recorre, negativa a su derecha. Las esquinas exteriores se resuelven con una inglete, que se corta con un bisel cuando se alarga más que el límite, y los lazos que se forman en las esquinas interiores se recortan. Sirve para cunetas, zonas de servidumbre a un lado de una vía o márgenes de un cauce. Para ampliar un polígono, usa el búfer. Escribe una capa nueva con los atributos de la original.",
        "fields" => "Quita campos de la tabla de una capa y renombra otros; los demás conservan sus valores y su tipo. Los nombres se escriben como «viejo=nuevo». Un shapefile corta los nombres a 10 caracteres al guardarse. Escribe una capa nueva; la original no se toca.",
        "dtm-validate" => "Mide la exactitud vertical de un MDT con puntos de control del suelo: los de suelo de una nube (clase 2), una capa de puntos con un campo de cota o una tabla con X, Y y Z. El error de cada punto es MDT − referencia; se dan el sesgo, el error absoluto medio (MAE), el error cuadrático medio (RMSE) y la desviación, y los estadísticos robustos NMAD y LE95 (el percentil 95 del error absoluto), que no se dejan arrastrar por unos pocos puntos malos. Escribe la tabla de errores punto a punto, un resumen y, si se pide, los errores como capa de puntos.",
        "canopy-gaps" => "Encuentra los huecos del dosel: las manchas conectadas de un modelo de altura de copas (CHM) por debajo de una altura. De cada hueco da la superficie, el perímetro, un índice de forma (1 para un círculo), las alturas del CHM dentro y el centro, y resume qué fracción del dosel es hueco. Un hueco cortado por el borde del ráster o por celdas sin dato no se conoce entero y se deja fuera, salvo que se marque. Escribe los polígonos, una tabla y, si se pide, el ráster de huecos.",
        "voxel-metrics" => "Describe la estructura vertical del dosel: la nube se reparte en columnas de celdas y en capas de altura sobre el suelo, y de los puntos de cada vóxel salen un ráster por métrica (puntos, vóxeles ocupados, volumen, relleno, altura máxima y media, entropía de las alturas, fracción de huecos y LAI de MacArthur y Horn). Con un MDT se normalizan las alturas; sin él, la nube ya debe traerlas sobre el suelo.",
        "tls-classify" => "Primer paso con una nube de escáner terrestre o móvil: separa el suelo (clase 2), el ruido bajo el suelo (7), la madera (65) y la hoja o el matorral (5), y añade a cada punto su altura sobre el suelo como atributo `altura`. La Z de la nube no cambia. La madera se reconoce por la forma local de los puntos y por si se llega a ellos desde el suelo siguiendo un tronco o una rama. Escribe una nube nueva con los mismos puntos y el mismo orden.",
        "tls-trees" => "Segundo paso: numera los árboles de una nube que ya pasó por «Clasificar árboles y suelo». Busca los troncos entre 0,7 y 3,5 m de altura, también los de una cepa o los bifurcados bajo 1,3 m, y reparte cada punto de madera y de hoja entre ellos. Escribe la nube con el atributo treeID y una capa de puntos con un árbol por fila (base, diámetro, altura, copa y avisos: BORDE si toca el límite de la parcela, PEQUENO si no llega a 4 m). Las nubes grandes se procesan por teselas con margen, sin cambiar el resultado.",
        "tls-volume" => "Tercer paso: cubica los árboles de una nube con treeID (los que numera «Separar árboles»). Mide el esqueleto, el radio de cada tramo y el volumen del tronco y de las ramas, y reparte la base común de los troncos bifurcados o en cepa entre sus brotes. Escribe una capa o tabla de árboles con el diámetro normal, la altura, los volúmenes y los avisos, y un CSV de trozas; si se piden, también los ejes, los cilindros y las nubes del modelo.",
        "trees3d" => "Segmenta los árboles directamente sobre los puntos, sin ráster, de arriba abajo en la línea de Li et al. (2012): los puntos más altos son cimas y cada punto más bajo se une al árbol que tiene cerca. Sirve donde el CHM esconde árboles bajo otros. Escribe la nube con el atributo treeID, las cimas y una tabla. Con una nube densa, adelgázala antes.",
        "tree-metrics" => "Mide cada árbol de una nube con el atributo treeID (la que escriben «Segmentar con CHM» o «Segmentar con puntos»): altura, base de la copa, longitud y proporción de copa, superficie y radio de la copa, y el volumen de la copa como envolvente convexa y como forma alfa tridimensional, que sigue el contorno real de la copa. Escribe una tabla y la capa de cimas con las métricas.",
        "hypsometry" => "Calcula la curva hipsométrica de un MDT: qué fracción del área queda por encima de cada altura, y la integral hipsométrica (la media menos la mínima entre el rango de alturas: cerca de 1 si casi toda la superficie está alta, cerca de 0 si está baja). Sin polígonos da una curva de todo el ráster; con una capa de polígonos (rodales, cuencas, fincas), una por polígono, con el nombre que dé el campo elegido. Se cuentan las celdas cuyo centro cae en el polígono. Escribe una tabla CSV con una fila por zona y punto de la curva, y en el registro la integral de cada zona.",
        "shape-metrics" => "Añade a cada polígono de una capa sus índices de forma: área, perímetro, perímetro entre área, coeficiente de Gravelius y compacidad de Polsby y Popper (1 en un círculo), índice de dimensión fractal del borde, los dos lados del rectángulo mínimo que lo envuelve, la elongación y el radio de giro. Sirven para comparar rodales, manchas de vegetación o parcelas por su forma. Se calculan con el contorno tal cual, sin generalizarlo. Escribe una capa nueva con los atributos de la original y los campos nuevos.",
        "random-points" => "Reparte puntos al azar: dentro de los polígonos de una capa, a lo largo de sus líneas o en la caja de sus puntos. El número es el total (repartido según el área o la longitud de cada elemento) o, con la casilla, el de cada elemento. Una distancia mínima impide que dos puntos queden más cerca que ella, y la semilla hace que se repitan los mismos puntos. Cada punto lleva su número y el del elemento en el que cae. Escribe una capa de puntos.",
        "drape" => "Pone altura a una capa: cada vértice de sus puntos, líneas o polígonos toma el valor de un ráster (un MDT, por ejemplo) en su posición, interpolado entre las cuatro celdas más próximas, y se le puede sumar una cantidad (la altura de un cable sobre el suelo, por ejemplo). Un vértice fuera del ráster o sobre una celda vacía queda sin dato. Escribe una capa 3D (GeoPackage o, si se pide, shapefile); la capa original no se toca.",
        "cells-to-points" => "Convierte las celdas de un ráster en puntos: uno en el centro de cada celda con valor, con el valor, la columna y la fila (desde la esquina superior izquierda, empezando en 0) como atributos. Con un mínimo y un máximo solo pasan las celdas en ese rango, que es la forma de acotar un ráster grande. Sirve para muestrear en parcelas o llevar un ráster a otro programa. Escribe una capa de puntos.",
        "cells-to-polygons" => "Convierte las celdas de un ráster en polígonos: un cuadrado por cada celda con valor, con el valor, la columna y la fila como atributos. Con un mínimo y un máximo solo pasan las celdas en ese rango. Para agrupar las celdas contiguas de una misma clase en un solo polígono usa «Vectorizar». Escribe una capa de polígonos.",
        "concave-hull" => "Calcula el casco cóncavo de los vértices de una capa: el contorno de su triangulación de Delaunay sin los triángulos de borde de lados largos. A diferencia del casco convexo, se mete en las entrantes, y da la huella real de una nube de árboles, de una copa o de una parcela. La razón va de 0 a 1: con 1 sale el casco convexo y cuanto menor, más se ciñe a los puntos. Con un campo, hace un casco por cada valor. Cada casco lleva el valor del campo, su área y los vértices usados. Escribe una capa de polígonos sin huecos.",
        "solar" => "Calcula la energía solar que recibe cada celda de un MDT o de un modelo de superficie en un periodo, en kWh/m², con cielo despejado y con la sombra del relieve y de lo que lo rodea (edificios y árboles, si la entrada es un MDS). El resultado puede ser la irradiación total, la directa, la difusa o la reflejada, las horas de sol directo o el índice de carga de calor de McCune y Keon, que solo depende de la latitud, la pendiente y la orientación. La latitud sale del sistema de coordenadas del ráster, que debe ser métrico. El periodo se da en días del año (de 1 a 365; el año entero por defecto) y la nubosidad media con el factor de cielo despejado. Es un modelo de cielo despejado, sin datos de tiempo real: el error ronda el 5 al 10 % del total anual de una celda al aire libre. Escribe un GeoTIFF.",
        "solar-roofs" => "Busca los planos de los tejados de una nube con los edificios clasificados (clase 6) y calcula la energía solar que recibe cada uno, con las sombras de los edificios y los árboles de la propia nube, como estudio previo de potencial fotovoltaico. De cada plano da su pendiente, su orientación, su superficie real, la irradiación media (kWh/m² del periodo), la superficie útil (la de las celdas que llegan a la irradiación mínima) y la energía eléctrica estimada con el rendimiento del panel y las pérdidas que se indiquen. Conviene una nube de 10 puntos/m² o más, y es un estudio previo: no coloca paneles ni calcula conexiones, temperatura o nieve. Escribe un shapefile de planos y un GeoTIFF con la irradiación de las celdas de tejado.",
        "wind-exposure" => "Calcula el índice de pendiente de barlovento de Winstral para un viento que sopla de una dirección: la mayor pendiente hacia lo que hay a barlovento de cada celda, hasta una distancia. Es positivo donde algo más alto la protege del viento (resguardo) y negativo donde todo lo que tiene a barlovento es más bajo (exposición), y el valor es el promedio de un sector de rayos a cada lado de la dirección. Sirve para el reparto de la nieve, la erosión eólica o la carga de viento. Escribe un GeoTIFF.",
        "regular-points" => "Reparte puntos a intervalos regulares: una cuadrícula dentro de los polígonos de una capa, un punto cada cierta distancia a lo largo de sus líneas o la cuadrícula en la caja de sus puntos. La cuadrícula parte de la esquina inferior izquierda de la caja de la capa; con la casilla de centrar, medio paso más allá, de modo que los puntos quedan en el centro de las celdas. Cada punto lleva su número y el del elemento en el que cae. Escribe una capa de puntos.",
        "grid" => "Crea una malla de rectángulos o de hexágonos que cubre una capa, un ráster o una extensión escrita, con el centro de cada celda (X, Y), su columna y su fila en la tabla. Los rectángulos son cuadrados si no se da otra altura; los hexágonos se encajan sin huecos, con una punta al norte, y su tamaño es la distancia entre los centros de dos vecinos de una fila. Con una capa de polígonos, la malla se queda solo con las celdas cuyo centro cae dentro (o, si se marca la casilla, con las que los tocan). Sirve para unidades de muestreo, teselas de trabajo y mapas de densidad. Escribe una capa de polígonos.",
        "table-to-points" => "Convierte una tabla (CSV, texto o Excel) con columnas de coordenadas en una capa de puntos, con todas las columnas como atributos. Las columnas de la X y de la Y se eligen en las listas o, si no, se buscan entre los nombres habituales (x, este, lon… y y, norte, lat…); admiten coma o punto decimal. Las filas sin las dos coordenadas se dejan fuera y se cuentan. La tabla no dice su sistema de coordenadas: hay que dar el código EPSG, o la capa queda sin él. Escribe una capa de puntos.",
        "bounding" => "Calcula la envolvente mínima de una capa de puntos, líneas o polígonos: el polígono convexo que contiene todos los vértices, el rectángulo girado de menor área, el círculo más pequeño o la caja alineada con los ejes. Se calcula de toda la capa (un polígono, con el número de elementos y el área) o, si se marca la casilla, de cada elemento, que conserva sus atributos. Un elemento que no tiene envolvente (un punto suelto, o tres puntos alineados) se deja fuera. Escribe una capa de polígonos.",
        "polygons-to-lines" => "Convierte los contornos de una capa de polígonos en líneas: cada anillo es una línea cerrada con los atributos de su polígono y un campo HUECO (0 el contorno exterior, 1 el de un hueco). Sirve para medir o dibujar solo el borde, y como paso previo a trabajar con las líneas. Escribe una capa de líneas.",
        "lines-to-polygons" => "Forma polígonos con las líneas de una capa: las líneas se parten en todos sus cruces y contactos, se quitan los cabos sueltos y cada recinto cerrado que queda es un polígono; si dentro de uno hay otro grupo de líneas sin tocarlo, es su hueco. Los atributos de las líneas no pasan a los polígonos, porque un recinto lo forman varias: la capa nueva tiene ID y AREA_M2. Dos puntos a menos de la tolerancia son el mismo. Las líneas que no cierran nada no producen polígono. Escribe una capa de polígonos.",
        "split-polygons" => "Divide los polígonos de una capa por donde los cruzan las líneas de otra. Cada trozo es un elemento nuevo con los atributos del polígono y el campo PARTE (de 1 a n dentro de su polígono). Una línea que entra y no llega a salir (un cabo) no divide, y un polígono que ninguna línea cruza se queda entero. Los huecos del polígono siguen siéndolo. Escribe una capa de polígonos.",
        "vertices" => "Convierte los vértices de una capa de líneas o de polígonos en puntos, con los atributos del elemento y los campos PARTE y ORDEN (el número de la parte y el del vértice dentro de ella). En un polígono no se repite el vértice que cierra el anillo. Con la casilla, solo el primero y el último de cada línea. Escribe una capa de puntos.",
        "remove-holes" => "Quita los huecos de los polígonos: todos, o solo los de un área máxima o menor, que es lo habitual para limpiar huecos pequeños de una clasificación o de un recorte sin tocar los lagos o claros grandes. Los atributos no cambian. Escribe una capa de polígonos.",
        "smooth" => "Suaviza líneas y contornos de polígonos cortando esquinas (Chaikin): en cada pasada cada segmento se sustituye por los puntos a un cuarto y a tres cuartos de su longitud, de modo que los vértices casi se duplican y el trazo converge a una curva suave. Las líneas conservan sus dos extremos; un polígono encoge un poco, porque la curva queda dentro de su contorno original. Pasadas de 1 a 8. Escribe una capa del mismo tipo.",
        "ml-check" => "Revisa las muestras y los rásteres antes de entrenar un modelo con muestras. Da la normalidad de cada variable (Shapiro–Wilk, asimetría y curtosis), la colinealidad (VIF y los pares con correlación de 0,9 o más), los datos vacíos, el equilibrio de las clases y la autocorrelación espacial de la respuesta (I de Moran). El informe dice qué suponen los modelos: el bosque aleatorio y el boosting no exigen normalidad, linealidad ni varianza constante. Los rásteres pueden tener distinta celda, extensión y sistema: se igualan antes. No escribe archivos. Para agrupar sin muestras no hace falta: «Agrupación» ya revisa los datos.",
        "ml-cluster" => "Agrupa los píxeles de varios rásteres sin muestras de entrenamiento. K-medias necesita el número de grupos; ISODATA parte de un número y divide o une grupos hasta ajustarlo entre un mínimo y un máximo. Los grupos se aprenden de una muestra de píxeles (estandarizados) y después se asigna cada píxel del ráster, por franjas, de modo que sirve para superficies muy grandes. El registro da el tamaño de cada grupo, la silueta y el índice de Calinski–Harabasz. Antes de agrupar revisa los datos (normalidad, colinealidad) en el registro. Los rásteres pueden tener distinta celda, extensión y sistema: se igualan a una rejilla común. Escribe un GeoTIFF de grupos (el 0 es sin datos) y, junto a él y con su nombre, el modelo (JSON) para asignar los mismos grupos a otros rásteres con «Aplicar modelos».",
        "ml-train" => "Entrena un bosque aleatorio o un boosting de árboles (como XGBoost) con muestras de puntos o de polígonos sobre varios rásteres, para clasificar o para estimar un valor. Los rásteres pueden tener distinta celda, extensión y sistema: se igualan a una rejilla común (la celda más fina o la más gruesa, el sistema que más comparten y la zona que cubren todos). Una parte de las muestras se reserva para probar el modelo; por defecto, por polígono entero, que es lo honrado cuando los píxeles vecinos se parecen. Se puede conservar solo el conjunto de variables que suman un porcentaje de la importancia por permutación. En el registro salen la comprobación de los datos, el reparto, la importancia de cada variable y las métricas del entrenamiento y de la prueba (exactitud, kappa, F1 y matriz de confusión, o R², RMSE y sesgo). Escribe el modelo (JSON) y un informe de texto; el modelo se aplica con «Aplicar modelos».",
        "ml-apply" => "Aplica un modelo guardado (por «Clasificación/regresión» o, para asignar los mismos grupos a otros rásteres, por «Agrupación») a otros rásteres: da un ráster de clases, de valores o de grupos. Los rásteres deben ser las mismas variables que en el entrenamiento y en el mismo orden; si los nombres no coinciden se usan por posición y se avisa. Por defecto se usan el sistema y la celda del entrenamiento. Se procesa por franjas, de modo que la superficie no está limitada por la memoria. Con la casilla de confianza escribe también la probabilidad de la clase elegida en cada píxel. Escribe un GeoTIFF y una tabla con el nombre de cada clase.",
        "kernel-density" => "Convierte una capa de puntos en un mapa de calor: cada punto reparte su peso en un disco con un núcleo suave (cuártico, triweight, Epanechnikov, triangular o uniforme) y el ráster suma lo que aporta cada uno. El valor de cada celda es el peso por unidad de área del mapa, y la suma de todas las celdas por su superficie da el número de puntos (o la suma de los pesos). El radio decide cuánto se alisa: si no se escribe, se usa la regla de Scott, que parte de la dispersión de los puntos y de cuántos son, y es solo un punto de partida. Con un campo numérico, cada punto pesa lo que diga. Con una nube LAS/LAZ en lugar de una capa, cuenta todos sus puntos (o los de una clase) sin ruido. Escribe un GeoTIFF.",
        "dbscan" => "Agrupa los puntos de una capa por densidad (DBSCAN): un punto con al menos el mínimo de vecinos a la distancia indicada, él incluido, es núcleo de un grupo; los núcleos que se alcanzan unos a otros forman el mismo grupo, y los puntos que quedan junto a un núcleo se unen al grupo del más cercano. El resto es ruido. A diferencia de las k-medias, no hay que decir cuántos grupos son y encuentra formas cualesquiera. Añade a la capa el campo cluster (0, 1, 2…; -1 es ruido). Con una nube LAS/LAZ (o una de sus clases) sale una capa de puntos con los campos cluster y clase. Escribe una capa nueva; la original no se toca.",
        _ => "",
    }
}

/// Los nombres cortos de las opciones en la ventana: la etiqueta va junto al control, como en las
/// demás ventanas, así que no caben frases; lo que explica una opción está en su ayuda de debajo.
pub(crate) fn short_label(tool: &str, id: &str) -> Option<String> {
    let own = match (tool, id) {
        ("ml-train" | "ml-check", "samples") => Some("Capa de muestras"),
        ("ml-train" | "ml-check", "field") => Some("Campo de la respuesta"),
        ("ml-train" | "ml-check", "target") => Some("La respuesta es"),
        ("ml-train" | "ml-check" | "ml-cluster" | "ml-apply", "cell") => Some("Celda de la rejilla"),
        ("ml-train" | "ml-check" | "ml-cluster" | "ml-apply", "extent") => Some("Extensión"),
        ("ml-train" | "ml-check" | "ml-cluster" | "ml-apply", "epsg") => Some("EPSG de la rejilla"),
        ("ml-train" | "ml-check" | "ml-cluster" | "ml-apply", "src_nodata") => Some("Valor sin datos"),
        ("ml-train", "method") => Some("Método"),
        ("ml-train", "test") => Some("Parte para la prueba"),
        ("ml-train", "split") => Some("Reparto"),
        ("ml-train", "block") => Some("Lado del bloque (píxeles)"),
        ("ml-train", "importance") => Some("Importancia que se conserva (%)"),
        ("ml-train", "repeats") => Some("Repeticiones de la permutación"),
        ("ml-train", "max_per_class") => Some("Tope de muestras por clase"),
        ("ml-train", "max_per_polygon") => Some("Tope de píxeles por polígono"),
        ("ml-train", "trees") => Some("Bosque: árboles"),
        ("ml-train", "max_depth") => Some("Bosque: profundidad máxima"),
        ("ml-train", "min_leaf") => Some("Bosque: hoja mínima"),
        ("ml-train", "mtry") => Some("Bosque: variables por división"),
        ("ml-train", "tree_sample") => Some("Bosque: muestras por árbol"),
        ("ml-train", "rounds") => Some("Boosting: rondas"),
        ("ml-train", "eta") => Some("Boosting: tasa de aprendizaje"),
        ("ml-train", "depth") => Some("Boosting: profundidad"),
        ("ml-train", "lambda") => Some("Boosting: regularización L2"),
        ("ml-train", "gamma") => Some("Boosting: ganancia mínima"),
        ("ml-train", "min_child_weight") => Some("Boosting: peso mínimo de hoja"),
        ("ml-train", "subsample") => Some("Boosting: filas por árbol"),
        ("ml-train", "colsample") => Some("Boosting: variables por árbol"),
        ("ml-train", "early_stop") => Some("Boosting: parar tras (rondas)"),
        ("ml-train" | "ml-cluster" | "ml-check", "seed") => Some("Semilla"),
        ("ml-check", "sample") | ("ml-cluster", "sample") => Some("Píxeles de muestra"),
        ("ml-check", "unsupervised") => Some("Para k-medias o ISODATA"),
        ("ml-cluster", "method") => Some("Método"),
        ("ml-cluster", "groups") => Some("Grupos (de partida en ISODATA)"),
        ("ml-cluster", "min_groups") => Some("ISODATA: mínimo de grupos"),
        ("ml-cluster", "max_groups") => Some("ISODATA: máximo de grupos"),
        ("ml-cluster", "min_size") => Some("ISODATA: tamaño mínimo del grupo"),
        ("ml-cluster", "split_std") => Some("ISODATA: dispersión que divide"),
        ("ml-cluster", "merge_dist") => Some("ISODATA: distancia que une"),
        ("ml-cluster", "starts") => Some("K-medias: sembrados"),
        ("ml-cluster", "model") | ("ml-apply", "model") => Some("Modelo (JSON)"),
        ("ml-apply", "confidence") => Some("Escribir la confianza"),
        ("dtm-validate", "dtm") => Some("MDT"),
        ("dtm-validate", "reference") => Some("Puntos de control"),
        ("dtm-validate", "sampling") => Some("Lectura del MDT"),
        ("dtm-validate", "class") => Some("Clase de suelo"),
        ("dtm-validate", "z_field") => Some("Campo de la cota"),
        ("dtm-validate", "x_field") => Some("Columna X"),
        ("dtm-validate", "y_field") => Some("Columna Y"),
        ("dtm-validate", "max_error") => Some("Error máximo (m)"),
        ("dtm-validate", "no_csv") => Some("Sin tabla de errores"),
        ("dtm-validate", "shp") => Some("Errores como capa de puntos"),
        ("canopy-gaps", "input") => Some("CHM"),
        ("canopy-gaps", "height") => Some("Altura del hueco (m)"),
        ("canopy-gaps", "min_area") => Some("Área mínima (m²)"),
        ("canopy-gaps", "max_area") => Some("Área máxima (m²)"),
        ("canopy-gaps", "include_edge") => Some("Conservar los cortados por el borde"),
        ("canopy-gaps", "raster") => Some("Escribir el ráster de huecos"),
        ("canopy-gaps", "gpkg") => Some("Escribir GeoPackage"),
        ("tls-classify" | "tls-trees" | "tls-volume", "inputs") => Some("Nubes terrestres"),
        ("tls-classify", "voxel") => Some("Detalle de trabajo (m)"),
        ("tls-classify", "ground_only") => Some("Solo suelo, ruido y altura"),
        ("tls-classify", "keep_ground") => Some("Respetar la clase 2 que ya trae"),
        ("tls-trees", "layer") => Some("Capa de árboles"),
        ("tls-trees", "voxel") => Some("Detalle de trabajo (m)"),
        ("tls-trees", "stripe_low") => Some("Altura donde empieza la búsqueda de troncos (m)"),
        ("tls-trees", "stripe_high") => Some("Altura donde acaba (m)"),
        ("tls-trees", "no_small") => Some("No numerar árboles pequeños sin tronco"),
        ("tls-trees", "crown_reach") => Some("Alcance de la copa sin tronco (m)"),
        ("tls-trees", "tile") => Some("Lado de las teselas (m)"),
        ("tls-trees", "buffer") => Some("Margen de las teselas (m)"),
        ("tls-volume", "csv") => Some("Escribir también un CSV"),
        ("tls-volume", "base_height") => Some("Altura de la primera troza (m)"),
        ("tls-volume", "top_diameter") => Some("Diámetro del fin del fuste (m)"),
        ("tls-volume", "log_length") => Some("Longitud de la troza (m)"),
        ("tls-volume", "thick_diameter") => Some("Diámetro de la madera gruesa (m)"),
        ("tls-volume", "fork_height") => Some("Altura que separa brotes de ramas (m)"),
        ("tls-volume", "stool_distance") => Some("Distancia máxima entre brotes de una cepa (m)"),
        ("tls-volume", "single") => Some("Toda la nube es un solo árbol"),
        ("tls-volume", "axes") => Some("Escribir ejes y cilindros"),
        ("tls-volume", "model_cloud") => Some("Escribir la nube del modelo"),
        ("tls-volume", "stem_classes") => Some("Escribir la nube con tronco y ramas clasificados"),
        ("voxel-metrics", "inputs") | ("trees3d", "inputs") => Some("Nubes"),
        ("voxel-metrics", "dtm") | ("trees3d", "dtm") | ("tree-metrics", "dtm") => Some("MDT"),
        ("voxel-metrics", "cell") => Some("Lado de la columna (m)"),
        ("voxel-metrics", "dz") => Some("Grosor de capa (m)"),
        ("voxel-metrics", "max_height") => Some("Altura máxima (m)"),
        ("voxel-metrics", "min_points") => Some("Puntos por vóxel ocupado"),
        ("voxel-metrics", "ground_height") => Some("Altura de suelo (m)"),
        ("voxel-metrics", "k") => Some("Coeficiente de extinción"),
        ("voxel-metrics", "metrics") => Some("Métricas"),
        ("voxel-metrics", "returns") => Some("Retornos"),
        ("voxel-metrics", "class") | ("trees3d", "class") | ("tree-metrics", "class") => Some("Clases"),
        ("voxel-metrics", "tile") | ("trees3d", "tile") => Some("Lado de las teselas (m)"),
        ("voxel-metrics", "same_as") | ("tree-metrics", "same_as") => Some("Calcular igual que (otra salida de métricas)"),
        ("trees3d", "hmin") => Some("Altura mínima (m)"),
        ("trees3d", "dt1") => Some("Separación bajo la altura Zu (m)"),
        ("trees3d", "dt2") => Some("Separación sobre la altura Zu (m)"),
        ("trees3d", "zu") => Some("Altura Zu (m)"),
        ("trees3d", "radius") => Some("Radio de unión (m)"),
        ("trees3d", "min_points") | ("tree-metrics", "min_points") => Some("Puntos mínimos por árbol"),
        ("trees3d", "buffer") => Some("Margen de las teselas (m)"),
        ("trees3d", "no_cloud") => Some("Sin nube con treeID"),
        ("trees3d", "no_csv") => Some("Sin tabla de cimas"),
        ("trees3d", "no_shp") | ("tree-metrics", "no_shp") => Some("Sin capa de cimas"),
        ("tree-metrics", "input") => Some("Nube con treeID"),
        ("tree-metrics", "normalized") => Some("Las alturas ya son sobre el suelo"),
        ("tree-metrics", "gap") => Some("Salto que cierra la copa (m)"),
        ("tree-metrics", "crown_min") => Some("Altura mínima de copa (m)"),
        ("tree-metrics", "alpha") => Some("Radio alfa (m)"),
        ("tree-metrics", "dim") => Some("Atributo que numera los individuos"),
        ("hypsometry", "input") => Some("MDT"),
        ("hypsometry", "zones") => Some("Polígonos (opcional)"),
        ("hypsometry", "name_field") => Some("Campo con el nombre de la zona"),
        ("hypsometry", "bins") => Some("Intervalos de altura"),
        ("hypsometry", "z_factor") => Some("Factor Z"),
        ("shape-metrics", "input") => Some("Capa de polígonos"),
        ("grid", "input") => Some("Capa o ráster que cubre"),
        ("grid", "extent") => Some("O una extensión (X mín, Y mín, X máx, Y máx)"),
        ("grid", "cell") => Some("Lado de la celda"),
        ("grid", "cell_y") => Some("Altura (si no es igual al lado)"),
        ("grid", "hexagons") => Some("Celdas hexagonales"),
        ("grid", "clip") => Some("Solo donde hay estos polígonos"),
        ("grid", "touch") => Some("Conservar las que tocan los polígonos"),
        ("grid", "epsg") => Some("Código EPSG"),
        ("table-to-points", "input") => Some("Tabla"),
        ("table-to-points", "x") => Some("Columna X"),
        ("table-to-points", "y") => Some("Columna Y"),
        ("table-to-points", "epsg") => Some("Código EPSG de las coordenadas"),
        ("bounding", "input") | ("vertices", "input") | ("smooth", "input") => Some("Capa"),
        ("bounding", "shape") => Some("Envolvente"),
        ("bounding", "by_feature") => Some("Una por elemento"),
        ("polygons-to-lines", "input") | ("remove-holes", "input") => Some("Capa de polígonos"),
        ("lines-to-polygons", "input") => Some("Capa de líneas"),
        ("lines-to-polygons", "tolerance") | ("split-polygons", "tolerance") => Some("Tolerancia"),
        ("split-polygons", "input") => Some("Polígonos"),
        ("split-polygons", "lines") => Some("Líneas con las que dividir"),
        ("vertices", "ends_only") => Some("Solo los extremos"),
        ("remove-holes", "max_area") => Some("Área máxima del hueco (0: todos)"),
        ("smooth", "iterations") => Some("Pasadas"),
        ("solar", "input") => Some("MDT o MDS"),
        ("solar", "product") => Some("Producto"),
        ("solar", "from") => Some("Primer día del periodo (1–365)"),
        ("solar", "to") => Some("Último día del periodo (1–365)"),
        ("solar", "day_step") => Some("Un día calculado de cada (días)"),
        ("solar", "step_min") => Some("Paso del día (minutos)"),
        ("solar", "latitude") => Some("Latitud (°, vacío: la del ráster)"),
        ("solar", "longitude") => Some("Longitud (°, vacío: la del ráster)"),
        ("solar", "linke") => Some("Turbidez de Linke"),
        ("solar", "clear") => Some("Cielo despejado medio (0–1)"),
        ("solar", "albedo") => Some("Albedo del entorno (0–1)"),
        ("solar", "radius") => Some("Alcance de la sombra (m)"),
        ("solar", "directions") => Some("Direcciones del horizonte"),
        ("solar", "z_factor") => Some("Factor Z"),
        ("solar-roofs", "input") => Some("Nube con edificios clasificados"),
        ("solar-roofs", "class") => Some("Clase de edificio"),
        ("solar-roofs", "from") => Some("Primer día del periodo (1–365)"),
        ("solar-roofs", "to") => Some("Último día del periodo (1–365)"),
        ("solar-roofs", "day_step") => Some("Un día calculado de cada (días)"),
        ("solar-roofs", "step_min") => Some("Paso del día (minutos)"),
        ("solar-roofs", "latitude") => Some("Latitud (°, vacío: la de la nube)"),
        ("solar-roofs", "longitude") => Some("Longitud (°, vacío: la de la nube)"),
        ("solar-roofs", "linke") => Some("Turbidez de Linke"),
        ("solar-roofs", "clear") => Some("Cielo despejado medio (0–1)"),
        ("solar-roofs", "albedo") => Some("Albedo del entorno (0–1)"),
        ("solar-roofs", "radius") => Some("Alcance de la sombra (m)"),
        ("solar-roofs", "neighbourhood") => Some("Entorno de la normal (m)"),
        ("solar-roofs", "angle") => Some("Giro máximo de la normal (°)"),
        ("solar-roofs", "distance") => Some("Distancia máxima al plano (m)"),
        ("solar-roofs", "min_points") => Some("Puntos mínimos por plano"),
        ("solar-roofs", "min_area") => Some("Superficie mínima del plano (m²)"),
        ("solar-roofs", "cell") => Some("Celda del modelo de superficie (m)"),
        ("solar-roofs", "min_kwh") => Some("Irradiación mínima útil (kWh/m²)"),
        ("solar-roofs", "efficiency") => Some("Rendimiento del panel (0–1)"),
        ("solar-roofs", "losses") => Some("Pérdidas del sistema (0–1)"),
        ("wind-exposure", "input") => Some("MDT o MDS"),
        ("wind-exposure", "direction") => Some("De dónde sopla (° desde el norte)"),
        ("wind-exposure", "window") => Some("Medio ancho del sector (°)"),
        ("wind-exposure", "radius") => Some("Distancia de búsqueda (m)"),
        ("wind-exposure", "z_factor") => Some("Factor Z"),
        _ => None,
    };
    if let Some(o) = own {
        return Some(o.to_string());
    }
    let t = match id {
        "layer" | "input" => {
            if matches!(tool, "rasterize" | "extract" | "join-table") { "Capa" } else { "Entrada" }
        }
        "inputs" => "Capas",
        "raster" => "Ráster",
        "bands" => "Bandas",
        "bilinear" => "Interpolación bilineal",
        "prefix" => "Prefijo de los campos",
        "table" => if tool == "join-table" { "Tabla o capa" } else { "Tabla" },
        "layer_key" => "Campo clave",
        "table_key" => "Columna clave",
        "origin" => "Campo de origen",
        "field" => if tool == "split" { "Campo de división" } else { "Campo del valor" },
        "mask" => "Polígonos",
        "erase" => "Borrar lo que cubren",
        "to" => "Capa destino",
        "carry" => "Campo a copiar",
        "max" => "Distancia máxima",
        "by" => "Agrupar por",
        "fields" => "Campos",
        "reference" => "Ráster de referencia",
        "cell" => "Tamaño de celda",
        "stat" => "Estadístico",
        "radius" => "Radio (celdas)",
        "circle" => "Ventana circular",
        "sigma" => "Sigma (celdas)",
        "min_valid" => "Mínimo de celdas",
        "bins" => "Intervalos",
        "zones" => "Ráster de zonas",
        "values" => "Ráster de clases",
        "snap" => "Distancia de ajuste",
        "max_gap" => "Hueco máximo (superficie)",
        "overlaps" => "Solapes",
        "tolerance" => "Tolerancia",
        "independent" => "Cada contorno por separado",
        "distance" => "Distancia (izquierda +, derecha −)",
        "miter" => "Límite de la inglete",
        "drop" => "Campos que quitar",
        "rename" => "Renombrar (viejo=nuevo)",
        _ => return None,
    };
    Some(t.to_string())
}

/// Las opciones cuyo valor es uno de una lista corta aunque la orden no lo declare como tal.
fn known_values(tool: &str, id: &str) -> Vec<String> {
    match (tool, id) {
        ("kernel-density", "kernel") => ["quartic", "triweight", "epanechnikov", "triangular", "uniform"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ("focal", "stat") => ["mean", "median", "min", "max", "sum", "range", "std", "majority", "gaussian"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// Las opciones que la ventana no enseña: la salida la decide «Guardar en» (la carpeta de resultados)
/// y los nombres de archivo los pone el programa.
pub(crate) fn hidden(a: &model::ArgSpec) -> bool {
    matches!(a.id.as_str(), "results_dir" | "output" | "dir")
}

/// Los archivos que una orden dice haber escrito (tras `->`) y que el mapa sabe abrir; una carpeta
/// aporta sus rásteres y capas vectoriales.
pub(crate) fn outputs_in(lines: &[String]) -> Vec<PathBuf> {
    let mut open = Vec::new();
    for l in lines {
        if let Some(p) = l.rsplit_once("-> ").map(|(_, p)| PathBuf::from(p.trim())) {
            if p.is_dir() {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&p)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|f| !hipso_core::paths::is_hidden(f) && [Kind::Raster, Kind::Vector].iter().any(|k| k.accepts(f)))
                    .collect();
                files.sort();
                open.extend(files);
            } else if [Kind::Raster, Kind::Vector, Kind::Cloud].iter().any(|k| k.accepts(&p)) {
                open.push(p);
            }
        }
    }
    open
}

enum Msg {
    Line(String),
    Done(Result<(), String>),
}

/// Una herramienta en marcha. Cada una es un proceso aparte (`hipso`), de modo que varias pueden
/// correr a la vez, cada una con su ventana.
struct Running {
    /// El índice de la herramienta en [`TOOLS`].
    tool: usize,
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    lines: Vec<String>,
    started: std::time::Instant,
}

#[derive(Default)]
pub struct CliTool {
    /// Las herramientas cuya ventana está abierta (índices de [`TOOLS`]), por orden de apertura:
    /// abrir una nueva no cierra las demás.
    pub open: Vec<usize>,
    pub(crate) args: Vec<BTreeMap<String, Vec<String>>>,
    /// Las herramientas que se están ejecutando; una misma herramienta no corre dos veces a la vez.
    running: Vec<Running>,
    /// Lo último que dijo cada herramienta (índice de [`TOOLS`]).
    pub(crate) messages: Vec<String>,
    /// La última comprobación de variables y rejilla de cada herramienta de aprendizaje automático.
    previews: BTreeMap<usize, crate::ml_ui::Checked>,
    /// Lo que se rellenó solo en cada ventana (nubes o capa seleccionada): mientras siga igual, no lo
    /// ha tocado nadie y se actualiza cuando cambian las nubes abiertas o la selección.
    auto_inputs: BTreeMap<usize, Vec<String>>,
}

impl CliTool {
    /// Si no hay ninguna herramienta en marcha.
    pub fn running_is_empty(&self) -> bool {
        self.running.is_empty()
    }
}

/// Una opción que no es un archivo, con el aspecto de los ajustes de las demás ventanas: la etiqueta y
/// el control en la misma fila, el control con un ancho a su medida (nunca el de toda la ventana) y la
/// ayuda entera debajo, en gris.
pub(crate) fn cli_option_row(
    ui: &mut egui::Ui,
    t: &Tokens,
    tool: &str,
    a: &model::ArgSpec,
    args: &mut BTreeMap<String, Vec<String>>,
) {
    let name = short_label(tool, &a.id).unwrap_or_else(|| {
        a.long.clone().map_or(a.id.clone(), |l| if a.positional { l } else { format!("--{l}") })
    });
    ui.add_space(4.0);
    let help = |ui: &mut egui::Ui| {
        if !a.help.is_empty() {
            ui.label(egui::RichText::new(&a.help).size(11.0).color(t.weak));
        }
    };
    if a.flag {
        let mut on = args.get(&a.id).is_some_and(|v| v.first().is_some_and(|s| s == "true"));
        if ui.checkbox(&mut on, name).on_hover_text(&a.help).changed() {
            if on {
                args.insert(a.id.clone(), vec!["true".into()]);
            } else {
                args.remove(&a.id);
            }
        }
        help(ui);
        return;
    }
    let hint = a.default.clone().unwrap_or_default();
    let mut values = a.values.clone();
    if values.is_empty() {
        values = known_values(tool, &a.id);
    }
    let mut text = args.get(&a.id).map(|v| v.join("\n")).unwrap_or_default();
    if !values.is_empty() {
        let now = args.get(&a.id).and_then(|v| v.first().cloned()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(&name).on_hover_text(&a.help);
            let shown = if now.is_empty() { format!("(por defecto: {hint})") } else { now.clone() };
            egui::ComboBox::from_id_salt(("cli_arg", tool, &a.id))
                .selected_text(shown)
                .width(190.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_empty(), "(por defecto)").clicked() {
                        args.remove(&a.id);
                    }
                    for v in &values {
                        if ui.selectable_label(*v == now, v).clicked() {
                            args.insert(a.id.clone(), vec![v.clone()]);
                        }
                    }
                });
        });
        help(ui);
        return;
    }
    let numeric = hint.trim().parse::<f64>().is_ok()
        || matches!(a.id.as_str(), "cell" | "radius" | "sigma" | "min_valid" | "bins" | "max");
    let mut changed = false;
    if a.multiple {
        ui.label(&name).on_hover_text(&a.help);
        changed = ui
            .add(egui::TextEdit::multiline(&mut text).desired_rows(3).hint_text("uno por línea").desired_width(330.0))
            .changed();
    } else {
        ui.horizontal(|ui| {
            ui.label(&name).on_hover_text(&a.help);
            changed = ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .hint_text(hint)
                        .desired_width(if numeric { 90.0 } else { 260.0 }),
                )
                .changed();
        });
    }
    if changed {
        if text.trim().is_empty() {
            args.remove(&a.id);
        } else {
            args.insert(a.id.clone(), text.lines().map(str::to_string).collect());
        }
    }
    help(ui);
}

impl App {
    pub fn open_cli_tool(&mut self, k: usize) {
        if self.cli.args.len() < TOOLS.len() {
            self.cli.args.resize(TOOLS.len(), BTreeMap::new());
        }
        if self.cli.messages.len() < TOOLS.len() {
            self.cli.messages.resize(TOOLS.len(), String::new());
        }
        if !self.cli.open.contains(&k) {
            self.cli.open.push(k);
            self.cli.messages[k].clear();
            self.prefill_with_active_layer(k);
        }
    }

    /// Si la capa seleccionada es del tipo que admite la primera opción de archivo que exige la
    /// herramienta, la ventana se abre ya con ella: lo habitual es trabajar sobre la capa que se
    /// tiene delante, y así se ven enseguida sus campos en las listas.
    fn prefill_with_active_layer(&mut self, k: usize) {
        if let Some((id, v)) = self.auto_input(k) {
            self.cli.auto_inputs.insert(k, v.clone());
            self.cli.args[k].insert(id, v);
        }
    }

    /// La primera opción de archivo que exige la herramienta `k` y lo que le toca por defecto: todas
    /// las nubes del mapa si admite una lista de nubes («Aplicar a: todas las nubes abiertas»; sin
    /// ellas la herramienta no dejaba ejecutar) o, si admite un solo archivo, la capa seleccionada.
    fn auto_input(&mut self, k: usize) -> Option<(String, Vec<String>)> {
        let name = TOOLS[k].0;
        let schema = self.tool_schema()?;
        let spec = schema.tool(name)?;
        let a = spec.args.iter().find(|a| a.required && model::wirable(name, a))?;
        let kind = model::arg_kind(name, &a.id);
        let v: Vec<String> = if a.multiple {
            if !matches!(kind, Kind::Cloud) {
                return None;
            }
            self.clouds.iter().filter(|p| kind.accepts(p)).map(|p| p.display().to_string()).collect()
        } else {
            let p = self.sel_layer.and_then(|i| self.refs.get(i)).map(|r| r.source()).filter(|p| kind.accepts(p))?;
            vec![p.display().to_string()]
        };
        (!v.is_empty()).then(|| (a.id.clone(), v))
    }

    /// Una ventana que sigue abierta mientras se cargan nubes o se elige otra capa no debe quedarse
    /// con lo de antes: si su entrada es la que se rellenó sola, se vuelve a rellenar.
    fn refresh_auto_inputs(&mut self, k: usize) {
        let Some(old) = self.cli.auto_inputs.get(&k).cloned() else { return };
        let Some((id, now)) = self.auto_input(k) else { return };
        if now == old || self.cli.args[k].get(&id) != Some(&old) {
            return;
        }
        self.cli.args[k].insert(id, now.clone());
        self.cli.auto_inputs.insert(k, now);
    }

    /// Si la herramienta `k` tiene su ventana abierta (para iluminar su botón).
    pub fn cli_tool_open(&self, k: usize) -> bool {
        self.cli.open.contains(&k)
    }

    /// Las herramientas de la ventana genérica que están ejecutándose: su índice, su título y los
    /// segundos que llevan.
    pub fn cli_running_list(&self) -> Vec<(usize, &'static str, f64)> {
        self.cli
            .running
            .iter()
            .map(|r| (r.tool, model::entry(TOOLS[r.tool].0).map_or(TOOLS[r.tool].0, |e| e.title), r.started.elapsed().as_secs_f64()))
            .collect()
    }

    pub fn cli_stop(&mut self, k: usize) {
        for r in self.cli.running.iter().filter(|r| r.tool == k) {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Lo que han dicho las órdenes en marcha: líneas al registro y, al terminar, los archivos
    /// nombrados tras `->` abiertos en el mapa.
    fn cli_tool_poll(&mut self, ctx: &egui::Context) {
        let mut finished: Vec<(usize, Result<(), String>)> = Vec::new();
        for run in &mut self.cli.running {
            while let Ok(m) = run.rx.try_recv() {
                match m {
                    Msg::Line(l) => {
                        run.lines.push(l.clone());
                        self.log.push(l);
                    }
                    Msg::Done(r) => finished.push((run.tool, r)),
                }
            }
        }
        for (tool, r) in finished {
            let Some(pos) = self.cli.running.iter().position(|x| x.tool == tool) else { continue };
            let lines = self.cli.running.remove(pos).lines;
            let title = model::entry(TOOLS[tool].0).map_or(TOOLS[tool].0, |e| e.title);
            if self.cli.messages.len() <= tool {
                self.cli.messages.resize(TOOLS.len(), String::new());
            }
            match r {
                Ok(()) => {
                    let open = outputs_in(&lines);
                    self.cli.messages[tool] = lines.last().cloned().unwrap_or_else(|| "Terminado.".into());
                    self.log(format!("{title}: terminado."));
                    if !open.is_empty() {
                        self.open_files(ctx, open);
                    }
                }
                Err(e) => {
                    self.cli.messages[tool] = format!("Falló: {e}");
                    self.notice = Some(format!("«{title}» falló: {e}"));
                }
            }
            self.show_log = true;
        }
        if !self.cli.running.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Las capas del mapa que admite una opción de archivos de tipo `kind`, como (nombre, ruta).
    pub(crate) fn map_files(&self, kind: Kind) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = self
            .refs
            .iter()
            .filter(|r| kind.accepts(&r.path))
            .map(|r| (r.name.clone(), r.source()))
            .collect();
        if matches!(kind, Kind::Cloud | Kind::Any) {
            v.extend(self.clouds.iter().map(|p| {
                (p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), p.clone())
            }));
        }
        v
    }

    /// Una opción de archivo con el aspecto del resto de las ventanas: su nombre y su ayuda, el
    /// archivo (o la lista de archivos, si admite varios), «Archivo…» y las capas cargadas.
    #[allow(clippy::too_many_arguments)]
    pub fn cli_file_row(
        &self,
        ui: &mut egui::Ui,
        t: &Tokens,
        tool: &str,
        a: &model::ArgSpec,
        kind: Kind,
        files: &[(String, PathBuf)],
        args: &mut BTreeMap<String, Vec<String>>,
    ) {
        let name = short_label(tool, &a.id).unwrap_or_else(|| {
            a.long.clone().map_or(a.id.clone(), |l| if a.positional { l } else { format!("--{l}") })
        });
        ui.add_space(4.0);
        let none = match kind {
            Kind::Raster => "No hay rásteres cargados",
            Kind::Vector => "No hay capas vectoriales cargadas",
            Kind::Cloud => "No hay nubes cargadas",
            _ => "No hay capas cargadas",
        };
        let joins = tool == "join-table" && a.id == "table";
        let (filter_name, exts): (&str, Vec<&str>) = match kind {
            Kind::Raster => ("Ráster", hipso_core::raster::EXTENSIONS.to_vec()),
            Kind::Vector => ("Capa vectorial", vec!["shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet"]),
            Kind::Cloud => ("Nube de puntos", vec!["las", "laz"]),
            Kind::Table if joins => ("Tabla o capa", vec!["csv", "txt", "tsv", "xlsx", "xls", "shp", "geojson", "json", "gpkg", "kml", "kmz", "gml", "gpx", "fgb", "dxf", "parquet", "geoparquet"]),
            Kind::Table => ("Tabla", vec!["csv", "txt", "tsv", "xlsx", "xls"]),
            _ => ("Archivo", Vec::new()),
        };
        let mut chosen: Vec<PathBuf> = Vec::new();
        let mut clear = false;
        let mut remove: Option<usize> = None;
        let current = args.get(&a.id).cloned().unwrap_or_default();
        if a.multiple {
            crate::pick::files_row(ui, &name, (filter_name, &exts), files, none, &mut |p| chosen.push(p), &mut || clear = true);
            for (k, p) in current.iter().enumerate() {
                if crate::pick::list_item(ui, &hipso_core::paths::stem(Path::new(p)), Path::new(p), |_| {}) {
                    remove = Some(k);
                }
            }
        } else {
            let mut slot = current.first().map(PathBuf::from);
            let before = slot.clone();
            crate::pick::pick(ui, &name, &mut slot, Some(files), (filter_name, &exts), none, crate::pick::NONE_CHOSEN);
            match slot {
                Some(p) if before.as_deref() != Some(p.as_path()) => chosen.push(p),
                None if before.is_some() => clear = true,
                _ => {}
            }
        }
        if !a.help.is_empty() {
            ui.label(egui::RichText::new(&a.help).size(11.0).color(t.weak));
        }
        if clear {
            args.remove(&a.id);
        }
        if let Some(k) = remove {
            let v = args.entry(a.id.clone()).or_default();
            if k < v.len() {
                v.remove(k);
            }
            if v.is_empty() {
                args.remove(&a.id);
            }
        }
        for p in chosen {
            let v = args.entry(a.id.clone()).or_default();
            let text = p.display().to_string();
            if a.multiple {
                if !v.contains(&text) {
                    v.push(text);
                }
            } else {
                *v = vec![text];
            }
        }
    }

    pub fn cli_tool_window(&mut self, ctx: &egui::Context) {
        self.cli_tool_poll(ctx);
        if self.cli.open.is_empty() {
            return;
        }
        if self.tool_schema().is_none() {
            self.cli.open.clear();
            self.notice = Some("No se encuentra el ejecutable «hipso» junto al programa.".into());
            return;
        }
        // una ventana por herramienta abierta: abrir otra no cierra las demás ni detiene lo que corre
        for k in self.cli.open.clone() {
            self.refresh_auto_inputs(k);
            if !self.cli_tool_one(ctx, k) {
                self.cli.open.retain(|x| *x != k);
            }
        }
    }

    /// La ventana de la herramienta `k`; devuelve `false` cuando se cierra.
    fn cli_tool_one(&mut self, ctx: &egui::Context, k: usize) -> bool {
        let Some(schema) = self.tool_schema() else { return false };
        let name = TOOLS[k].0;
        let Some(spec) = schema.tool(name) else { return true };
        let title = model::entry(name).map_or(name, |e| e.title);
        let t = self.tokens();
        let mut open = true;
        let running = self.cli.running.iter().any(|r| r.tool == k);
        let progress = self.cli.running.iter().find(|r| r.tool == k).map(|r| {
            let last = r.lines.last().map(|l| format!(" · {l}")).unwrap_or_default();
            format!("Ejecutando… {:.0} s{last}", r.started.elapsed().as_secs_f64())
        });
        let mut run = false;
        let mut stop = false;
        let mut args = std::mem::take(&mut self.cli.args[k]);
        let missing: Vec<String> = spec
            .args
            .iter()
            .filter(|a| a.required && !a.flag && a.default.is_none() && !hidden(a))
            .filter(|a| args.get(&a.id).is_none_or(|v| v.iter().all(|s| s.trim().is_empty())))
            .map(|a| short_label(name, &a.id).unwrap_or_else(|| a.long.clone().map_or(a.id.clone(), |l| format!("--{l}"))))
            .collect();
        let visible: Vec<&model::ArgSpec> = spec
            .args
            .iter()
            .filter(|a| !hidden(a) && !(name == "ml-cluster" && a.id == "model") && spec.shown(a, &args))
            .collect();
        let accent = t.accent;
        let mut busy_stop = false;
        let mut out_dir = std::mem::take(&mut self.tools.out_dir);
        let mut preview = self.cli.previews.remove(&k);
        crate::procwin::window(ctx, title)
            .id(egui::Id::new(("cli_tool", name)))
            .open(&mut open)
            .show(ctx, |ui| {
                crate::procwin::batch_tool(name);
                crate::procwin::begin(ui, t.weak, help_for(name));
                if crate::procwin::grouped(ui, accent) {
                    return;
                }
                if let Some(p) = crate::procwin::take_selected_layer()
                    && let Some(lead) = crate::batch_ui::lead_of(spec, std::slice::from_ref(&p))
                {
                    args.insert(lead.id.clone(), vec![p.display().to_string()]);
                }
                if !missing.is_empty() {
                    crate::procwin::note(format!("Falta: {}", missing.join(", ")));
                }
                let row = |ui: &mut egui::Ui, a: &model::ArgSpec, args: &mut BTreeMap<String, Vec<String>>| {
                    if let Some(fs) = model::field_source(name, &a.id) {
                        let title = short_label(name, &a.id).unwrap_or_else(|| a.long.clone().map_or(a.id.clone(), |l| format!("--{l}")));
                        let source_label = short_label(name, fs.source).unwrap_or_else(|| fs.source.to_string()).to_lowercase();
                        let source = args.get(fs.source).and_then(|v| v.first()).cloned();
                        ui.add_space(4.0);
                        if crate::fieldpick::row(ui, &t, name, a, &title, fs, &source_label, source.as_deref(), args) {
                            return;
                        }
                    }
                    if model::wirable(name, a) || (a.path && a.id != "output") {
                        let kind = model::arg_kind(name, &a.id);
                        let mut files = self.map_files(kind);
                        if name == "join-table" && a.id == "table" {
                            files.extend(self.map_files(Kind::Vector));
                        }
                        self.cli_file_row(ui, &t, name, a, kind, &files, args);
                    } else {
                        cli_option_row(ui, &t, name, a, args);
                    }
                };
                let (later, now): (Vec<&model::ArgSpec>, Vec<&model::ArgSpec>) =
                    visible.iter().copied().partition(|a| crate::ml_ui::advanced(name, &a.id) || tls_advanced(name, &a.id));
                for a in now {
                    row(ui, a, &mut args);
                }
                if crate::ml_ui::has_variables(name) {
                    crate::ml_ui::section(ui, &t, name, &args, &mut preview);
                }
                if !later.is_empty() {
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new("Ajustes avanzados").id_salt(("cli_adv", name)).default_open(false).show(ui, |ui| {
                        for a in later {
                            row(ui, a, &mut args);
                        }
                    });
                }
                ui.add_space(6.0);
                if let Some(p) = &progress {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new(p).size(11.5).color(theme::brand_text(&t)));
                    });
                } else if let Some(m) = self.cli.messages.get(k).filter(|m| !m.is_empty()) {
                    ui.label(egui::RichText::new(m).size(11.5).color(theme::brand_text(&t)));
                }
                let why = format!("Falta: {}", missing.join(", "));
                if crate::procwin::footer(ui, &mut out_dir, accent, "Ejecutar", missing.is_empty(), running, &why, &mut busy_stop) {
                    run = true;
                }
            });
        self.tools.out_dir = out_dir;
        if let Some(p) = preview {
            self.cli.previews.insert(k, p);
        }
        stop |= busy_stop;
        if let Some(p) = crate::procwin::take_batch(name) {
            self.open_requested_batch(p, args.clone());
        }
        self.cli.args[k] = args;
        if stop {
            self.cli_stop(k);
        }
        if run {
            self.cli_tool_run(ctx, k);
        }
        open
    }

    pub(crate) fn cli_tool_run(&mut self, ctx: &egui::Context, k: usize) {
        let Some(schema) = self.tool_schema() else { return };
        let Some(exe) = crate::flow_ui::hipso_exe() else {
            self.notice = Some("No se encuentra el ejecutable «hipso» junto al programa.".into());
            return;
        };
        let Some(spec) = schema.tool(TOOLS[k].0) else { return };
        let dir = self.tools.out_dir.trim().to_string();
        if dir.is_empty() {
            self.cli.args[k].remove("results_dir");
        } else {
            self.cli.args[k].insert("results_dir".into(), vec![dir]);
        }
        let argv = model::tool_argv(spec, &self.cli.args[k]);
        self.log(format!("» hipso {}", argv.join(" ")));
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let c2 = c.clone();
            let r = model::spawn(&exe, &argv, &flag, &mut |l| {
                let _ = tx2.send(Msg::Line(l.to_string()));
                c2.request_repaint();
            });
            let _ = tx.send(Msg::Done(r.map_err(|e| e.to_string())));
            c.request_repaint();
        });
        self.cli.running.push(Running { tool: k, rx, cancel, lines: Vec::new(), started: std::time::Instant::now() });
        if self.cli.messages.len() <= k {
            self.cli.messages.resize(TOOLS.len(), String::new());
        }
        self.cli.messages[k] = "Ejecutando…".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(tool: usize) -> (Running, std::sync::mpsc::Sender<Msg>, Arc<AtomicBool>) {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        (Running { tool, rx, cancel: cancel.clone(), lines: Vec::new(), started: std::time::Instant::now() }, tx, cancel)
    }

    #[test]
    fn several_tool_windows_stay_open_and_several_tools_run_at_once() {
        let mut app = App::default();
        let ctx = egui::Context::default();
        app.open_cli_tool(0);
        app.open_cli_tool(5);
        app.open_cli_tool(0);
        assert_eq!(app.cli.open, vec![0, 5], "abrir otra ventana no cierra las demás ni se repite");
        assert!(app.cli_tool_open(0) && app.cli_tool_open(5) && !app.cli_tool_open(1));
        let (r0, tx0, c0) = running(0);
        let (r5, tx5, c5) = running(5);
        app.cli.running.push(r0);
        app.cli.running.push(r5);
        let list = app.cli_running_list();
        assert_eq!(list.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 5]);
        app.cli_stop(0);
        assert!(c0.load(Ordering::Relaxed) && !c5.load(Ordering::Relaxed));
        tx0.send(Msg::Line("avanza".into())).unwrap();
        tx5.send(Msg::Line("hecho".into())).unwrap();
        tx5.send(Msg::Done(Ok(()))).unwrap();
        app.cli_tool_poll(&ctx);
        assert_eq!(app.cli.running.len(), 1);
        assert_eq!(app.cli.running[0].tool, 0);
        assert_eq!(app.cli.running[0].lines, vec!["avanza".to_string()]);
        assert_eq!(app.cli.messages[5], "hecho");
        assert!(app.log.iter().any(|l| l == "avanza") && app.log.iter().any(|l| l.contains("terminado")));
        let (r1, tx1, _) = running(1);
        app.cli.running.push(r1);
        tx1.send(Msg::Done(Err("sin memoria".into()))).unwrap();
        app.cli_tool_poll(&ctx);
        assert!(app.cli.messages[1].starts_with("Falló"));
        assert!(app.notice.as_deref().is_some_and(|n| n.contains("sin memoria")));
        assert_eq!(app.cli.running.len(), 1);
    }
    #[test]
    fn open_window_follows_clouds_until_the_user_edits_the_list() {
        let mut app = App::default();
        let Some(k) = TOOLS.iter().position(|t| t.0 == "tls-classify") else { return };
        if app.tool_schema().is_none() {
            return;
        }
        app.clouds = vec![PathBuf::from("/x/a.laz")];
        app.open_cli_tool(k);
        assert_eq!(app.cli.args[k]["inputs"], vec!["/x/a.laz".to_string()]);
        app.clouds = vec![PathBuf::from("/x/b.laz"), PathBuf::from("/x/c.laz")];
        app.refresh_auto_inputs(k);
        assert_eq!(app.cli.args[k]["inputs"], vec!["/x/b.laz".to_string(), "/x/c.laz".to_string()]);
        app.cli.args[k].insert("inputs".into(), vec!["/y/mano.laz".into()]);
        app.clouds = vec![PathBuf::from("/x/d.laz")];
        app.refresh_auto_inputs(k);
        assert_eq!(app.cli.args[k]["inputs"], vec!["/y/mano.laz".to_string()]);
    }

}
