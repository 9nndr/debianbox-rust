package com.anir.linuxbox

import android.app.Application

/** بيحفظ سياق التطبيق عشان الأدوات اللي محتاجة Context تناديه من غير Activity. */
class DbxApp : Application() {
    override fun onCreate() {
        super.onCreate()
        app = this
    }

    companion object {
        lateinit var app: DbxApp
            private set
    }
}
