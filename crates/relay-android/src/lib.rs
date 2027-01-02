//! Calls into Android. Everything else in Relay is free of `unsafe`.
#![cfg(target_os = "android")]

use jni::{
    JNIEnv, JavaVM,
    errors::Error,
    objects::{JByteArray, JObject, JString, JValue},
};
use std::path::PathBuf;

const ALIAS: &str = "relay-state";
const IV: usize = 12;

fn with<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T, Error>) -> Result<T, String> {
    let c = ndk_context::android_context();
    // SAFETY: the window library sets both handles before it calls `main`, and they stay valid
    // for as long as the process lives. `JObject` does not free what it points to.
    let (vm, activity) = unsafe { (JavaVM::from_raw(c.vm().cast()), JObject::from_raw(c.context().cast())) };
    let vm = vm.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    f(&mut env, &activity).map_err(|e| {
        // A pending exception would stop the next call, whatever that is.
        let _ = env.exception_clear();
        e.to_string()
    })
}
fn text(env: &mut JNIEnv, o: JObject) -> Result<String, Error> { Ok(env.get_string(&JString::from(o))?.into()) }

/// A folder of this app that Android leaves out of backups: its key would not come along anyway.
pub fn files_dir() -> Result<PathBuf, String> {
    with(|env, app| {
        let dir = env.call_method(app, "getNoBackupFilesDir", "()Ljava/io/File;", &[])?.l()?;
        let path = env.call_method(dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?.l()?;
        text(env, path).map(PathBuf::from)
    })
}
/// The language of the phone, for example `de-DE`.
pub fn language() -> Result<String, String> {
    with(|env, _| {
        let l = env.call_static_method("java/util/Locale", "getDefault", "()Ljava/util/Locale;", &[])?.l()?;
        let tag = env.call_method(l, "toLanguageTag", "()Ljava/lang/String;", &[])?.l()?;
        text(env, tag)
    })
}
/// Whether the phone is set to dark. A web page in an app cannot see that: it is told the look of the app.
pub fn dark() -> bool {
    const NIGHT_MASK: i32 = 0x30;
    const NIGHT_YES: i32 = 0x20;
    with(|env, app| {
        let r = env.call_method(app, "getResources", "()Landroid/content/res/Resources;", &[])?.l()?;
        let c = env.call_method(r, "getConfiguration", "()Landroid/content/res/Configuration;", &[])?.l()?;
        env.get_field(c, "uiMode", "I")?.i()
    })
    .is_ok_and(|mode| mode & NIGHT_MASK == NIGHT_YES)
}
/// Makes the clock and the other signs at the edges of the screen readable: dark on our light
/// background or the other way round. Android 15 and newer draw our page there anyway.
/// Has to run on the main thread, with what that thread gives us.
pub fn bars(env: &mut JNIEnv, activity: &JObject, dark: bool) {
    const DARK_SIGNS: i32 = 0x2000 | 0x10; // at the top and at the bottom
    let mut set = || -> Result<(), Error> {
        let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
        let mist = JValue::Int(if dark { 0xff0b_121e_u32 } else { 0xffe9_eef3 }.cast_signed());
        env.call_method(&window, "setStatusBarColor", "(I)V", &[mist])?;
        env.call_method(&window, "setNavigationBarColor", "(I)V", &[mist])?;
        let view = env.call_method(window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
        let now = env.call_method(&view, "getSystemUiVisibility", "()I", &[])?.i()?;
        let new = if dark { now & !DARK_SIGNS } else { now | DARK_SIGNS };
        env.call_method(&view, "setSystemUiVisibility", "(I)V", &[JValue::Int(new)])?.v()
    };
    if set().is_err() { let _ = env.exception_clear(); }
}
/// `shots`: the system takes no pictures of the window, nobody sees it on a shared screen.
/// `cover`: no picture of it in the list of open apps. Only Android 13 and newer have that on its
/// own; older ones get the first for both. Has to run on the main thread.
pub fn protect(env: &mut JNIEnv, activity: &JObject, shots: bool, cover: bool) {
    const SECURE: i32 = 0x2000;
    let old = cover && env.call_method(activity, "setRecentsScreenshotEnabled", "(Z)V", &[JValue::Bool(0)]).is_err();
    if old || env.exception_check().unwrap_or(true) { let _ = env.exception_clear(); }
    if !cover && env.call_method(activity, "setRecentsScreenshotEnabled", "(Z)V", &[JValue::Bool(1)]).is_err() { let _ = env.exception_clear(); }
    let mut set = || -> Result<(), Error> {
        let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
        env.call_method(window, if shots || old { "addFlags" } else { "clearFlags" }, "(I)V", &[JValue::Int(SECURE)])?.v()
    };
    if set().is_err() { let _ = env.exception_clear(); }
}
/// Seals with a key that never leaves the Android Keystore.
pub fn seal(data: &[u8]) -> Result<Vec<u8>, String> {
    with(|env, _| {
        let key = key(env)?;
        let c = cipher(env)?;
        env.call_method(&c, "init", "(ILjava/security/Key;)V", &[JValue::Int(1), (&key).into()])?;
        let iv = env.call_method(&c, "getIV", "()[B", &[])?.l()?;
        let mut out = env.convert_byte_array(JByteArray::from(iv))?;
        out.extend(finish(env, &c, data)?);
        Ok(out)
    })
}
pub fn open(sealed: &[u8]) -> Result<Vec<u8>, String> {
    let (iv, data) = sealed.split_at_checked(IV).ok_or("the key file is too short")?;
    with(|env, _| {
        let key = key(env)?;
        let c = cipher(env)?;
        let iv = env.byte_array_from_slice(iv)?;
        let spec = env.new_object("javax/crypto/spec/GCMParameterSpec", "(I[B)V", &[JValue::Int(128), (&iv).into()])?;
        env.call_method(&c, "init", "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V", &[JValue::Int(2), (&key).into(), (&spec).into()])?;
        finish(env, &c, data)
    })
}

fn cipher<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>, Error> {
    let name = env.new_string("AES/GCM/NoPadding")?;
    env.call_static_method("javax/crypto/Cipher", "getInstance", "(Ljava/lang/String;)Ljavax/crypto/Cipher;", &[(&name).into()])?.l()
}
fn finish(env: &mut JNIEnv, cipher: &JObject, data: &[u8]) -> Result<Vec<u8>, Error> {
    let data = env.byte_array_from_slice(data)?;
    let out = env.call_method(cipher, "doFinal", "([B)[B", &[(&data).into()])?.l()?;
    env.convert_byte_array(JByteArray::from(out))
}
/// The key of the Keystore; made at the first start.
fn key<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>, Error> {
    let provider = env.new_string("AndroidKeyStore")?;
    let alias = env.new_string(ALIAS)?;
    let store = env.call_static_method("java/security/KeyStore", "getInstance", "(Ljava/lang/String;)Ljava/security/KeyStore;", &[(&provider).into()])?.l()?;
    env.call_method(&store, "load", "(Ljava/security/KeyStore$LoadStoreParameter;)V", &[(&JObject::null()).into()])?;
    let found = env.call_method(&store, "getKey", "(Ljava/lang/String;[C)Ljava/security/Key;", &[(&alias).into(), (&JObject::null()).into()])?.l()?;
    if !found.is_null() { return Ok(found) }

    let aes = env.new_string("AES")?;
    let maker = env.call_static_method("javax/crypto/KeyGenerator", "getInstance", "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;", &[(&aes).into(), (&provider).into()])?.l()?;
    const B: &str = "android/security/keystore/KeyGenParameterSpec$Builder";
    // 3: for sealing and opening.
    let b = env.new_object(B, "(Ljava/lang/String;I)V", &[(&alias).into(), JValue::Int(3)])?;
    for (method, value) in [("setBlockModes", "GCM"), ("setEncryptionPaddings", "NoPadding")] {
        let value = env.new_string(value)?;
        let list = env.new_object_array(1, "java/lang/String", &value)?;
        env.call_method(&b, method, format!("([Ljava/lang/String;)L{B};"), &[(&list).into()])?;
    }
    env.call_method(&b, "setKeySize", format!("(I)L{B};"), &[JValue::Int(256)])?;
    let spec = env.call_method(&b, "build", "()Landroid/security/keystore/KeyGenParameterSpec;", &[])?.l()?;
    env.call_method(&maker, "init", "(Ljava/security/spec/AlgorithmParameterSpec;)V", &[(&spec).into()])?;
    env.call_method(&maker, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?.l()
}
