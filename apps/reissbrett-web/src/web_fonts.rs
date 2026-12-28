//! Fonts the page downloads and the user uploads (RSB-114): the browser's side of
//! `reissbrett_engine::fonts::web`. The engine decides everything (consent, what to fetch, the
//! checks against the font index, uploads, what is kept); this file only reaches the network and
//! the browser's storage, behind the engine's two traits:
//!
//! - [`Fetch`] gets a font file with `fetch`: cross-origin (jsDelivr, GitHub), no cookies, no
//!   referrer, nothing sent but the address. It only runs after the user allowed downloading.
//! - [`Idb`] keeps the fonts in IndexedDB (database `reissbrett-fonts`, store `fonts`, one record
//!   per file, keyed as the engine names it) and the one setting, whether downloading is allowed,
//!   in `localStorage`. Both belong to this browser and this site, not to an account. After the first
//!   font is kept the site asks to keep its storage for good (`navigator.storage.persist`).
//!
//! The browser APIs are called by name through `js_sys` (as `local_fonts.rs` does), so this builds
//! without web-sys' IndexedDB bindings or any unstable ones. [`frame`] runs once per frame: it
//! restores what was kept at the first one, and does what the engine queued.

use std::cell::Cell;

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use reissbrett_engine::fonts::web::{FetchError, FontSource, FontStorage, Kind, SavedFont, StorageError, global};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// The IndexedDB database, and its one object store of font files.
const DB_NAME: &str = "reissbrett-fonts";
const STORE: &str = "fonts";
/// `localStorage`'s key for the choice to allow downloading fonts (`1`).
const CONSENT_KEY: &str = "reissbrett.fonts.download-allowed";

thread_local! {
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

/// Once per frame: the first one reads back what the browser kept; every one does what the engine
/// queued (downloads, writes, deletes), in the background.
pub fn frame(ctx: &egui::Context) {
    if !STARTED.with(|s| s.replace(true)) {
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let families = global().restore(&Idb).await;
            if !families.is_empty() {
                log::info!("fonts kept in this browser: {}", families.join(", "));
            }
            ctx.request_repaint();
        });
    }
    if global().has_pending() {
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            global().pump(&Fetch, &Idb).await;
            ctx.request_repaint();
        });
    }
}

// --- JavaScript by name ---

/// `obj.name(...args)`.
fn call(obj: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = Reflect::get(obj, &name.into())?.dyn_into()?;
    let list = Array::new();
    for arg in args {
        list.push(arg);
    }
    function.apply(obj, &list)
}

/// `obj.name`, or `undefined`.
fn field(obj: &JsValue, name: &str) -> JsValue {
    Reflect::get(obj, &name.into()).unwrap_or(JsValue::UNDEFINED)
}

fn set(obj: &JsValue, name: &str, value: &JsValue) {
    let _ = Reflect::set(obj, &name.into(), value);
}

/// What an exception says, for a message.
fn describe(error: &JsValue) -> String {
    let message = field(error, "message").as_string().filter(|m| !m.is_empty());
    message.or_else(|| error.as_string()).or_else(|| field(error, "name").as_string()).unwrap_or_else(|| "unknown error".into())
}

/// The error of a failed request or transaction (a `DOMException`), when it has one.
fn failure(source: &JsValue) -> JsValue {
    let error = field(source, "error");
    if error.is_null() || error.is_undefined() { JsValue::from_str("the request failed") } else { error }
}

/// Browsers name a full quota `QuotaExceededError`.
fn storage_error(error: JsValue) -> StorageError {
    if field(&error, "name").as_string().as_deref() == Some("QuotaExceededError") {
        StorageError::Full
    } else {
        StorageError::Unavailable(describe(&error))
    }
}

