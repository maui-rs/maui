package rs.maui.generated

import android.app.Activity
import android.content.Intent
import org.json.JSONArray
import org.json.JSONObject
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

    private val plugins = mutableMapOf<String, (Activity, String, JSONArray, (Any?, String?) -> Unit) -> Unit>()
    private val results = mutableMapOf<Int, (Int, Intent?) -> Unit>()
    private var nextResult = 0x4e00

    fun register(name: String, handler: (Activity, String, JSONArray, (Any?, String?) -> Unit) -> Unit) {
        check(plugins.put(name, handler) == null) { "Duplicate adapter: $name" }
    }

    internal fun dispatch(activity: Activity, call: JSONObject, send: (JSONObject) -> Unit) {
        val reply = JSONObject().put("type", "plugin").put("id", call.getLong("id"))
        var sent = false
        val finish: (Any?, String?) -> Unit = { value, error ->
            main.post {
                if (!sent && owner.get() === activity) {
                    sent = true
                    if (error != null) reply.put("error", error) else reply.put("result", value ?: JSONObject.NULL)
                    send(reply)
                }
            }
        }
        try {
            val handler = plugins[call.getString("plugin")] ?: error("No Android plugin for this request")
            handler(activity, call.getString("method"), call.getJSONArray("args"), finish)
        } catch (e: Exception) {
            finish(null, e.message ?: e.javaClass.simpleName)
        }
    }

    /** Correlate independent document and settings requests with their Activity results. */
    fun launch(intent: Intent, callback: (Int, Intent?) -> Unit) {
        withActivity { activity ->
            checkNotNull(activity) { "Missing Activity" }
            check(results.size < 256) { "Too many Activity requests" }
            while (results.containsKey(nextResult)) nextResult = 0x4e00 + ((nextResult + 1) and 255)
            val code = nextResult
            nextResult = 0x4e00 + ((code + 1) and 255)
            results[code] = callback
            try { activity.startActivityForResult(intent, code) }
            catch (error: RuntimeException) { results.remove(code); throw error }
        }
    }

    internal fun result(code: Int, result: Int, data: Intent?): Boolean {
        val callback = results.remove(code) ?: return false
        callback(result, data)
        return true
    }

    internal fun bind(activity: Activity) {
        owner = WeakReference(activity)
    }

    internal fun unbind() {
        owner.clear()
        plugins.clear()
        results.clear()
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
