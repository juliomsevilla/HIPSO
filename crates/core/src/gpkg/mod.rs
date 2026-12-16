//! GeoPackage (OGC 12-128r19, elementos vectoriales) sobre SQLite incluido en el programa.
//!
//! Tres reglas gobiernan la escritura:
//! - **No se toca lo ajeno.** Guardar una capa modifica solo las filas que han cambiado de su
//!   tabla; las demás tablas, los estilos, las teselas, las extensiones y los metadatos quedan como
//!   estaban.
//! - **Todo o nada.** Cada operación es una transacción: un corte deja el archivo como antes. Un
//!   archivo nuevo se escribe aparte y se renombra cuando está completo.
//! - **Fidelidad.** Una fila sin cambios no se reescribe, de modo que conserva sus alturas (Z), sus
//!   medidas (M), su tipo de geometría y sus valores nulos.
//!
//! - [`read`]: las capas y sus elementos.
//! - [`write`]: archivos y tablas nuevos, renombrado y borrado de tablas.
//! - [`edit`]: guardado de una capa editada sobre su tabla.

mod db;
pub(crate) mod edit;
pub(crate) mod geom;
mod read;
mod rtree;
mod style;
mod write;

#[cfg(test)]
mod tests;

pub use edit::{SaveReport, fids, save_layer};
pub(crate) use read::read_layer;
pub use style::{set_style, style};
pub(crate) use read::drawing;
pub use read::{LayerInfo, epsg_hint, epsg_of_table, layers, primary_key, drawing_where, read_vector, read_vector_where, table_names};
pub use write::{Put, Stream, Table, drop_table, new_fids, put_table, rename_table, safe_name, target, write};
