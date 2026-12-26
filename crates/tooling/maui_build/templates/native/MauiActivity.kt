package rs.maui

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.os.Bundle
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.content.Intent
import android.content.res.Configuration
import android.text.InputType
import android.view.inputmethod.*
import android.widget.EditText
import android.widget.FrameLayout
import java.lang.ref.WeakReference
import org.json.JSONArray
import org.json.JSONObject
import android.view.*
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import rs.maui.generated.MauiPlugins
import rs.maui.generated.MauiPluginHost

open class MauiActivity : Activity(), SurfaceHolder.Callback, Choreographer.FrameCallback {
    private external fun connect(surface: Surface, width: Int, height: Int, scale: Float): Boolean
    private external fun frame(): Int
    private external fun host(message: String?): String?
    private external fun editShortcut(command: Int): Boolean
    private external fun clipboardText(): String?
    private external fun clipboardResult(id: Int, status: Int, text: String?)
    private external fun lifecycle(event: Int)
    private external fun touch(action: Int, id: Int, x: Float, y: Float, ageMillis: Long)

    private companion object {
        var nextOwner = 0L
        var attached = false
        val main = Handler(Looper.getMainLooper())
        var activity = WeakReference<MauiActivity>(null)
        @JvmStatic fun wake() { main.post { activity.get()?.schedule() } }

    }

    private var owner = 0L
    private var destroyed = false
    private val currentOwner get() = !destroyed && owner == nextOwner