/// A promise that settles with an `IDBRequest`'s result, or its error.
fn request_promise(request: JsValue) -> Promise {
    Promise::new(&mut move |resolve: Function, reject: Function| {
        let done = request.clone();
        let on_success = Closure::once_into_js(move || {
            let _ = resolve.call1(&JsValue::UNDEFINED, &field(&done, "result"));
        });
        let failed = request.clone();
        let on_error = Closure::once_into_js(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &failure(&failed));
        });
        set(&request, "onsuccess", &on_success);
        set(&request, "onerror", &on_error);
    })
}

/// A promise that settles when an `IDBTransaction` is stored for good (`complete`), or fails with the
/// transaction's own error (`abort`: where a full quota shows).
fn transaction_promise(tx: JsValue) -> Promise {
    Promise::new(&mut move |resolve: Function, reject: Function| {
        let on_complete = Closure::once_into_js(move || {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        });
        let failed = tx.clone();
        let on_abort = Closure::once_into_js(move || {
            let _ = reject.call1(&JsValue::UNDEFINED, &failure(&failed));
        });
        set(&tx, "oncomplete", &on_complete);
        set(&tx, "onabort", &on_abort);
    })
}

// --- the network ---

/// Fetches font files from the hosts the font index names.
pub struct Fetch;

impl FontSource for Fetch {
    async fn fetch(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError> {
        let network = |e: JsValue| FetchError::Network(describe(&e));
        let window: JsValue = web_sys::window().ok_or_else(|| FetchError::Network("no window".into()))?.into();
        // Only the address leaves: no cookies, no referrer.
        let init = Object::new();
        let init: JsValue = init.into();
        set(&init, "mode", &"cors".into());
        set(&init, "credentials", &"omit".into());
        set(&init, "referrerPolicy", &"no-referrer".into());
        let promise: Promise = call(&window, "fetch", &[url.into(), init]).map_err(network)?.dyn_into().map_err(network)?;
        let response = JsFuture::from(promise).await.map_err(network)?;
        if field(&response, "ok").as_bool() != Some(true) {
            let status = field(&response, "status").as_f64().unwrap_or(0.0);
            return Err(FetchError::Status(status as u16));
        }
        // Refused before it is read when the host says it is larger than the index does.
        let said = call(&field(&response, "headers"), "get", &["content-length".into()])
            .ok()
            .and_then(|v| v.as_string())
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        if said > max as f64 {
            return Err(FetchError::TooLarge);
        }
        let body: Promise = call(&response, "arrayBuffer", &[]).map_err(network)?.dyn_into().map_err(network)?;
        let buffer = JsFuture::from(body).await.map_err(network)?;
        let bytes = Uint8Array::new(&buffer);
        if f64::from(bytes.length()) > max as f64 {
            return Err(FetchError::TooLarge);
        }
        Ok(bytes.to_vec())
    }
}

// --- the browser's storage ---

/// IndexedDB for the font files, `localStorage` for the one setting.
pub struct Idb;

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

/// Opens the database, creating its object store the first time.
async fn open_db() -> Result<JsValue, StorageError> {
    let window: JsValue = web_sys::window().ok_or_else(|| StorageError::Unavailable("no window".into()))?.into();
    let factory = field(&window, "indexedDB");
    if factory.is_null() || factory.is_undefined() {
        return Err(StorageError::Unavailable("this browser has no IndexedDB".into()));
    }
    let request = call(&factory, "open", &[DB_NAME.into(), JsValue::from_f64(1.0)]).map_err(storage_error)?;
    let upgrading = request.clone();
    let on_upgrade = Closure::once_into_js(move || {
        let _ = call(&field(&upgrading, "result"), "createObjectStore", &[STORE.into()]);
    });
    set(&request, "onupgradeneeded", &on_upgrade);
    JsFuture::from(request_promise(request)).await.map_err(storage_error)
}

/// A transaction on the font store: (the transaction, the store).
fn transaction(db: &JsValue, mode: &str) -> Result<(JsValue, JsValue), StorageError> {
    let tx = call(db, "transaction", &[STORE.into(), mode.into()]).map_err(storage_error)?;
    let store = call(&tx, "objectStore", &[STORE.into()]).map_err(storage_error)?;
    Ok((tx, store))
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Downloaded => "download",
        Kind::Uploaded => "upload",
    }
}

