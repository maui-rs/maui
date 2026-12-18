package dev.maui.generated

import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.lang.ref.WeakReference

/** Android plugin callbacks run on the main looper. Null means cancelled. */
object MauiPluginHost {
    private val main = Handler(Looper.getMainLooper())
    private var owner = WeakReference<Activity>(null)
    private var nextCode = 0x4d00
    private val pending = mutableMapOf<Int, (Map<String, Boolean>?) -> Unit>()

    internal fun bind(activity: Activity) {
        owner = WeakReference(activity)
    }

    internal fun unbind() {
        owner.clear()
        val cancelled = pending.values.toList()
        pending.clear()
        for (callback in cancelled) main.post { callback(null) }
    }

    /** Run on the main thread. The Activity is valid only during the callback. */
    fun withActivity(block: (Activity?) -> Unit) {
        check(Looper.myLooper() == Looper.getMainLooper())
        block(owner.get()?.takeUnless { it.isFinishing || it.isDestroyed })
    }

    fun requestPermissions(names: Array<String>, callback: (Map<String, Boolean>?) -> Unit) {
        require(names.isNotEmpty())
        val permissions = names.distinct().toTypedArray()
        withActivity { activity ->
            if (activity == null || pending.isNotEmpty()) {
                main.post { callback(null) }
            } else if (Build.VERSION.SDK_INT < 23) {
                val result = permissions.associateWith {
                    activity.packageManager.checkPermission(it, activity.packageName) == PackageManager.PERMISSION_GRANTED
                }
                main.post { callback(result) }
            } else {
                val code = nextCode
                nextCode = if (code == 0x4dff) 0x4d00 else code + 1
                pending[code] = callback
                try {
                    activity.requestPermissions(permissions, code)
                } catch (error: RuntimeException) {
                    pending.remove(code)
                    throw error
                }
            }
        }
    }

    internal fun complete(code: Int, names: Array<out String>, results: IntArray): Boolean {
        val callback = pending.remove(code) ?: return false
        val result = if (names.isEmpty() || names.size != results.size) null else
            names.indices.associate { names[it] to (results[it] == PackageManager.PERMISSION_GRANTED) }
        val activity = owner.get()
        main.post { callback(if (activity === owner.get()) result else null) }
        return true
    }
}