    override fun onActivityResult(code: Int, status: Int, data: Intent?) {
        if (currentOwner && MauiPluginHost.result(code, status, data)) return
        super.onActivityResult(code, status, data)
    }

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
            host(JSONObject().put("type","pluginDisconnect").toString())
            MauiPluginHost.unbind()
            MauiPlugins.detach()
        }
        owner = ++nextOwner
        activity = WeakReference(this)
        pendingUrl = if (state == null) intent.dataString else null
        attached = true
        MauiPluginHost.bind(this) { activity, message ->
            (activity as MauiActivity).host(message.toString())
            activity.schedule()
        }
        MauiPlugins.attach()
        view = SurfaceView(this)
        view.holder.addCallback(this)
        view.setOnTouchListener { _, e ->
            if (!currentOwner || !connected) return@setOnTouchListener false
            fun send(i: Int, phase: Int) = touch(phase, e.getPointerId(i), e.getX(i), e.getY(i), android.os.SystemClock.uptimeMillis() - e.eventTime)
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> send(e.actionIndex, 0)
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> send(e.actionIndex, 1)
                MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) send(i, 2)
                MotionEvent.ACTION_CANCEL -> for (i in 0 until e.pointerCount) send(i, 3)
            }
            schedule()
            true
        }
        val content = FrameLayout(this)
        content.addView(view)
        semantics = FrameLayout(this)
        content.addView(semantics)
        accessibility.addAccessibilityStateChangeListener(readerChanged)

        editor = Editor()
        content.addView(editor, FrameLayout.LayoutParams(1, 1))
        view.isFocusableInTouchMode = true
        view.setOnApplyWindowInsetsListener { _, insets ->
            lastInsets = insets
            reportInsets(insets)
            insets
        }
        if (Build.VERSION.SDK_INT >= 30) {
            view.setWindowInsetsAnimationCallback(object : WindowInsetsAnimation.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                override fun onProgress(insets: WindowInsets, running: MutableList<WindowInsetsAnimation>): WindowInsets {
                    reportInsets(insets)
                    return insets
                }
            })
        }
        setContentView(content)
    }


    private lateinit var editor: Editor
    private lateinit var semantics: FrameLayout
    private val accessibility by lazy { getSystemService(ACCESSIBILITY_SERVICE) as AccessibilityManager }
    private var removeContrastListener: (() -> Unit)? = null
    private val motionChanged = object : android.database.ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) { reportSettings() }
    }

    private val readerChanged = AccessibilityManager.AccessibilityStateChangeListener { reportSettings() }

    // Virtual controls expose the scene to TalkBack without consuming pointer input.
    private inner class SemanticView(val nodeId: String) : View(this@MauiActivity) {
        var role = ""
        var clickableAction = false
        var focusAction = false
        var value = ""
        var checked: Boolean? = null
        var mixed = false
        var expanded: Boolean? = null
        var secret = false
        var validationError: String? = null
        var bounds: FloatArray? = null
        var commands = emptySet<String>()
        private fun forward() = listOf("increment", "down", "right").firstOrNull { it in commands }
        private fun backward() = listOf("decrement", "up", "left").firstOrNull { it in commands }
        private fun send(message: JSONObject): Boolean {
            host(message.put("type", "semantics").put("id", nodeId).toString())
            schedule()
            return true
        }
        init { importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES }
        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            info.className = when (role) {
                "button", "menuitem", "tab" -> "android.widget.Button"
                "combobox" -> "android.widget.Spinner"
                "progressbar" -> "android.widget.ProgressBar"
                "listbox" -> "android.widget.ListView"
                "textbox" -> "android.widget.EditText"
                "checkbox" -> "android.widget.CheckBox"
                "switch" -> "android.widget.Switch"
                "img" -> "android.widget.ImageView"
                "radio" -> "android.widget.RadioButton"
                "slider" -> "android.widget.SeekBar"
                "list", "region" -> "android.widget.ScrollView"
                else -> "android.widget.TextView"
            }
            info.isClickable = clickableAction || focusAction
            if (info.isClickable) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK)
            if (focusAction) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS)
            info.isPassword = secret
            info.isContentInvalid = validationError != null
            info.error = validationError
            info.isSelected = isSelected
            info.isCheckable = checked != null
            if (Build.VERSION.SDK_INT >= 36) {
                if (checked != null) info.setChecked(when {
                    mixed -> AccessibilityNodeInfo.CHECKED_STATE_PARTIAL
                    checked == true -> AccessibilityNodeInfo.CHECKED_STATE_TRUE
                    else -> AccessibilityNodeInfo.CHECKED_STATE_FALSE
                })
                expanded?.let {
                    info.expandedState = if (it) AccessibilityNodeInfo.EXPANDED_STATE_FULL
                        else AccessibilityNodeInfo.EXPANDED_STATE_COLLAPSED
                }
            } else if (checked != null) {
                @Suppress("DEPRECATION")
                info.setChecked(checked == true)
            }
            if (expanded != null) info.setCanOpenPopup(true)
            if (role == "textbox") {
                info.isEditable = "setValue" in commands
                if (!secret) info.text = value
            }
            if ("setValue" in commands) {
                if (bounds == null) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT)
                else if (Build.VERSION.SDK_INT >= 24) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS)
            }
            if (!secret && "select" in commands) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_SELECTION)
            bounds?.let {
                val kind = AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT
                info.rangeInfo = if (Build.VERSION.SDK_INT >= 30) {
                    AccessibilityNodeInfo.RangeInfo(kind, it[0], it[2], it[1])
                } else {
                    @Suppress("DEPRECATION")
                    AccessibilityNodeInfo.RangeInfo.obtain(kind, it[0], it[2], it[1])
                }
            }
            info.isScrollable = forward() != null || backward() != null
            if (forward() != null) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
            if (backward() != null) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
        }
        override fun performAccessibilityAction(action: Int, args: Bundle?): Boolean {
            if (currentOwner && connected && isEnabled) {
                val request = JSONObject()
                val command = when (action) {
                    AccessibilityNodeInfo.ACTION_CLICK -> if (clickableAction || focusAction) "click" else null
                    AccessibilityNodeInfo.ACTION_FOCUS -> if (focusAction) "focus" else null
                    AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> forward()
                    AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> backward()
                    AccessibilityNodeInfo.ACTION_SET_TEXT -> {
                        val text = args?.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE)
                        if (text != null && "setValue" in commands) {
                            request.put("text", text.toString())
                            "setValue"
                        } else null
                    }
                    AccessibilityNodeInfo.ACTION_SET_SELECTION -> {
                        if (!secret && args != null && "select" in commands) {
                            request.put("start", args.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT))
                                .put("end", args.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT))
                            "select"
                        } else null
                    }
                    else -> if (Build.VERSION.SDK_INT >= 24 && action == AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.id &&
                        "setValue" in commands && bounds != null && args != null) {
                        request.put("text",args.getFloat(AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE).toString())
                        "setValue"
                    } else null
                }
                if (command != null) return send(request.put("action", command))
            }
            return super.performAccessibilityAction(action, args)
        }
    }
    private val nodes = mutableMapOf<String,SemanticView>()
    private fun applySemantics(tree: JSONArray) {
        val stale = nodes.keys.toMutableSet()
        val scale = resources.displayMetrics.density
        for (i in 0 until tree.length()) {
            val item = tree.getJSONObject(i)
            val id = item.getString("id")
            stale.remove(id)
            val child = nodes.getOrPut(id) { SemanticView(id).also { semantics.addView(it) } }
            child.role = item.getString("role")
            child.checked = if (item.isNull("checked")) null else item.getBoolean("checked")
            child.mixed = item.getBoolean("mixed")
            child.expanded = if (item.isNull("expanded")) null else item.getBoolean("expanded")
            child.isSelected = item.optBoolean("selected")
            child.accessibilityLiveRegion = if (child.role == "status") View.ACCESSIBILITY_LIVE_REGION_POLITE
                else View.ACCESSIBILITY_LIVE_REGION_NONE
            child.clickableAction = item.getBoolean("click")
            child.focusAction = item.getBoolean("focus")
            child.secret = item.optBoolean("password")
            child.value = item.getString("value")
            child.bounds = item.optJSONArray("range")?.let { range -> FloatArray(3) { range.getDouble(it).toFloat() } }
            val actions = item.getJSONArray("actions")
            child.commands = (0 until actions.length()).map { actions.getString(it) }.toSet()
            child.isEnabled = !item.getBoolean("disabled")
            val label = item.getString("label")
            val description = item.getString("description")
            child.validationError = description.takeIf { item.optBoolean("invalid") }
            val value = if (child.role == "textbox" || child.bounds != null) "" else child.value
            child.contentDescription = listOf(label, value, if (child.validationError == null) description else "").filter { it.isNotEmpty() }.joinToString(" ")
            fun dp(key: String) = (item.getDouble(key) * scale).toInt()
            child.layoutParams = FrameLayout.LayoutParams(dp("width"), dp("height")).apply {
                leftMargin = dp("x")
                topMargin = dp("y")
                gravity = Gravity.TOP or Gravity.LEFT
            }
        }
        for (id in stale) semantics.removeView(nodes.remove(id))
    }

    // One native editor mirrors multiple logical fields. Never carry the
    // previous field's hint or an in-flight fill request into the next one.
    private var fillHint: String? = null
    private fun autofillHint(token: String): String? = when (token) {
        "name" -> "personName"
        "given-name" -> "personGivenName"
        "family-name" -> "personFamilyName"
        "username" -> "username"
        "current-password" -> "password"
        "new-password" -> "newPassword"
        "one-time-code" -> "smsOTPCode"
        "email" -> "emailAddress"
        "tel" -> "phone"
        "postal-code" -> "postalCode"
        "street-address" -> "postalAddress"
        "cc-number" -> "creditCardNumber"
        "cc-exp" -> "creditCardExpirationDate"
        "cc-exp-month" -> "creditCardExpirationMonth"
        "cc-exp-year" -> "creditCardExpirationYear"
        "cc-csc" -> "creditCardSecurityCode"
        else -> null
    }

    private var editorSession = -1
    private var syncing = false
    private var backEnabled = false
    private var backListener: Any? = null
    private var lastInsets: WindowInsets? = null
    private var pendingUrl: String? = null
    private var started = false
    private val keyboard get() = getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager

    // Mirror only the focused editor. MAUI owns layout, paint and hit testing.
    private inner class Editor : EditText(this@MauiActivity) {
        init {
            alpha = 0f
            isFocusableInTouchMode = true
            isSaveEnabled = false
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            if (Build.VERSION.SDK_INT >= 26) importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
            setSingleLine()
            setOnEditorActionListener { _, action, event ->
                // A multiline IME inserts its own newline and reports the resulting text.
                if (action == EditorInfo.IME_NULL && !isSingleLineEditor) false
                else {
                    if (event == null || event.action == KeyEvent.ACTION_DOWN) publish(true)
                    true
                }
            }
        }

        override fun onSelectionChanged(start: Int, end: Int) {
            super.onSelectionChanged(start, end)
            queueEdit()
        }

        override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) {
            super.onTextChanged(text, start, before, count)
            queueEdit()
        }

        override fun onCreateInputConnection(attrs: EditorInfo): InputConnection? {
            val connection = super.onCreateInputConnection(attrs) ?: return null
            return object : InputConnectionWrapper(connection, false) {
                override fun finishComposingText() = super.finishComposingText().also { queueEdit() }
                override fun setComposingRegion(start: Int, end: Int) =
                    super.setComposingRegion(start, end).also { queueEdit() }
                override fun setComposingText(text: CharSequence?, newCursorPosition: Int) =
                    super.setComposingText(text, newCursorPosition).also { queueEdit() }
            }
        }

        private val isSingleLineEditor get() = inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE == 0

        private var queuedSession = -1
        private fun queueEdit() {
            if (syncing || editorSession < 0 || queuedSession == editorSession) return
            val session = editorSession
            queuedSession = session
            post {
                if (queuedSession == session) {
                    queuedSession = -1
                    if (session == editorSession) publish(false)
                }
            }
        }

        fun publish(confirm: Boolean) {
            if (!currentOwner || !connected || syncing || editorSession < 0) return
            queuedSession = -1
            val body = editableText
            val a = BaseInputConnection.getComposingSpanStart(body)
            val b = BaseInputConnection.getComposingSpanEnd(body)
            val message = JSONObject().put("type", if (confirm) "confirm" else "edit").put("session", editorSession)
                .put("text", body.toString()).put("start", minOf(selectionStart, selectionEnd).coerceAtLeast(0))
                .put("end", maxOf(selectionStart, selectionEnd).coerceAtLeast(0))
            if (a >= 0 && b > a) message.put("mark", JSONArray().put(a).put(b))
            host(message.toString())
            schedule()
        }
    }

    private var darkBars: Boolean? = null

    // Target SDK 36 draws underneath transparent system bars on Android 15+.
    private fun updateBarAppearance(dark: Boolean) {
        if (Build.VERSION.SDK_INT < 35 || darkBars == dark) return
        val controller = window.insetsController ?: return
        val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        controller.setSystemBarsAppearance(if (dark) 0 else mask, mask)
        darkBars = dark
    }

    private fun updateHost(state: JSONObject) {
        state.optJSONArray("plugins")?.let { calls ->
            for (i in 0 until calls.length()) {
                MauiPluginHost.dispatch(this, calls.getJSONObject(i)) {
                    host(it.toString())
                    schedule()
                }
            }
        }
        updateBarAppearance(state.getBoolean("darkBars"))
        if (Build.VERSION.SDK_INT >= 24) {
            val icon = when (state.getString("cursor")) {
                "IBeam" -> PointerIcon.TYPE_TEXT
                "PointingHand" -> PointerIcon.TYPE_HAND
                "Crosshair" -> PointerIcon.TYPE_CROSSHAIR
                "ResizeLeftRight" -> PointerIcon.TYPE_HORIZONTAL_DOUBLE_ARROW
                "ResizeUpDown" -> PointerIcon.TYPE_VERTICAL_DOUBLE_ARROW
                else -> PointerIcon.TYPE_ARROW
            }
            view.pointerIcon = PointerIcon.getSystemIcon(this, icon)
        }
        state.optJSONArray("semantics")?.let(::applySemantics)
        setBackEnabled(state.getBoolean("back"))
        val next = state.optJSONObject("editor")
        val session = state.getInt("session")
        val previous = editorSession
        if (next == null && previous == -1) return
        syncing = true
        try {
            val hint = if (next == null) null else autofillHint(state.optString("autofill"))
            val fillChanged = previous != session || fillHint != hint
            if (Build.VERSION.SDK_INT >= 26 && fillChanged) {
                if (fillHint != null) {
                    getSystemService(android.view.autofill.AutofillManager::class.java)?.cancel()
                }
                fillHint = hint
                if (hint == null) {
                    editor.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
                    editor.setAutofillHints()
                } else {
                    editor.setAutofillHints(hint)
                    editor.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
                }
            }
            if (next == null) {
                editorSession = -1
                keyboard.hideSoftInputFromWindow(view.windowToken, 0)
                view.requestFocus()
                editor.setText("")
                return
            }
            editorSession = session
            val multiline = state.optBoolean("multiline")
            var type = when {
                state.optBoolean("password") -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
                else -> when (state.optString("keyboard")) {
                    "numeric" -> InputType.TYPE_CLASS_NUMBER
                    "decimal" -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
                    "email" -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
                    "tel" -> InputType.TYPE_CLASS_PHONE
                    "url" -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
                    else -> InputType.TYPE_CLASS_TEXT or (if (state.optBoolean("suggestions")) 0 else InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS) or
                        (if (state.optBoolean("autocorrect")) InputType.TYPE_TEXT_FLAG_AUTO_CORRECT else 0)
                }
            }
            if (type and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT && !state.optBoolean("password")) {
                if (multiline) type = type or InputType.TYPE_TEXT_FLAG_MULTI_LINE
                type = type or when (state.optString("capitalize")) {
                    "Characters" -> InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
                    "Words" -> InputType.TYPE_TEXT_FLAG_CAP_WORDS
                    "Sentences" -> InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                    else -> 0
                }
            }
            val action = when (state.optString("action")) {
                "Unspecified", "Enter" -> if (multiline) EditorInfo.IME_ACTION_NONE else EditorInfo.IME_ACTION_DONE
                "Search" -> EditorInfo.IME_ACTION_SEARCH
                "Next" -> EditorInfo.IME_ACTION_NEXT
                "Previous" -> EditorInfo.IME_ACTION_PREVIOUS
                "Go" -> EditorInfo.IME_ACTION_GO
                "Send" -> EditorInfo.IME_ACTION_SEND
                else -> EditorInfo.IME_ACTION_DONE
            } or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            val restart = previous != session || editor.inputType != type || editor.imeOptions != action
            if (restart) {
                editor.setSingleLine(!multiline)
                editor.inputType = type
                editor.imeOptions = action
                BaseInputConnection.removeComposingSpans(editor.editableText)
            }
            val text = next.getString("text")
            if (editor.text.toString() != text) editor.setText(text)
            val start = next.getInt("start").coerceIn(0, text.length)
            val end = next.getInt("end").coerceIn(start, text.length)
            if (start != editor.selectionStart || end != editor.selectionEnd) editor.setSelection(start, end)
            if (Build.VERSION.SDK_INT >= 26 && fillChanged && hint != null && editor.hasFocus()) {
                getSystemService(android.view.autofill.AutofillManager::class.java)?.notifyViewEntered(editor)
            }
            if (restart || !editor.hasFocus()) {
                editor.requestFocus()
                keyboard.restartInput(editor)
            }
            if (restart || state.optBoolean("show") || !keyboard.isActive(editor)) editor.post {
                if (currentOwner && session == editorSession) keyboard.showSoftInput(editor, 0)
            }
        } finally { syncing = false }
    }

    private fun reportSettings() {
        if (!currentOwner || !connected) return
        val config = resources.configuration
        @Suppress("DEPRECATION")
        val locale = if (Build.VERSION.SDK_INT >= 24) config.locales[0] else config.locale
        val settings = JSONObject().put("type","settings").put("mobile",true).put("ime",true)
            .put("insets",true).put("urls",true).put("memory",true)
            .put("barAppearance", Build.VERSION.SDK_INT >= 35)
            .put("accessibility",true).put("clipboard",true).put("cursor",Build.VERSION.SDK_INT >= 24).put("reader",accessibility.isEnabled)
            .put("scale", config.fontScale).put("rtl", config.layoutDirection == View.LAYOUT_DIRECTION_RTL)
            .put("locale", locale.toLanguageTag())
            .put("dark", (config.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES)
        if (Build.VERSION.SDK_INT >= 34) {
            settings.put("contrast", getSystemService(android.app.UiModeManager::class.java).contrast > 0f)
        }
        if (Build.VERSION.SDK_INT >= 26) {
            settings.put("reduce", !android.animation.ValueAnimator.areAnimatorsEnabled())
        }
        host(settings.toString())
        lastInsets?.let { reportInsets(it) }
        view.requestApplyInsets()
        schedule()
    }

    @Suppress("DEPRECATION") // WindowInsets.getInsets is unavailable below API 30.
    private fun reportInsets(insets: WindowInsets) {
        if (!connected || !currentOwner) return
        val message = JSONObject().put("type","insets")
        val density = resources.displayMetrics.density
        val origin = IntArray(2)
        view.getLocationInWindow(origin)
        val left: Int
        val right: Int
        val top: Int
        val bottom: Int
        val ime: Int
        if (Build.VERSION.SDK_INT >= 30) {
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            left = bars.left
            right = bars.right
            top = bars.top
            bottom = bars.bottom
            ime = insets.getInsets(WindowInsets.Type.ime()).bottom
        } else {
            left = insets.systemWindowInsetLeft
            right = insets.systemWindowInsetRight
            top = insets.systemWindowInsetTop
            bottom = minOf(insets.systemWindowInsetBottom, insets.stableInsetBottom)
            ime = if (insets.systemWindowInsetBottom > bottom) insets.systemWindowInsetBottom else 0
        }
        val below = (window.decorView.height - view.height - origin[1]).coerceAtLeast(0)
        val after = (window.decorView.width - view.width - origin[0]).coerceAtLeast(0)
        host(message.put("left", (left-origin[0]).coerceAtLeast(0)/density)
            .put("right", (right-after).coerceAtLeast(0)/density)
            .put("top", (top-origin[1]).coerceAtLeast(0)/density)
            .put("bottom", (bottom-below).coerceAtLeast(0)/density)
            .put("ime", (ime-below).coerceAtLeast(0)/density).toString())
    }

    @android.annotation.TargetApi(34)
    private fun animatedBack(): android.window.OnBackInvokedCallback =
        object : android.window.OnBackAnimationCallback {
            override fun onBackStarted(event: android.window.BackEvent) = sendBack("start", event)
            override fun onBackProgressed(event: android.window.BackEvent) = sendBack("progress", event)
            override fun onBackCancelled() = sendBack("cancel", null)
            override fun onBackInvoked() = performBack()
            private fun sendBack(phase: String, event: android.window.BackEvent?) {
                if (!currentOwner || !connected || !backEnabled) return
                val message = JSONObject().put("type", "back").put("phase", phase)
                if (event != null) {
                    val density = resources.displayMetrics.density
                    val origin = IntArray(2)
                    view.getLocationOnScreen(origin)
                    message.put("x", (event.touchX - origin[0]) / density)
                        .put("y", (event.touchY - origin[1]) / density).put("progress", event.progress)
                }
                host(message.toString())
                schedule()
            }
        }

    private fun setBackEnabled(enabled: Boolean) {
        if (enabled == backEnabled) return
        backEnabled = enabled
        if (Build.VERSION.SDK_INT >= 33) {
            if (enabled) {
                val listener = if (Build.VERSION.SDK_INT >= 34) animatedBack() else android.window.OnBackInvokedCallback { performBack() }
                onBackInvokedDispatcher.registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, listener)
                backListener = listener
            } else {
                onBackInvokedDispatcher.unregisterOnBackInvokedCallback(backListener as android.window.OnBackInvokedCallback)
                backListener = null
            }
        }
    }

    private fun performBack() {
        if (currentOwner && connected) {
            host(JSONObject().put("type","back").toString())
            schedule()
        }
    }

    @Deprecated("For API levels before 33")
    @Suppress("DEPRECATION") // Delegate to Activity when the app does not intercept back.
    override fun onBackPressed() {
        if (backEnabled && currentOwner && connected) performBack() else super.onBackPressed()
    }

    override fun onConfigurationChanged(configuration: Configuration) {
        super.onConfigurationChanged(configuration)
        reportSettings()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (currentOwner && connected && level != android.content.ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) lifecycle(6)
    }

    private fun deliverUrl() {
        if (!currentOwner || !connected) return
        pendingUrl?.let { host(JSONObject().put("type","url").put("url",it).toString()) }
        pendingUrl = null
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        pendingUrl = intent.dataString
        deliverUrl()
    }

    private fun sendKey(name: String, down: Boolean, event: KeyEvent? = null) {
        val code = event?.unicodeChar ?: 0
        val message = JSONObject().put("type","key").put("key",name).put("down",down)
            .put("ctrl",event?.isCtrlPressed == true).put("alt",event?.isAltPressed == true)
            .put("shift",event?.isShiftPressed == true).put("meta",event?.isMetaPressed == true)
            .put("repeat",(event?.repeatCount ?: 0)>0)
        if (code > 31 && Character.isValidCodePoint(code)) message.put("text",String(Character.toChars(code)))
        host(message.toString())
        schedule()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (!currentOwner || !resumed || !connected ||
            event.action !in KeyEvent.ACTION_DOWN..KeyEvent.ACTION_UP) return super.dispatchKeyEvent(event)
        if (editorSession >= 0) {
            if (event.keyCode != KeyEvent.KEYCODE_TAB && event.keyCode != KeyEvent.KEYCODE_ENTER &&
                event.keyCode != KeyEvent.KEYCODE_NUMPAD_ENTER) return super.dispatchKeyEvent(event)
            if (BaseInputConnection.getComposingSpanStart(editor.editableText) >= 0) return super.dispatchKeyEvent(event)
            if (event.action == KeyEvent.ACTION_DOWN) editor.publish(false)
        }
        val key = when(event.keyCode) {
            KeyEvent.KEYCODE_DPAD_LEFT -> "left"
            KeyEvent.KEYCODE_DPAD_RIGHT -> "right"
            KeyEvent.KEYCODE_DPAD_UP -> "up"
            KeyEvent.KEYCODE_DPAD_DOWN -> "down"
            KeyEvent.KEYCODE_TAB -> "tab"
            KeyEvent.KEYCODE_ESCAPE -> "escape"
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_DPAD_CENTER -> "enter"
            KeyEvent.KEYCODE_SPACE -> "space"
            KeyEvent.KEYCODE_DEL -> "backspace"
            KeyEvent.KEYCODE_FORWARD_DEL -> "delete"
            else -> if (event.unicodeChar > 31 && Character.isValidCodePoint(event.unicodeChar)) String(Character.toChars(event.unicodeChar)).lowercase()
                else return super.dispatchKeyEvent(event)
        }
        sendKey(key, event.action == KeyEvent.ACTION_DOWN, event)
        return true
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
            if (editShortcut(key.code)) { schedule(); return true }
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
            if (editShortcut(key.code)) { schedule(); return true }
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
            host(null)?.let { updateHost(JSONObject(it)) }
            if (command != 0) {
                transferClipboard(command)
                schedule()
            }
        }
    }
    override fun surfaceCreated(holder: SurfaceHolder) {}
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val current = ++generation
        view.post {
            if (!currentOwner || current != generation || !holder.surface.isValid || width <= 0 || height <= 0) return@post
            connected = connect(holder.surface, width, height, resources.displayMetrics.density)
            check(connected) { "Could not attach MAUI to the Android surface" }
            reportSettings()
            deliverUrl()
            lifecycle(if (hasWindowFocus()) 7 else 8)
            if (started) lifecycle(4)
            lifecycle(if (resumed) 1 else 0)
            schedule()
        }
    }
    override fun surfaceDestroyed(holder: SurfaceHolder) {
        generation++
        connected = false
        if (currentOwner) lifecycle(2)
    }
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (currentOwner && connected) {
            lifecycle(if (hasFocus) 7 else 8)
            schedule()
        }
    }
    override fun onStart() {
        super.onStart()
        started = true
        if (Build.VERSION.SDK_INT >= 26) {
            contentResolver.registerContentObserver(android.provider.Settings.Global.getUriFor(
                android.provider.Settings.Global.ANIMATOR_DURATION_SCALE), false, motionChanged)
        }
        if (Build.VERSION.SDK_INT >= 34) {
            val manager = getSystemService(android.app.UiModeManager::class.java)
            val listener = android.app.UiModeManager.ContrastChangeListener { reportSettings() }
            manager.addContrastChangeListener(mainExecutor, listener)
            removeContrastListener = { manager.removeContrastChangeListener(listener) }
        }
        if (currentOwner && connected) lifecycle(4)
    }
    override fun onStop() {
        started = false
        if (Build.VERSION.SDK_INT >= 26) contentResolver.unregisterContentObserver(motionChanged)
        removeContrastListener?.invoke()
        removeContrastListener = null
        if (currentOwner) lifecycle(5)
        super.onStop()
    }
    override fun onResume() {
        super.onResume()
        resumed = true
        reportSettings()
        view.post { if (currentOwner && resumed) { lifecycle(1); schedule() } }
    }
    override fun onPause() {
        resumed = false
        if (currentOwner) lifecycle(0)
        super.onPause()
    }
    override fun onDestroy() {
        accessibility.removeAccessibilityStateChangeListener(readerChanged)
        generation++
        choreographer.removeFrameCallback(this)
        view.holder.removeCallback(this)
        destroyed = true
        setBackEnabled(false)
        if (owner == nextOwner) {
            lifecycle(2)
            host(JSONObject().put("type","pluginDisconnect").toString())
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
