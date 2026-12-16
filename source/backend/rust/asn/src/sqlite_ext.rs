//! Registro de la extensión sqlite-vec en SQLite. Es el único módulo del crate con `unsafe`.
//!
//! `sqlite3_auto_extension` es la forma documentada de cargar una extensión enlazada
//! estáticamente: no hay que habilitar la carga de bibliotecas dinámicas ni abrir un `.so`.
#![allow(unsafe_code)]

use std::os::raw::{c_char, c_int};
use std::sync::Once;

use rusqlite::Connection;
use rusqlite::ffi::{sqlite3, sqlite3_api_routines, sqlite3_auto_extension};

type ExtensionInit = unsafe extern "C" fn(*mut sqlite3, *mut *mut c_char, *const sqlite3_api_routines) -> c_int;

static REGISTER: Once = Once::new();

/// Hace que toda conexión abierta a partir de ahora lleve sqlite-vec. Es idempotente.
pub fn register_vec() {
    REGISTER.call_once(|| {
        // SAFETY: `sqlite3_vec_init` es el punto de entrada de la extensión y tiene la firma
        // `ExtensionInit` aunque el crate la declare como `fn()`; así es como lo documenta
        // sqlite-vec. Se registra una sola vez (`Once`) y la función vive todo el proceso.
        unsafe {
            let init = std::mem::transmute::<*const (), ExtensionInit>(sqlite_vec::sqlite3_vec_init as *const ());
            sqlite3_auto_extension(Some(init));
        }
    });
}

/// Versión de sqlite-vec de la conexión, o `None` si la extensión no está activa en ella.
pub fn vec_version(connection: &Connection) -> Option<String> {
    connection.query_row("SELECT vec_version()", [], |row| row.get(0)).ok()
}
