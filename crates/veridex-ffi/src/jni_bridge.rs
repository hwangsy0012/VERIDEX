//! Panic-safe Android JNI bridge exposing `VeridexMobileEngine` to Kotlin (`com.veridex.app.bridge.VeridexNative`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

use crate::engine::{err_json, VeridexMobileEngine};

static ENGINE: OnceLock<Mutex<Option<VeridexMobileEngine>>> = OnceLock::new();

fn engine_slot() -> &'static Mutex<Option<VeridexMobileEngine>> {
    ENGINE.get_or_init(|| Mutex::new(None))
}

fn to_jstring(env: &JNIEnv, text: &str) -> jstring {
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn read_string(env: &mut JNIEnv, js: &JString) -> Result<String, String> {
    env.get_string(js)
        .map(Into::into)
        .map_err(|e| format!("JNI string error: {e}"))
}

#[no_mangle]
pub extern "system" fn Java_com_veridex_app_bridge_VeridexNative_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path = read_string(&mut env, &data_dir)?;
        let engine = VeridexMobileEngine::new(path)?;
        let mut guard = engine_slot()
            .lock()
            .map_err(|_| "engine lock poisoned".to_string())?;
        *guard = Some(engine);
        Ok::<_, String>(r#"{"ok":true,"data":{"initialized":true}}"#.to_string())
    }));

    let out = match result {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => err_json("INIT_ERROR", e, None),
        Err(_) => err_json("PANIC", "Rust engine panicked during init", None),
    };
    to_jstring(&env, &out)
}

#[no_mangle]
pub extern "system" fn Java_com_veridex_app_bridge_VeridexNative_nativeCall(
    mut env: JNIEnv,
    _class: JClass,
    action: JString,
    payload_json: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let action_str = read_string(&mut env, &action)?;
        let payload_str = read_string(&mut env, &payload_json)?;
        let guard = engine_slot()
            .lock()
            .map_err(|_| "engine lock poisoned".to_string())?;
        let Some(engine) = guard.as_ref() else {
            return Ok::<_, String>(err_json(
                "NOT_INITIALIZED",
                "VERIDEX engine is not initialized",
                None,
            ));
        };
        Ok(engine.dispatch(&action_str, &payload_str))
    }));

    let out = match result {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => err_json("JNI_ERROR", e, None),
        Err(_) => err_json("PANIC", "Rust engine panicked during call", None),
    };
    to_jstring(&env, &out)
}

#[no_mangle]
pub extern "system" fn Java_com_veridex_app_bridge_VeridexNative_nativeReadAsset<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    card_id: JString<'local>,
    filename: JString<'local>,
) -> JByteArray<'local> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let cid = read_string(&mut env, &card_id)?;
        let fname = read_string(&mut env, &filename)?;
        let guard = engine_slot()
            .lock()
            .map_err(|_| "engine lock poisoned".to_string())?;
        let Some(engine) = guard.as_ref() else {
            return Ok::<_, String>(None);
        };
        engine.read_asset_bytes(&cid, &fname)
    }));

    if let Ok(Ok(Some(bytes))) = result {
        if let Ok(arr) = env.byte_array_from_slice(&bytes) {
            return arr;
        }
    }
    JByteArray::default()
}

#[no_mangle]
pub extern "system" fn Java_com_veridex_app_bridge_VeridexNative_nativeSaveAsset(
    mut env: JNIEnv,
    _class: JClass,
    card_id: JString,
    filename: JString,
    bytes: JByteArray,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let cid = read_string(&mut env, &card_id)?;
        let fname = read_string(&mut env, &filename)?;
        let raw = env
            .convert_byte_array(bytes)
            .map_err(|e| format!("JNI byte array error: {e}"))?;
        let guard = engine_slot()
            .lock()
            .map_err(|_| "engine lock poisoned".to_string())?;
        let Some(engine) = guard.as_ref() else {
            return Ok::<_, String>(err_json(
                "NOT_INITIALIZED",
                "VERIDEX engine is not initialized",
                None,
            ));
        };
        match engine.save_asset_bytes(&cid, &fname, &raw) {
            Ok(hash) => Ok(format!(r#"{{"ok":true,"data":{{"sha256":"{hash}"}}}}"#)),
            Err(e) => Ok(err_json("ASSET_ERROR", e, None)),
        }
    }));

    let out = match result {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => err_json("JNI_ERROR", e, None),
        Err(_) => err_json("PANIC", "Rust engine panicked during saveAsset", None),
    };
    to_jstring(&env, &out)
}
