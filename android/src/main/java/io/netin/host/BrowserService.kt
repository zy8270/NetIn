package io.netin.host

import android.annotation.SuppressLint
import android.app.Presentation
import android.app.Service
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.net.Uri
import android.os.*
import android.view.*
import android.view.inputmethod.EditorInfo
import android.webkit.*
import androidx.webkit.ProcessGlobalConfig
import androidx.webkit.WebViewFeature
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import okhttp3.*
import okio.ByteString.Companion.toByteString
import org.json.JSONObject

/** Only a dedicated WebView is rendered. No capture of the phone or other apps. */
class BrowserService : Service() {
    private lateinit var view: WebView
    private var presentation: Presentation? = null
    private var display: VirtualDisplay? = null
    private var surface: ImageReader? = null
    private val main = Handler(Looper.getMainLooper())
    private var active = false
    @Volatile private var socket: WebSocket? = null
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

    override fun onBind(intent: Intent): IBinder? {
        val key = intent.getStringExtra("key") ?: return null
        active = true
        socket =
            client.newWebSocket(
                Request.Builder()
                    .url("ws://127.0.0.1:17787/device")
                    .header("X-Device", key)
                    .build(),
                object : WebSocketListener() {
                    override fun onMessage(webSocket: WebSocket, text: String) {
                        main.post {
                            if (!active || webSocket !== socket) return@post
                            runCatching {
                                    val msg = JSONObject(text)
                                    if (msg.optString("op") == "reset") {
                                        releaseView()
                                        return@post
                                    }
                                    if (!::view.isInitialized) {
                                        if (msg.optString("op") != "open") return@post
                                        createView()
                                    }
                                    handle(msg)
                                }
                                .onFailure { socket?.send("无法创建独立浏览器，请检查系统 WebView 或重试") }
                        }
                    }

                    override fun onFailure(
                        webSocket: WebSocket,
                        t: Throwable,
                        response: Response?,
                    ) {
                        main.post { if (webSocket === socket) releaseView() }
                    }

                    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                        main.post { if (webSocket === socket) releaseView() }
                    }
                },
            )
        return Binder()
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun createView() {
        if (!started) {
            if (Build.VERSION.SDK_INT >= 28) {
                WebView.setDataDirectorySuffix("remote")
                isolated = true
            } else if (
                WebViewFeature.isStartupFeatureSupported(
                    this,
                    WebViewFeature.STARTUP_FEATURE_SET_DATA_DIRECTORY_SUFFIX,
                )
            ) {
                ProcessGlobalConfig.apply(
                    ProcessGlobalConfig().setDataDirectorySuffix(this, "remote")
                )
                isolated = true
            }
            started = true
        }
        // The display is private to this application and never mirrors the system display.
        val reader = ImageReader.newInstance(864, 1296, PixelFormat.RGBA_8888, 2)
        surface = reader
        reader.setOnImageAvailableListener({ it.acquireLatestImage()?.close() }, main)
        val virtual =
            requireNotNull(
                getSystemService(DisplayManager::class.java)
                    .createVirtualDisplay(
                        "NetIn Web",
                        864,
                        1296,
                        240,
                        reader.surface,
                        DisplayManager.VIRTUAL_DISPLAY_FLAG_OWN_CONTENT_ONLY or
                            DisplayManager.VIRTUAL_DISPLAY_FLAG_PRESENTATION,
                    )
            )
        display = virtual
        val screen = Presentation(this, virtual.display)
        // A service has no Activity token. Older Presentation implementations
        // default to an application window even on an app-owned private display.
        screen.window?.setType(WindowManager.LayoutParams.TYPE_PRIVATE_PRESENTATION)
        presentation = screen
        val web = WebView(screen.context)
        if (!isolated) CookieManager.getInstance().setAcceptCookie(false)
        web.setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = isolated
            if (!isolated) cacheMode = WebSettings.LOAD_NO_CACHE
            allowContentAccess = false
            allowFileAccess = false
            setSupportMultipleWindows(false)
        }
        web.webViewClient =
            object : WebViewClient() {
                override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                    val blocked = !permitted(r.url)
                    if (blocked && r.isForMainFrame) socket?.send("跳转已阻止，仅允许授权网段内的 HTTP 或 HTTPS 地址")
                    return blocked
                }

                override fun shouldInterceptRequest(
                    v: WebView,
                    r: WebResourceRequest,
                ): WebResourceResponse? =
                    if (permitted(r.url)) null
                    else
                        WebResourceResponse(
                            "text/plain",
                            "UTF-8",
                            403,
                            "Forbidden",
                            emptyMap(),
                            null,
                        )

                override fun onReceivedError(
                    v: WebView,
                    r: WebResourceRequest,
                    error: WebResourceError,
                ) {
                    if (r.isForMainFrame)
                        socket?.send("安卓主机无法打开目标网页（错误 ${error.errorCode}），请检查地址、端口和网络")
                }

                override fun onReceivedSslError(
                    v: WebView,
                    s: SslErrorHandler,
                    error: android.net.http.SslError,
                ) {
                    s.cancel()
                    socket?.send("目标网站证书未通过验证，请检查主机时间和证书")
                }
            }
        try {
            screen.setContentView(web)
            screen.show()
        } catch (error: RuntimeException) {
            (web.parent as? ViewGroup)?.removeView(web)
            web.destroy()
            display?.release()
            reader.setOnImageAvailableListener(null, null)
            reader.close()
            display = null
            presentation = null
            surface = null
            throw error
        }
        view = web
        web.post(pump)
    }

    private val pump =
        object : Runnable {
            override fun run() {
                if (!active) return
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
                if (permitted(uri)) view.loadUrl(uri.toString()) else socket?.send("目标不在授权网段")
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
        }
    }

    private fun releaseView() {
        if (!active) return
        active = false
        socket?.cancel()
        socket = null
        ranges = emptyList()
        if (::view.isInitialized) {
            view.removeCallbacks(pump)
            view.stopLoading()
            view.clearHistory()
            if (isolated) {
                view.clearCache(true)
                CookieManager.getInstance().removeAllCookies(null)
                WebStorage.getInstance().deleteAllData()
            }
        }
        presentation?.dismiss()
        if (::view.isInitialized) {
            (view.parent as? ViewGroup)?.removeView(view)
            view.destroy()
        }
        display?.release()
        surface?.setOnImageAvailableListener(null, null)
        surface?.close()
    }

    override fun onUnbind(intent: Intent): Boolean {
        releaseView()
        return false
    }

    override fun onDestroy() {
        releaseView()
        sender.shutdown()
        super.onDestroy()
    }

    companion object {
        private var started = false
        private var isolated = false
    }
}
