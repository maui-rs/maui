package __PACKAGE__

import android.os.Build
import rs.maui.generated.MauiPluginHost

object PlatformPlugin {
    @JvmStatic private external fun publishLevel(level: Int)

    fun attach() {
        publishLevel(Build.VERSION.SDK_INT)
        MauiPluginHost.register("__INTERFACE__") { _, method, _, finish ->
            when (method) {
                "operatingSystem" -> finish("Android " + Build.VERSION.RELEASE, null)
                else -> finish(null, "Unknown method: $method")
            }
        }
    }
    fun detach() = publishLevel(0)
}
