package io.netin.host

import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.webkit.*
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

class MainActivity : ComponentActivity() {
    private var panel: WebView? = null
    private var showHost by mutableStateOf(false)
    private var resumed by mutableIntStateOf(0)
    private val storage =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            panel?.reload()
        }
    private val settingsResult =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
            panel?.reload()
        }

    override fun onResume() {
        super.onResume()
        resumed++
    }

    private fun storagePermission() {
        if (Build.VERSION.SDK_INT >= 30) {
            runCatching {
                    settingsResult.launch(
                        Intent(
                            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                            Uri.parse("package:$packageName"),
                        )
                    )
                }
                .onFailure {
                    runCatching {
                            settingsResult.launch(
                                Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
                            )
                        }
                        .onFailure { appDetails() }
                }
        } else if (Share.canManage()) appDetails()
        else
            storage.launch(
                arrayOf(
                    android.Manifest.permission.READ_EXTERNAL_STORAGE,
                    android.Manifest.permission.WRITE_EXTERNAL_STORAGE,
                )
            )
    }

    private fun appDetails() {
        runCatching {
                settingsResult.launch(
                    Intent(
                        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.parse("package:$packageName"),
                    )
                )
            }
            .onFailure { hint("请在系统应用管理中打开 NetIn 权限") }
    }

    @Composable
    private fun hostDialog() {
        val prefs = Host.prefs(this)
        var boot by remember { mutableStateOf(prefs.getBoolean("boot", false)) }
        var awake by remember { mutableStateOf(prefs.getBoolean("awake", false)) }
        val addresses = remember(resumed) { Share.addresses() }
        val unrestricted =
            remember(resumed) {
                getSystemService(PowerManager::class.java)
                    .isIgnoringBatteryOptimizations(packageName)
            }
        AlertDialog(
            onDismissRequest = { showHost = false },
            title = { Text("主机与后台运行") },
            text = {
                Column(
                    Modifier.verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SelectionContainer {
                        Text(
                            "本机面板\n${Host.root}\n\n局域网候选地址（需在设置中启用）\n" +
                                addresses
                                    .joinToString("\n") { "https://$it:17791" }
                                    .ifEmpty { "未连接局域网" }
                        )
                    }
                    Text("实际监听状态、证书指纹和公网地址见登录后的概览。")
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("解锁后开机自启", Modifier.weight(1f))
                        Switch(
                            boot,
                            {
                                boot = it
                                prefs.edit().putBoolean("boot", it).apply()
                            },
                        )
                    }
                    Text("先创建管理员账号。部分工控机需在厂商设置中允许自启动。", style = MaterialTheme.typography.bodySmall)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("熄屏时保持 CPU 唤醒", Modifier.weight(1f))
                        Switch(
                            awake,
                            {
                                awake = it
                                prefs.edit().putBoolean("awake", it).apply()
                                Host.request(this@MainActivity, "update")
                            },
                        )
                    }
                    Text("建议接电使用。此选项会增加功耗，停止服务后自动释放。", style = MaterialTheme.typography.bodySmall)
                    TextButton(
                        onClick = {
                            runCatching {
                                    startActivity(
                                        Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                                    )
                                }
                                .onFailure { appDetails() }
                        }
                    ) {
                        Text(if (unrestricted) "电池优化已豁免" else "查看系统电池优化设置")
                    }
                    TextButton(onClick = { storagePermission() }) {
                        Text(if (Share.canManage()) "管理文件访问授权" else "允许管理所有文件")
                    }
                }
            },
            confirmButton = { TextButton(onClick = { showHost = false }) { Text("完成") } },
            dismissButton = {
                TextButton(
                    onClick = {
                        showHost = false
                        stopService(Intent(this@MainActivity, HostService::class.java))
                    }
                ) {
                    Text("停止服务")
                }
            },
        )
    }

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
                if (showHost) hostDialog()
                Scaffold(
                    topBar = {
                        TopAppBar(
                            title = {
                                BoxWithConstraints {
                                    val compact = maxWidth < 96.dp
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Image(
                                            painterResource(R.drawable.ic_netin),
                                            contentDescription = if (compact) "NetIn" else null,
                                            modifier = Modifier.size(28.dp),
                                        )
                                        if (!compact) {
                                            Spacer(Modifier.width(8.dp))
                                            Text("NetIn", maxLines = 1)
                                        }
                                    }
                                }
                            },
                            actions = {
                                TextButton(onClick = { showHost = true }) { Text("主机") }
                                TextButton(
                                    onClick = {
                                        panel?.evaluateJavascript("location.hash='settings'", null)
                                    }
                                ) {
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
            settings.userAgentString = settings.userAgentString + " NetInHost/1"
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
                            "storage" -> storagePermission()
                            "host" -> showHost = true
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
