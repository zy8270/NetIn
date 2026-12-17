package io.netin.host

import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.webkit.*
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

class MainActivity : ComponentActivity() {
    private var panel: WebView? = null
    private var picker: ValueCallback<Array<Uri>>? = null
    private val pick =
        registerForActivityResult(ActivityResultContracts.GetMultipleContents()) {
            picker?.onReceiveValue(it.toTypedArray())
            picker = null
        }
    private val notifications =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Share.init(this)
        enableEdgeToEdge()
        if (Build.VERSION.SDK_INT >= 33)
            notifications.launch(android.Manifest.permission.POST_NOTIFICATIONS)
        Host.request(this, "start")
        setContent {
            val state by Host.state.collectAsState()
            val folder =
                rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri
                    ->
                    if (uri != null)
                        runCatching {
                                Share.select(uri)
                                panel?.reload()
                            }
                            .onFailure { hint("此文件夹无法共享") }
                }
            MaterialTheme(colorScheme = lightColorScheme(primary = Color(0xff006b60))) {
                Scaffold(
                    topBar = {
                        TopAppBar(
                            title = { Text("NetIn") },
                            actions = {
                                TextButton(onClick = { panel?.loadUrl(Host.root + "#settings") }) {
                                    Icon(Icons.Default.Settings, null)
                                    Spacer(Modifier.width(4.dp))
                                    Text("设置")
                                }
                                TextButton(
                                    onClick = { Host.request(this@MainActivity, "restart") }
                                ) {
                                    Icon(Icons.Default.Refresh, null)
                                    Spacer(Modifier.width(4.dp))
                                    Text("重启 Web")
                                }
                            },
                        )
                    }
                ) { padding ->
                    Box(
                        Modifier.padding(padding).fillMaxSize().imePadding(),
                        contentAlignment = Alignment.Center,
                    ) {
                        val start = state.url
                        if (start == null) Text(state.label)
                        else
                            key(state.generation) {
                                AndroidView(
                                    modifier = Modifier.fillMaxSize(),
                                    factory = {
                                        makeView(start) { folder.launch(null) }.also { panel = it }
                                    },
                                    onRelease = {
                                        if (panel === it) panel = null
                                        it.destroy()
                                    },
                                )
                            }
                    }
                }
            }
            BackHandler(enabled = state.url != null) {
                val w = panel
                if (w?.canGoBack() == true) w.goBack() else moveTaskToBack(true)
            }
        }
    }

    private fun hint(s: String) = Toast.makeText(this, s, Toast.LENGTH_SHORT).show()

    @SuppressLint("SetJavaScriptEnabled")
    private fun makeView(start: String, share: () -> Unit) =
        WebView(this).apply {
            settings.javaScriptEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            settings.domStorageEnabled = false
            CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)
            webViewClient =
                object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(
                        view: WebView,
                        r: WebResourceRequest,
                    ): Boolean {
                        val u = r.url
                        if (u.scheme == "http" && u.host == "127.0.0.1" && u.port == 17787)
                            return false
                        if (!r.isForMainFrame || !r.hasGesture() || u.scheme != "netin") return true
                        when (u.host) {
                            "termux" ->
                                packageManager.getLaunchIntentForPackage("com.termux")?.let {
                                    startActivity(it)
                                } ?: hint("请先安装 Termux")
                            "browser" ->
                                startActivity(
                                    Intent(this@MainActivity, BrowserActivity::class.java)
                                        .putExtra("key", Host.bridgeKey)
                                )
                            "folder" -> share()
                            "revoke" -> {
                                Share.select(null)
                                view.reload()
                            }
                        }
                        return true
                    }
                }
            webChromeClient =
                object : WebChromeClient() {
                    override fun onShowFileChooser(
                        view: WebView,
                        callback: ValueCallback<Array<Uri>>,
                        params: FileChooserParams,
                    ): Boolean {
                        picker?.onReceiveValue(null)
                        picker = callback
                        pick.launch("*/*")
                        return true
                    }
                }
            loadUrl(start)
        }
}
