package com.anir.linuxbox

import android.content.pm.PackageManager
import rikka.shizuku.Shizuku
import java.io.BufferedReader
import java.io.InputStreamReader

/**
 * الجسر الوحيد بين Rust وشيزوكو. Rust بينادي الدوال دي بـ JNI، وهنا بس
 * بنلمس مكتبة شيزوكو، فباقي التطبيق ما بيعرفش حاجة عن جافا.
 */
object ShizukuBridge {
    private const val PERMISSION_REQUEST = 4101

    /** "granted" أو "denied" أو "unavailable". */
    @JvmStatic
    fun state(): String {
        return try {
            if (!Shizuku.pingBinder()) return "unavailable"
            if (Shizuku.isPreV11()) return "unavailable"
            if (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) "granted" else "denied"
        } catch (t: Throwable) {
            "unavailable"
        }
    }

    /** بيطلب الصلاحية من تطبيق شيزوكو. الرد بييجي في خلفية شيزوكو نفسها. */
    @JvmStatic
    fun request(): String {
        return try {
            if (!Shizuku.pingBinder()) return "unavailable"
            if (Shizuku.isPreV11()) return "unavailable"
            if (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) return "granted"
            Shizuku.requestPermission(PERMISSION_REQUEST)
            "requested"
        } catch (t: Throwable) {
            "unavailable"
        }
    }

    /** بينفّذ أمر بصلاحية شل (UID 2000) ويرجّع المخرجات، أو "ERR:..." لو فشل. */
    @JvmStatic
    fun shell(command: String): String {
        return try {
            if (!Shizuku.pingBinder()) return "ERR:شيزوكو مش شغال"
            if (Shizuku.checkSelfPermission() != PackageManager.PERMISSION_GRANTED) return "ERR:مفيش صلاحية"
            val process = newProcess(arrayOf("sh", "-c", command))
            val out = BufferedReader(InputStreamReader(process.inputStream)).readText()
            val err = BufferedReader(InputStreamReader(process.errorStream)).readText()
            process.waitFor()
            if (err.isNotBlank()) "ERR:" + err.trim() else out.trim()
        } catch (t: Throwable) {
            "ERR:" + (t.message ?: t.javaClass.simpleName)
        }
    }

    /**
     * Shizuku.newProcess مكتوبة private في المكتبة، فبنناديها بالانعكاس.
     * مفيش تصغير للكود في البناء، فالاسم بيفضل زي ما هو.
     */
    private fun newProcess(command: Array<String>): Process {
        val method = Shizuku::class.java.getDeclaredMethod(
            "newProcess",
            Array<String>::class.java,
            Array<String>::class.java,
            String::class.java,
        )
        method.isAccessible = true
        return method.invoke(null, command, null, null) as Process
    }
}
