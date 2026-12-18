package dev.maui.p__PLUGIN__

import android.os.Build

object PlatformPlugin {
    @JvmStatic private external fun publishLevel(level: Int)

    fun attach() = publishLevel(Build.VERSION.SDK_INT)
    fun detach() = publishLevel(0)
}
