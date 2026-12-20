package dev.maui

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.os.Bundle
import android.view.*
import dev.maui.generated.MauiPlugins
import dev.maui.generated.MauiPluginHost

open class MauiActivity : Activity(), SurfaceHolder.Callback, Choreographer.FrameCallback {
    private external fun connect(surface: Surface, width: Int, height: Int, scale: Float): Boolean
    private external fun frame(): Int
    private external fun editShortcut(command: Int): Boolean
    private external fun clipboardText(): String?
    private external fun clipboardResult(id: Int, status: Int, text: String?)
    private external fun lifecycle(event: Int)
    private external fun touch(action: Int, id: Int, x: Float, y: Float)

    private companion object {
        var nextOwner = 0L
        var attached = false
    }

    private var owner = 0L
    private var destroyed = false
    private val currentOwner get() = !destroyed && owner == nextOwner

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        if (currentOwner && MauiPluginHost.complete(code, permissions, results)) return
        super.onRequestPermissionsResult(code, permissions, results)
    }

    private val choreographer by lazy { Choreographer.getInstance() }
    private lateinit var view: SurfaceView
    private var resumed = false
    private var connected = false
    private var pending = false
    private var generation = 0

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        System.loadLibrary("maui_app")
        // Only the current Activity owns the process-wide Rust session.
        if (attached) {
            MauiPluginHost.unbind()
            MauiPlugins.detach()
        }
        owner = ++nextOwner
        attached = true
        MauiPluginHost.bind(this)
        MauiPlugins.attach()
        view = SurfaceView(this)
        view.holder.addCallback(this)
        view.setOnTouchListener { _, e ->
            if (!currentOwner || !connected) return@setOnTouchListener false
            fun send(i: Int, phase: Int) = touch(phase, e.getPointerId(i), e.getX(i), e.getY(i))
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> send(e.actionIndex, 0)
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> send(e.actionIndex, 1)
                MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) send(i, 2)
                MotionEvent.ACTION_CANCEL -> for (i in 0 until e.pointerCount) send(i, 3)
            }
            true
        }
        setContentView(view)
    }

    private fun schedule() {
        if (currentOwner && connected && resumed && !pending) {
            pending = true
            choreographer.postFrameCallback(this)
        }
    }
    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean {
        if (currentOwner && resumed && connected && event.hasModifiers(KeyEvent.META_CTRL_ON)) {
            val key = when (keyCode) {
                KeyEvent.KEYCODE_A -> 'a'
                KeyEvent.KEYCODE_C -> 'c'
                KeyEvent.KEYCODE_X -> 'x'
                KeyEvent.KEYCODE_V -> 'v'
                else -> return super.onKeyShortcut(keyCode, event)
            }
            if (editShortcut(key.code)) return true
        }
        return super.onKeyShortcut(keyCode, event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (currentOwner && resumed && connected && event.hasNoModifiers()) {
            val key = when (keyCode) {
                KeyEvent.KEYCODE_COPY -> 'c'
                KeyEvent.KEYCODE_CUT -> 'x'
                KeyEvent.KEYCODE_PASTE -> 'v'
                else -> return super.onKeyDown(keyCode, event)
            }
            if (editShortcut(key.code)) return true
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun transferClipboard(command: Int) {
        val id = kotlin.math.abs(command)
        try {
            val clipboard = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager
                ?: return clipboardResult(id, 1, null)
            if (command < 0) {
                val text = clipboardText() ?: return clipboardResult(id, 4, null)
                clipboard.setPrimaryClip(ClipData.newPlainText("MAUI", text))
                clipboardResult(id, 0, null)
            } else {
                if (!hasWindowFocus()) return clipboardResult(id, 2, null)
                val clip = clipboard.primaryClip
                if (clip == null || clip.itemCount == 0) return clipboardResult(id, 0, null)
                // Do not implicitly open a content URI or launch an Intent.
                val text = clip.getItemAt(0).text?.toString()
                clipboardResult(id, if (text == null) 3 else 0, text)
            }
        } catch (_: SecurityException) {
            clipboardResult(id, 2, null)
        } catch (_: RuntimeException) {
            clipboardResult(id, 4, null)
        }
    }

    override fun doFrame(time: Long) {
        pending = false
        if (currentOwner && connected && resumed) {
            val command = frame()
            if (command != 0) transferClipboard(command)
            schedule()
        }
    }
    override fun surfaceCreated(holder: SurfaceHolder) {}
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val current = ++generation
        view.post {
            if (!currentOwner || current != generation || !holder.surface.isValid || width <= 0 || height <= 0) return@post
            connected = connect(holder.surface, width, height, resources.displayMetrics.density)
            check(connected) { "Could not attach MAUI to the Android surface" }
            lifecycle(if (resumed) 1 else 0)
            schedule()
        }
    }
    override fun surfaceDestroyed(holder: SurfaceHolder) {
        generation++
        connected = false
        if (currentOwner) lifecycle(2) // Only release the native surface, without entering the application.
    }
    override fun onResume() {
        super.onResume()
        resumed = true
        view.post { if (currentOwner && resumed) { lifecycle(1); schedule() } }
    }
    override fun onPause() {
        resumed = false
        view.post { if (currentOwner && !resumed) lifecycle(0) }
        super.onPause()
    }
    override fun onDestroy() {
        generation++
        choreographer.removeFrameCallback(this)
        view.holder.removeCallback(this)
        destroyed = true
        if (owner == nextOwner) {
            lifecycle(2)
            MauiPluginHost.unbind()
            val changing = isChangingConfigurations
            android.os.Handler(mainLooper).post {
                if (owner != nextOwner) return@post
                if (!changing) lifecycle(3)
                MauiPlugins.detach()
                attached = false
            }
        }
        super.onDestroy()
    }
}
