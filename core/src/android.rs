use super::*;
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JString},
    sys::jboolean,
};
use tokio::runtime::Runtime;

static CORE: Mutex<Option<Runtime>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_netin_host_Native_start(
    mut env: JNIEnv,
    _class: JClass,
    dir: JString,
    files: JString,
    bin: JString,
    key: JByteArray,
    bootstrap: JString,
    device: JString,
) -> jboolean {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Option<()> {
        if DOCUMENTS.get().is_none() {
            let class = env.find_class("io/netin/host/Share").ok()?;
            let _ = DOCUMENTS.set((env.get_java_vm().ok()?, env.new_global_ref(class).ok()?));
        }
        let key: [u8; 32] = env.convert_byte_array(key).ok()?.try_into().ok()?;
        let mut string = |arg: &JString| env.get_string(arg).ok().map(String::from);
        let mut holder = CORE.lock().ok()?;
        drop(holder.take());
        let app = Server::open(
            string(&dir)?.into(),
            string(&files)?.into(),
            string(&bin)?.into(),
            key,
            string(&bootstrap)?,
            string(&device)?,
        )
        .ok()?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .ok()?;
        let tasks = rt.block_on(start_listeners(app)).ok()?;
        rt.spawn(supervise(tasks));
        *holder = Some(rt);
        Some(())
    }));
    matches!(result, Ok(Some(()))) as jboolean
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_netin_host_Native_stop(_: JNIEnv, _: JClass) {
    if let Ok(mut holder) = CORE.lock() {
        drop(holder.take())
    }
}

use jni::{
    JavaVM,
    objects::{GlobalRef, JValue},
};
use std::sync::OnceLock;
static DOCUMENTS: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

pub async fn document(msg: Value) -> Result<Value, Error> {
    let (vm, class) = DOCUMENTS
        .get()
        .ok_or_else(|| bad("此主机不支持 Android 文件夹"))?;
    tokio::task::spawn_blocking(move || {
        let mut env = vm.attach_current_thread().map_err(internal)?;
        let request = env.new_string(msg.to_string()).map_err(internal)?;
        let class: &JClass = class.as_obj().into();
        let result = env
            .call_static_method(
                class,
                "dispatch",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&request)],
            )
            .map_err(internal)?
            .l()
            .map_err(internal)?;
        let reply: String = env
            .get_string(&JString::from(result))
            .map_err(internal)?
            .into();
        let json: Value = serde_json::from_str(&reply).map_err(internal)?;
        if json["ok"] != true {
            return Err(bad("请检查本机文件夹授权、文件名和目录是否为空"));
        }
        Ok(json)
    })
    .await
    .map_err(internal)?
}
#[cfg(unix)]
pub async fn file(op: &str, path: &str) -> Result<tokio::fs::File, Error> {
    use std::os::fd::FromRawFd;
    let response = document(json!({"op":op,"path":path})).await?;
    let fd = response["fd"]
        .as_i64()
        .filter(|i| *i >= 0 && *i <= i32::MAX as i64)
        .ok_or_else(forbidden)?;
    // This descriptor was detached by Share.dispatch. Transfer ownership exactly once.
    Ok(tokio::fs::File::from_std(unsafe {
        std::fs::File::from_raw_fd(fd as i32)
    }))
}
#[cfg(not(unix))]
pub async fn file(_op: &str, _path: &str) -> Result<tokio::fs::File, Error> {
    Err(forbidden())
}
