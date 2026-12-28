package com.anir.linuxbox

import android.content.ContentValues
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore

/**
 * التنزيلات: بنكتب فيها ملف نسخة احتياطية ونقرا منها للاسترجاع، من غير أي
 * صلاحية تخزين (أندرويد بيسمح بالطريقة دي من إصدار 10).
 */
object StorageBridge {
    /** بينشئ ملف في التنزيلات ويرجّع واصف الملف للكتابة، أو -1 لو فشل. */
    @JvmStatic
    fun createDownload(name: String): Int {
        return try {
            val resolver = DbxApp.app.contentResolver
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, name)
                put(MediaStore.Downloads.MIME_TYPE, "application/gzip")
                put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
            }
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return -1
            resolver.openFileDescriptor(uri, "w")?.detachFd() ?: -1
        } catch (t: Throwable) {
            -1
        }
    }

    /** أسماء النسخ اللي لقاها في التنزيلات، سطر لكل ملف. */
    @JvmStatic
    fun listBackups(): String {
        return try {
            val resolver = DbxApp.app.contentResolver
            val projection = arrayOf(MediaStore.Downloads.DISPLAY_NAME)
            val selection = "${MediaStore.Downloads.DISPLAY_NAME} LIKE ?"
            val args = arrayOf("debianbox-%.tar.gz")
            val names = mutableListOf<String>()
            resolver.query(
                MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                projection,
                selection,
                args,
                "${MediaStore.Downloads.DATE_ADDED} DESC",
            )?.use { cursor ->
                val column = cursor.getColumnIndexOrThrow(MediaStore.Downloads.DISPLAY_NAME)
                while (cursor.moveToNext()) {
                    names.add(cursor.getString(column))
                }
            }
            names.joinToString("\n")
        } catch (t: Throwable) {
            ""
        }
    }

    /** بيفتح نسخة للقراءة ويرجّع واصف الملف، أو -1. */
    @JvmStatic
    fun openBackup(name: String): Int {
        return try {
            val resolver = DbxApp.app.contentResolver
            val uri: Uri = findByName(resolver, name) ?: return -1
            resolver.openFileDescriptor(uri, "r")?.detachFd() ?: -1
        } catch (t: Throwable) {
            -1
        }
    }

    private fun findByName(
        resolver: android.content.ContentResolver,
        name: String,
    ): Uri? {
        val projection = arrayOf(MediaStore.Downloads._ID)
        val selection = "${MediaStore.Downloads.DISPLAY_NAME} = ?"
        resolver.query(
            MediaStore.Downloads.EXTERNAL_CONTENT_URI,
            projection,
            selection,
            arrayOf(name),
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) {
                val id = cursor.getLong(cursor.getColumnIndexOrThrow(MediaStore.Downloads._ID))
                return Uri.withAppendedPath(MediaStore.Downloads.EXTERNAL_CONTENT_URI, id.toString())
            }
        }
        return null
    }
}