/// A stored record as a font; `None` for one that is not one of ours.
fn saved_font(row: &JsValue) -> Option<SavedFont> {
    let key = field(row, "key").as_string()?;
    let file = field(row, "file").as_string()?;
    let kind = if field(row, "kind").as_string().as_deref() == Some("download") { Kind::Downloaded } else { Kind::Uploaded };
    let bytes = field(row, "bytes");
    if bytes.is_undefined() || bytes.is_null() {
        return None;
    }
    Some(SavedFont { key, kind, file, bytes: Uint8Array::new(&bytes).to_vec() })
}

async fn read_all(db: &JsValue) -> Result<Vec<SavedFont>, StorageError> {
    let (_, store) = transaction(db, "readonly")?;
    let request = call(&store, "getAll", &[]).map_err(storage_error)?;
    let rows = JsFuture::from(request_promise(request)).await.map_err(storage_error)?;
    Ok(Array::from(&rows).iter().filter_map(|row| saved_font(&row)).collect())
}

async fn write(db: &JsValue, font: &SavedFont) -> Result<(), StorageError> {
    let (tx, store) = transaction(db, "readwrite")?;
    let row: JsValue = Object::new().into();
    set(&row, "key", &font.key.as_str().into());
    set(&row, "kind", &kind_name(font.kind).into());
    set(&row, "file", &font.file.as_str().into());
    set(&row, "bytes", &Uint8Array::from(font.bytes.as_slice()).into());
    call(&store, "put", &[row, font.key.as_str().into()]).map_err(storage_error)?;
    // Stored when the transaction completes; a full quota aborts it.
    JsFuture::from(transaction_promise(tx)).await.map(|_| ()).map_err(storage_error)
}

async fn remove(db: &JsValue, key: &str) -> Result<(), StorageError> {
    let (tx, store) = transaction(db, "readwrite")?;
    call(&store, "delete", &[key.into()]).map_err(storage_error)?;
    JsFuture::from(transaction_promise(tx)).await.map(|_| ()).map_err(storage_error)
}

impl FontStorage for Idb {
    async fn load_all(&self) -> Result<Vec<SavedFont>, StorageError> {
        let db = open_db().await?;
        let rows = read_all(&db).await;
        let _ = call(&db, "close", &[]);
        rows
    }

    async fn save(&self, font: &SavedFont) -> Result<(), StorageError> {
        let db = open_db().await?;
        let result = write(&db, font).await;
        let _ = call(&db, "close", &[]);
        result
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        let db = open_db().await?;
        let result = remove(&db, key).await;
        let _ = call(&db, "close", &[]);
        result
    }

    async fn persist(&self) -> bool {
        // `navigator.storage.persist()`: kept until the person clears the site's data. A browser
        // without it promises nothing.
        let Some(window) = web_sys::window() else { return false };
        let manager = field(&field(&window, "navigator"), "storage");
        let Ok(promise) = call(&manager, "persist", &[]).and_then(JsCast::dyn_into::<Promise>) else { return false };
        JsFuture::from(promise).await.ok().and_then(|granted| granted.as_bool()) == Some(true)
    }

    async fn consent(&self) -> bool {
        local_storage().and_then(|s| s.get_item(CONSENT_KEY).ok().flatten()).as_deref() == Some("1")
    }

    async fn set_consent(&self, allowed: bool) -> Result<(), StorageError> {
        let storage = local_storage().ok_or_else(|| StorageError::Unavailable("this browser keeps no local storage".into()))?;
        let done = if allowed { storage.set_item(CONSENT_KEY, "1") } else { storage.remove_item(CONSENT_KEY) };
        done.map_err(|e| StorageError::Unavailable(describe(&e)))
    }
}
