//! الجسر بين Rust وجافا: شيزوكو والتنزيلات.
//!
//! مفيش أي منطق هنا غير النداء: الواجهة بتطلب، والنتيجة بترجع نص أو رقم.

#[cfg(target_os = "android")]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use jni::objects::{JClass, JObject, JString, JValue};
    use jni::JNIEnv;

    static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static ACTIVITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    /// بنحفظ مؤشرات جافا مرة واحدة وقت الإقلاع، لأن بعد كده مش بنشوف الـ app تاني.
    pub fn remember(vm: *mut c_void, activity: *mut c_void) {
        VM.store(vm, Ordering::SeqCst);
        ACTIVITY.store(activity, Ordering::SeqCst);
    }

    fn java_vm() -> Result<jni::JavaVM, String> {
        let vm_ptr = VM.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err("مفيش اتصال بجافا".into());
        }
        unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }
            .map_err(|err| format!("{err}"))
    }

    /// أصناف التطبيق مش بتتلقى بـ find_class من خيط أصلي، فبنجيبها بالـ ClassLoader.
    fn load_class<'local>(
        env: &mut JNIEnv<'local>,
        class_name: &str,
    ) -> Result<JClass<'local>, String> {
        let activity_ptr = ACTIVITY.load(Ordering::SeqCst);
        if activity_ptr.is_null() {
            return Err("مفيش اتصال بالنشاط".into());
        }
        let activity = unsafe { JObject::from_raw(activity_ptr as jni::sys::jobject) };
        let loader = env
            .call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .map_err(|err| format!("{err}"))?
            .l()
            .map_err(|err| format!("{err}"))?;
        let name = env.new_string(class_name).map_err(|err| format!("{err}"))?;
        let class = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )
            .map_err(|err| format!("{err}"))?
            .l()
            .map_err(|err| format!("{err}"))?;
        Ok(JClass::from(class))
    }

    fn call_string(class_name: &str, method: &str, arg: Option<&str>) -> Result<String, String> {
        let vm = java_vm()?;
        let mut env = vm.attach_current_thread().map_err(|err| format!("{err}"))?;
        let class = load_class(&mut env, class_name)?;
        let value = match arg {
            Some(text) => {
                let input = env.new_string(text).map_err(|err| format!("{err}"))?;
                env.call_static_method(
                    class,
                    method,
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&input)],
                )
            }
            None => env.call_static_method(class, method, "()Ljava/lang/String;", &[]),
        }
        .map_err(|err| format!("{err}"))?;
        let object = value.l().map_err(|err| format!("{err}"))?;
        if object.is_null() {
            return Err("رد فاضي".into());
        }
        let text: String = env
            .get_string(&JString::from(object))
            .map_err(|err| format!("{err}"))?
            .into();
        Ok(text)
    }

    fn call_int(class_name: &str, method: &str, arg: &str) -> Result<i32, String> {
        let vm = java_vm()?;
        let mut env = vm.attach_current_thread().map_err(|err| format!("{err}"))?;
        let class = load_class(&mut env, class_name)?;
        let input = env.new_string(arg).map_err(|err| format!("{err}"))?;
        let value = env
            .call_static_method(
                class,
                method,
                "(Ljava/lang/String;)I",
                &[JValue::Object(&input)],
            )
            .map_err(|err| format!("{err}"))?;
        value.i().map_err(|err| format!("{err}"))
    }

    pub fn state() -> String {
        call_string("com.anir.linuxbox.ShizukuBridge", "state", None)
            .unwrap_or_else(|_| "unavailable".into())
    }

    pub fn request() -> String {
        call_string("com.anir.linuxbox.ShizukuBridge", "request", None)
            .unwrap_or_else(|_| "unavailable".into())
    }

    pub fn shell(command: &str) -> String {
        call_string("com.anir.linuxbox.ShizukuBridge", "shell", Some(command))
            .unwrap_or_else(|err| format!("ERR:{err}"))
    }

    pub fn create_download(name: &str) -> Result<i32, String> {
        call_int("com.anir.linuxbox.StorageBridge", "createDownload", name)
    }

    pub fn open_backup(name: &str) -> Result<i32, String> {
        call_int("com.anir.linuxbox.StorageBridge", "openBackup", name)
    }

    pub fn list_backups() -> String {
        call_string("com.anir.linuxbox.StorageBridge", "listBackups", None).unwrap_or_default()
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    use std::ffi::c_void;

    pub fn remember(_vm: *mut c_void, _activity: *mut c_void) {}

    pub fn state() -> String {
        "unavailable".into()
    }

    pub fn request() -> String {
        "unavailable".into()
    }

    pub fn shell(_command: &str) -> String {
        "ERR:شيزوكو على أندرويد بس".into()
    }

    pub fn create_download(_name: &str) -> Result<i32, String> {
        Err("التنزيلات على أندرويد بس".into())
    }

    pub fn open_backup(_name: &str) -> Result<i32, String> {
        Err("التنزيلات على أندرويد بس".into())
    }

    pub fn list_backups() -> String {
        String::new()
    }
}

pub use imp::{create_download, list_backups, open_backup, remember, request, shell, state};

/// حزم بتتنفّذ بصلاحية شل. شيزوكو لازم يفضل شغال عشان الرجوع ممكن.
const KEEP: &[&str] = &["moe.shizuku.privileged.api"];

fn keep_filter() -> String {
    KEEP.iter()
        .map(|pkg| format!("[ \"$p\" = \"{pkg}\" ] && continue; "))
        .collect()
}

/// أمر منع/سماح تشغيل الخلفية لكل التطبيقات.
pub fn background_run_command(block: bool) -> String {
    let mode = if block { "ignore" } else { "allow" };
    format!(
        "pm list packages | sed 's/^package://' | while read p; do {}appops set \"$p\" RUN_ANY_IN_BACKGROUND {mode} >/dev/null 2>&1; done; echo خلص",
        keep_filter()
    )
}

/// أمر منع/سماح بيانات الخلفية لكل التطبيقات (بيانات الخلفية بتتظبط بالـ uid).
pub fn background_data_command(block: bool) -> String {
    let action = if block { "add" } else { "remove" };
    format!(
        "pm list packages -U | sed 's/^package://' | while read line; do p=\"${{line%% uid:*}}\"; uid=\"${{line##*uid:}}\"; {}cmd netpolicy {action} restrict-background-blacklist \"$uid\" >/dev/null 2>&1; done; echo خلص",
        keep_filter()
    )
}

/// نص الحالة اللي بيتعرض في الشاشة.
pub fn status_text(state: &str) -> &'static str {
    match state {
        "granted" => "شيزوكو متصل والصلاحية ممنوحة.",
        "denied" => "شيزوكو شغال، بس محتاج صلاحية منه.",
        "requested" => "طلبت الصلاحية من شيزوكو. وافق عليها وهترجع لوحدها.",
        _ => "شيزوكو مش شغال. افتح تطبيق شيزوكو وشغّله الأول.",
    }
}
