//! جسر شيزوكو: بينادي دالة Kotlin اللي بتنفّذ أمر بصلاحية شل.
//!
//! مفيش أي منطق هنا غير النداء: الواجهة بتطلب، والنتيجة بترجع نص.

#[cfg(target_os = "android")]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, Ordering};

    static VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    /// بنحفظ مؤشرات جافا مرة واحدة وقت الإقلاع، لأن بعد كده مش بنشوف الـ app تاني.
    pub fn remember(vm: *mut c_void, context: *mut c_void) {
        VM.store(vm, Ordering::SeqCst);
        CONTEXT.store(context, Ordering::SeqCst);
    }

    fn call(method: &str, arg: Option<&str>) -> Result<String, String> {
        use jni::objects::{JClass, JObject, JString, JValue};

        let vm_ptr = VM.load(Ordering::SeqCst);
        let ctx_ptr = CONTEXT.load(Ordering::SeqCst);
        if vm_ptr.is_null() || ctx_ptr.is_null() {
            return Err("مفيش اتصال بجافا".into());
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }
            .map_err(|err| format!("{err}"))?;
        let mut env = vm.attach_current_thread().map_err(|err| format!("{err}"))?;

        // أصناف التطبيق مش بتتلقى بـ find_class من خيط أصلي، فبنجيبها بالـ ClassLoader.
        let context = unsafe { JObject::from_raw(ctx_ptr as jni::sys::jobject) };
        let loader = env
            .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
            .map_err(|err| format!("{err}"))?
            .l()
            .map_err(|err| format!("{err}"))?;
        let class_name = env
            .new_string("com.anir.linuxbox.ShizukuBridge")
            .map_err(|err| format!("{err}"))?;
        let class = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&class_name)],
            )
            .map_err(|err| format!("{err}"))?
            .l()
            .map_err(|err| format!("{err}"))?;
        let class = JClass::from(class);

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
            return Err("رد فاضي من شيزوكو".into());
        }
        let text: String = env
            .get_string(&JString::from(object))
            .map_err(|err| format!("{err}"))?
            .into();
        Ok(text)
    }

    pub fn state() -> String {
        call("state", None).unwrap_or_else(|_| "unavailable".into())
    }

    pub fn request() -> String {
        call("request", None).unwrap_or_else(|_| "unavailable".into())
    }

    pub fn shell(command: &str) -> String {
        call("shell", Some(command)).unwrap_or_else(|err| format!("ERR:{err}"))
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    use std::ffi::c_void;

    pub fn remember(_vm: *mut c_void, _context: *mut c_void) {}

    pub fn state() -> String {
        "unavailable".into()
    }

    pub fn request() -> String {
        "unavailable".into()
    }

    pub fn shell(_command: &str) -> String {
        "ERR:شيزوكو على أندرويد بس".into()
    }
}

pub use imp::{remember, request, shell, state};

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
