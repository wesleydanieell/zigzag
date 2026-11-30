//! Android Storage Access Framework. The editor keeps using ordinary
//! private paths; this adapter grants, imports and publishes content URIs.
use android_activity::AndroidApp;
use anyhow::{Context, Result, bail};
use jni::{
    Env, JValue, JavaVM, jni_sig, jni_str,
    objects::{JObject, JString},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

thread_local! {
    static ACTIVITY: RefCell<Option<AndroidApp>> = const { RefCell::new(None) };
}

pub fn attach(app: AndroidApp) {
    ACTIVITY.with(|a| *a.borrow_mut() = Some(app));
}

fn call<T>(f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>) -> Result<T> {
    ACTIVITY.with(|a| {
        let a = a.borrow();
        let app = a.as_ref().context("Android activity not attached")?;
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let raw = app.activity_as_ptr() as jni::sys::jobject;
        Ok(vm.attach_current_thread(|env| {
            // Borrow AndroidApp's global reference without taking ownership.
            let obj = unsafe { env.as_cast_raw::<JObject>(&raw)? };
            f(env, &obj)
        })?)
    })
}

pub fn begin(save: bool, directory: bool, name: &str, extensions: &[String]) -> Result<()> {
    call(|env, activity| {
        let name = env.new_string(name)?;
        let exts = env.new_string(extensions.join(","))?;
        env.call_method(
            activity,
            jni_str!("beginFilePicker"),
            jni_sig!((boolean, boolean, java.lang.String, java.lang.String) -> void),
            &[
                JValue::Bool(save),
                JValue::Bool(directory),
                JValue::Object(&name),
                JValue::Object(&exts),
            ],
        )?;
        Ok(())
    })
}

/// None = still waiting, Some(None) = canceled.
pub fn poll() -> Result<Option<Option<PathBuf>>> {
    let result = call(|env, activity| {
        let obj = env
            .call_method(
                activity,
                jni_str!("takeFilePickerResult"),
                jni_sig!(() -> java.lang.String),
                &[],
            )?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        Ok(Some(env.cast_local::<JString>(obj)?.try_to_string(env)?))
    })?;
    let Some(result) = result else {
        return Ok(None);
    };
    let v: serde_json::Value = serde_json::from_str(&result)?;
    if let Some(e) = v["error"].as_str() {
        bail!("{e}");
    }
    Ok(Some(v["path"].as_str().map(PathBuf::from)))
}

pub fn managed(path: &Path) -> bool {
    crate::platform::ANDROID_DATA
        .get()
        .is_some_and(|root| path.starts_with(root.join("documents")))
}

fn publish(target: &Path, source: &Path) -> Result<()> {
    let error = call(|env, activity| {
        let target = env.new_string(target.to_string_lossy())?;
        let source = env.new_string(source.to_string_lossy())?;
        let obj = env
            .call_method(
                activity,
                jni_str!("publishDocument"),
                jni_sig!((java.lang.String, java.lang.String) -> java.lang.String),
                &[JValue::Object(&target), JValue::Object(&source)],
            )?
            .l()?;
        env.cast_local::<JString>(obj)?.try_to_string(env)
    })?;
    if !error.is_empty() {
        bail!("{error}");
    }
    Ok(())
}

/// Publish the completed output before replacing the private snapshot.
/// A denied write must not mark an edited document as saved.
pub fn write(target: &Path, encode: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    crate::file_dialog::staged_write(target, encode, publish)
}

/// Paired export stages both files before creating either provider document.
pub fn write_pair(target: &Path, encode: impl FnOnce(&Path) -> Result<()>) -> Result<String> {
    let companion = target.with_extension("inf");
    let result = (|| {
        encode(target)?;
        let answer = call(|env, activity| {
            let target = env.new_string(target.to_string_lossy())?;
            let companion = env.new_string(companion.to_string_lossy())?;
            let obj = env
                .call_method(
                    activity,
                    jni_str!("publishPair"),
                    jni_sig!((java.lang.String, java.lang.String) -> java.lang.String),
                    &[JValue::Object(&target), JValue::Object(&companion)],
                )?
                .l()?;
            env.cast_local::<JString>(obj)?.try_to_string(env)
        })?;
        let v: serde_json::Value = serde_json::from_str(&answer)?;
        if let Some(e) = v["error"].as_str() {
            bail!("{e}");
        }
        Ok(v["name"]
            .as_str()
            .context("No exported filename")?
            .to_string())
    })();
    let _ = std::fs::remove_file(target);
    let _ = std::fs::remove_file(companion);
    if let Some(parent) = target.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    result
}
