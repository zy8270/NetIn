package io.netin.host

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.view.*
import android.view.inputmethod.EditorInfo
import android.webkit.*
import android.widget.Button
import android.widget.LinearLayout
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import okhttp3.*
import okio.ByteString.Companion.toByteString
import org.json.JSONObject

/** Only this process' WebView is shared. No JS bridge or panel cookies. */
class BrowserActivity : Activity() {
    private lateinit var view: WebView
    private var socket: WebSocket? = null
    private val sender = Executors.newSingleThreadExecutor()
    private val busy = AtomicBoolean(false)
    @Volatile private var ranges = emptyList<String>()
    private val client = OkHttpClient.Builder().proxy(java.net.Proxy.NO_PROXY).build()

    private fun numeric(s: String): Long? {
        val parts = s.split('.')
        if (parts.size != 4) return null
        var value = 0L
        for (part in parts) {
            val num = part.toIntOrNull() ?: return null
            if (num !in 0..255 || num.toString() != part) return null
            value = value * 256 + num
        }
        return value
    }

    private fun permitted(u: Uri): Boolean {
        if (u.scheme != "https" && u.scheme != "http") return false
        val addr = numeric(u.host ?: return false) ?: return false
        return ranges.any {
            val mask = 32 - it.substringAfter('/').toInt()
            (addr shr mask) == ((numeric(it.substringBefore('/')) ?: return@any false) shr mask)
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val key = intent.getStringExtra("key") ?: return finish()
        if (!profileReady) {
            WebView.setDataDirectorySuffix("remote")
            profileReady = true
        }
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        view = WebView(this)
        view.setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowContentAccess = false
            allowFileAccess = false
            setSupportMultipleWindows(false)
        }
        view.webViewClient =
            object : WebViewClient() {
                override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest) =
                    !permitted(r.url)

                override fun shouldInterceptRequest(
                    v: WebView,
                    r: WebResourceRequest,
                ): WebResourceResponse? {
                    if (permitted(r.url)) return null
                    return WebResourceResponse(
                        "text/plain",
                        "UTF-8",
                        403,
                        "Forbidden",
                        emptyMap(),
                        null,
                    )
                }
            }
        val layout =
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setOnApplyWindowInsetsListener { v, ins ->
                    @Suppress("DEPRECATION")
                    v.setPadding(0, ins.systemWindowInsetTop, 0, ins.systemWindowInsetBottom)
                    ins
                }
                addView(
                    Button(context).apply {
                        text = "远程浏览器共享中 · 点此结束"
                        setOnClickListener { finish() }
                    }
                )
                addView(view, LinearLayout.LayoutParams(-1, 0, 1f))
            }
        setContentView(layout)
        socket =
            client.newWebSocket(
                Request.Builder()
                    .url("ws://127.0.0.1:17787/device")
                    .header("X-Device", key)
                    .build(),
                object : WebSocketListener() {
                    override fun onMessage(webSocket: WebSocket, text: String) {
                        runOnUiThread { if (!isFinishing) runCatching { handle(JSONObject(text)) } }
                    }

                    override fun onFailure(
                        webSocket: WebSocket,
                        t: Throwable,
                        response: Response?,
                    ) {
                        runOnUiThread { finish() }
                    }

                    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                        runOnUiThread { finish() }
                    }
                },
            )
        view.post(pump)
    }

    private val pump =
        object : Runnable {
            override fun run() {
                if (isFinishing) return
                view.postDelayed(this, 180)
                if (
                    ranges.isEmpty() ||
                        view.width == 0 ||
                        view.height == 0 ||
                        (socket?.queueSize() ?: 1) > 0 ||
                        !busy.compareAndSet(false, true)
                )
                    return
                val ratio = minOf(1f, 960f / view.width, 1600f / view.height)
                val bitmap =
                    Bitmap.createBitmap(
                        (view.width * ratio).toInt().coerceAtLeast(1),
                        (view.height * ratio).toInt().coerceAtLeast(1),
                        Bitmap.Config.ARGB_8888,
                    )
                view.draw(Canvas(bitmap).apply { scale(ratio, ratio) })
                sender.execute {
                    try {
                        val bytes = ByteArrayOutputStream()
                        bitmap.compress(Bitmap.CompressFormat.JPEG, 75, bytes)
                        socket?.send(bytes.toByteArray().toByteString())
                    } finally {
                        bitmap.recycle()
                        busy.set(false)
                    }
                }
            }
        }

    private fun handle(msg: JSONObject) {
        when (msg.getString("op")) {
            "open" -> {
                val arr = msg.getJSONArray("networks")
                ranges = List(arr.length()) { arr.getString(it) }
                val uri = Uri.parse(msg.getString("url"))
                if (permitted(uri)) view.loadUrl(uri.toString())
            }
            "tap" -> {
                val t = SystemClock.uptimeMillis()
                for (action in intArrayOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                    val e =
                        MotionEvent.obtain(
                            t,
                            SystemClock.uptimeMillis(),
                            action,
                            msg.getDouble("x").toFloat() * view.width,
                            msg.getDouble("y").toFloat() * view.height,
                            0,
                        )
                    view.dispatchTouchEvent(e)
                    e.recycle()
                }
            }
            "text" ->
                view.onCreateInputConnection(EditorInfo())?.commitText(msg.getString("value"), 1)
            "enter",
            "erase" -> {
                val key =
                    if (msg.getString("op") == "enter") KeyEvent.KEYCODE_ENTER
                    else KeyEvent.KEYCODE_DEL
                view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, key))
                view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, key))
            }
            "scroll" -> view.scrollBy(0, msg.getInt("dy"))
            "back" -> if (view.canGoBack()) view.goBack()
            "reload" -> view.reload()
            "reset" -> finish()
        }
    }

    override fun onStop() {
        super.onStop()
        finish()
    }

    override fun onDestroy() {
        socket?.cancel()
        socket = null
        if (::view.isInitialized) {
            view.removeCallbacks(pump)
            view.stopLoading()
            view.clearHistory()
            view.clearCache(true)
            CookieManager.getInstance().removeAllCookies(null)
            WebStorage.getInstance().deleteAllData()
            view.destroy()
        }
        sender.shutdown()
        super.onDestroy()
    }

    companion object {
        private var profileReady = false
    }
}
