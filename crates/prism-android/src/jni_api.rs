//! The two functions `Native.kt` declares. Only built for Android.

use std::ffi::{CString, c_char, c_int};
use std::io;
use std::sync::OnceLock;

use jni::EnvUnowned;
use jni::errors::{Error, ThrowRuntimeExAndDefault};
use jni::objects::{JClass, JObject, JString};

use crate::Core;

static CORE: OnceLock<Core> = OnceLock::new();

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Writes the engine's log to Android's (`adb logcat -s PrismRelay`).
struct Logcat;

impl io::Write for Logcat {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        const INFO: c_int = 4;
        if let Ok(text) = CString::new(line.trim_ascii_end()) {
            // SAFETY: both are C strings that live until the call returns.
            unsafe { __android_log_write(INFO, c"PrismRelay".as_ptr(), text.as_ptr()) };
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `Native.init(context, dataFolder, downloadFolder)`, once per process.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_namasteindia_prismrelay_Native_init<'a>(
    mut env: EnvUnowned<'a>,
    _class: JClass<'a>,
    context: JObject<'a>,
    data: JString<'a>,
    downloads: JString<'a>,
) {
    env.with_env(|env| -> Result<(), Error> {
        if CORE.get().is_some() {
            return Ok(());
        }
        let _ = tracing_subscriber::fmt()
            .with_env_filter("warn,prism_android=info,prism_engine=info")
            .with_ansi(false)
            .without_time()
            .with_writer(|| Logcat)
            .try_init();
        // Certificates are checked by Android itself.
        rustls_platform_verifier::android::init_with_env(env, context)?;
        let core = Core::new(
            data.try_to_string(env)?.into(),
            downloads.try_to_string(env)?.into(),
        )
        .expect("the app's own folder can be written");
        let _ = CORE.set(core);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `Native.call(json)`: see [`Core::call`].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_namasteindia_prismrelay_Native_call<'a>(
    mut env: EnvUnowned<'a>,
    _class: JClass<'a>,
    request: JString<'a>,
) -> JString<'a> {
    env.with_env(|env| -> Result<JString<'a>, Error> {
        let request = request.try_to_string(env)?;
        let answer = CORE.get().map_or_else(
            || r#"{"error":"not started"}"#.to_owned(),
            |c| c.call(&request),
        );
        env.new_string(answer)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
