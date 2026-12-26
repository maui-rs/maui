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
    private external fun takeBytes(id: Int): ByteArray?
    private external fun replyBytes(id: Int, data: ByteArray)
    private val main = Handler(Looper.getMainLooper())
    private var owner = WeakReference<Activity>(null)
    private var nextCode = 0x4d00
    private val pending = mutableMapOf<Int, (Map<String, Boolean>?) -> Unit>()

    private val plugins = mutableMapOf<String, (Activity, String, JSONArray, (Any?, String?) -> Unit) -> Unit>()
    private var events: ((Activity, JSONObject) -> Unit)? = null
    private val calls = mutableMapOf<Long, (() -> Unit)?>()
    private var dispatching: Long? = null

    /** Preserve the same error codes for synchronous and asynchronous failures. */
    fun failure(e: Throwable): String {
        val code = when (e) {
            is SecurityException -> "permission_denied"
            is IllegalArgumentException -> "invalid_argument"
            is java.util.concurrent.CancellationException -> "cancelled"
            is java.util.concurrent.TimeoutException -> "timeout"
            is UnsupportedOperationException -> "unavailable"
            else -> e.javaClass.name
        }
        return JSONObject().put("code", code).put("message", e.message ?: code).toString()
    }

    // A result may start another Activity or permission prompt. Keep the entire
    // chain attached to the originating call and ignore already cancelled work.
    private inline fun withCall(id: Long?, action: () -> Unit) {
        if (id != null && !calls.containsKey(id)) return
        val previous = dispatching
        dispatching = id
        try { action() } finally { dispatching = previous }
    }

    private fun cancel(action: () -> Unit) {
        try { action() }
        catch (e: Exception) { android.util.Log.w("MAUI", "Plugin cancellation failed", e) }
    }

    /** Called on the main thread while handling a request. */
    fun onCancel(cleanup: () -> Unit) {
        val id = checkNotNull(dispatching)
        val old = calls[id]
        calls[id] = { try { cleanup() } finally { old?.invoke() } }
    }

    fun emit(plugin: String, topic: String, value: Any?) {
        val activity = owner.get() ?: return
        main.post {
            if (owner.get() === activity) events?.invoke(activity, JSONObject()
                .put("type", "plugin").put("plugin", plugin).put("topic", topic)
                .put("value", value ?: JSONObject.NULL))
        }
    }
    private val results = mutableMapOf<Int, (Int, Intent?) -> Unit>()
    private var nextResult = 0x4e00

    fun register(name: String, handler: (Activity, String, JSONArray, (Any?, String?) -> Unit) -> Unit) {
        check(plugins.put(name, handler) == null) { "Duplicate adapter: $name" }
    }

    internal fun dispatch(activity: Activity, call: JSONObject, send: (JSONObject) -> Unit) {
        val id = call.getLong("id")
        if (call.optBoolean("cancel")) {
            calls.remove(id)?.let(::cancel)
            return
        }
        calls[id] = null
        val reply = JSONObject().put("type", "plugin").put("id", call.getLong("id"))
        val args = call.getJSONArray("args")
        val slot = call.optLong("buffer", 0).toInt()
        var sent = false
        val finish: (Any?, String?) -> Unit = { value, error ->
            main.post {
                if (!sent && calls.containsKey(id) && owner.get() === activity) {
                    calls.remove(id)
                    sent = true
                    when {
                        error != null -> reply.put("error", error)
                        value is ByteArray && slot != 0 -> {
                            replyBytes(slot, value)
                            reply.put("result", JSONObject.NULL)
                        }
                        else -> reply.put("result", value ?: JSONObject.NULL)
                    }
                    send(reply)
                }
            }
        }
        try {
            val handler = plugins[call.getString("plugin")] ?: error("No Android plugin for this request")
            if (slot != 0) args.put(takeBytes(slot) ?: error("Expired plugin buffer"))
            withCall(id) { handler(activity, call.getString("method"), args, finish) }
        } catch (e: Exception) {
            finish(null, failure(e))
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
            val request = dispatching
            results[code] = { status, data -> withCall(request) { callback(status, data) } }
            if (dispatching != null) onCancel { results.remove(code) }
            try { activity.startActivityForResult(intent, code) }
            catch (error: RuntimeException) { results.remove(code); throw error }
        }
    }

    internal fun result(code: Int, result: Int, data: Intent?): Boolean {
        val callback = results.remove(code) ?: return false
        callback(result, data)
        return true
    }

    internal fun bind(activity: Activity, deliver: (Activity, JSONObject) -> Unit) {
        events = deliver
        owner = WeakReference(activity)
    }

    internal fun unbind() {
        owner.clear()
        events = null
        val cleanup = calls.values.filterNotNull()
        calls.clear()
        cleanup.forEach(::cancel)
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
        val request = dispatching
        val deliver: (Map<String, Boolean>?) -> Unit = { value ->
            withCall(request) { callback(value) }
        }
        withActivity { activity ->
            if (activity == null || pending.isNotEmpty()) {
                main.post { deliver(null) }
            } else if (Build.VERSION.SDK_INT < 23) {
                val result = permissions.associateWith {
                    activity.packageManager.checkPermission(it, activity.packageName) == PackageManager.PERMISSION_GRANTED
                }
                main.post { deliver(result) }
            } else {
                val code = nextCode
                nextCode = if (code == 0x4dff) 0x4d00 else code + 1
                pending[code] = deliver
                if (dispatching != null) onCancel { pending.remove(code) }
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
