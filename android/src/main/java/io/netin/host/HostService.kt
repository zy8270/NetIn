package io.netin.host

import android.app.*
import android.content.Context
import android.content.Intent
import android.os.IBinder
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Base64
import java.io.File
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

object Native {
    init {
        System.loadLibrary("netin")
    }

    @JvmStatic
    external fun start(
        dir: String,
        files: String,
        bin: String,
        key: ByteArray,
        setup: String,
        device: String,
    ): Boolean

    @JvmStatic external fun stop()
}

private fun random() = ByteArray(32).also { SecureRandom().nextBytes(it) }

private fun secret() =
    Base64.encodeToString(random(), Base64.NO_WRAP or Base64.URL_SAFE or Base64.NO_PADDING)

private fun Context.storageKey(): ByteArray {
    val alias = "netin-config"
    val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    val wrapping =
        ks.getKey(alias, null) as? SecretKey
            ?: KeyGenerator.getInstance("AES", "AndroidKeyStore").run {
                init(
                    KeyGenParameterSpec.Builder(
                            alias,
                            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                        )
                        .setBlockModes("GCM")
                        .setEncryptionPaddings("NoPadding")
                        .setKeySize(256)
                        .build()
                )
                generateKey()
            }
    val file = AtomicFile(File(noBackupFilesDir, "vault"))
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    if (file.baseFile.exists()) {
        val bytes = file.readFully()
        cipher.init(Cipher.DECRYPT_MODE, wrapping, GCMParameterSpec(128, bytes, 0, 12))
        return cipher.doFinal(bytes, 12, bytes.size - 12)
    }
    cipher.init(Cipher.ENCRYPT_MODE, wrapping)
    val raw = random()
    val data = cipher.iv + cipher.doFinal(raw)
    val out = file.startWrite()
    try {
        out.write(data)
        file.finishWrite(out)
    } catch (e: Exception) {
        file.failWrite(out)
        throw e
    }
    return raw
}

data class HostState(val label: String, val url: String? = null, val generation: Long = 0)

object Host {
    const val root = "http://127.0.0.1:17787/"
    val state = MutableStateFlow(HostState("正在启动"))
    val bridgeKey = secret()
    val setupKey = secret()
    val gate = Mutex()

    fun request(ctx: Context, action: String) {
        ctx.startForegroundService(Intent(ctx, HostService::class.java).setAction(action))
    }
}

class HostService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var ready = false
    private var generation = 0L

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel("host", "内网访问服务", NotificationManager.IMPORTANCE_LOW)
        )
        val open =
            PendingIntent.getActivity(
                this,
                0,
                Intent(this, MainActivity::class.java),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        val stop =
            PendingIntent.getService(
                this,
                1,
                Intent(this, HostService::class.java).setAction("stop"),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        startForeground(
            100,
            Notification.Builder(this, "host")
                .setContentTitle("NetIn · 内网主机")
                .setContentText("点击管理 Web 服务和远程访问")
                .setSmallIcon(R.drawable.ic_netin)
                .setContentIntent(open)
                .setOngoing(true)
                .addAction(Notification.Action.Builder(null, "停止服务", stop).build())
                .build(),
        )
        Share.init(applicationContext)
        scope.launch {
            var misses = 0
            while (isActive) {
                delay(15_000)
                Host.gate.withLock {
                    if (ready && !healthy()) {
                        if (++misses >= 2) {
                            restart()
                            misses = 0
                        }
                    } else misses = 0
                }
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        if (intent?.action == "stop") {
            stopSelf()
            return START_NOT_STICKY
        }
        scope.launch {
            Host.gate.withLock {
                if (intent?.action == "restart" || !ready || !healthy()) restart()
            }
        }
        return START_NOT_STICKY
    }

    private fun healthy(): Boolean =
        runCatching {
                val http =
                    URL(Host.root + "healthz").openConnection(Proxy.NO_PROXY) as HttpURLConnection
                try {
                    http.connectTimeout = 900
                    http.readTimeout = 1200
                    http.instanceFollowRedirects = false
                    http.useCaches = false
                    http.responseCode == 200 &&
                        http.inputStream.bufferedReader().use { it.readLine() } == "netin-ok"
                } finally {
                    http.disconnect()
                }
            }
            .getOrDefault(false)

    private suspend fun restart() {
        ready = false
        Host.state.value = HostState("正在检查 Web 服务")
        val dir = File(noBackupFilesDir, "private")
        val files = File(getExternalFilesDir(null) ?: filesDir, "Shared")
        try {
            repeat(2) {
                val key = storageKey()
                val started =
                    try {
                        Native.start(
                            dir.path,
                            files.path,
                            applicationInfo.nativeLibraryDir,
                            key,
                            Host.setupKey,
                            Host.bridgeKey,
                        )
                    } finally {
                        key.fill(0)
                    }
                if (started)
                    repeat(12) {
                        delay(250)
                        if (healthy()) {
                            val url =
                                if (File(dir, "netin.bin").exists()) Host.root
                                else Host.root + "#setup=" + Host.setupKey
                            ready = true
                            Host.state.value = HostState("服务运行中", url, ++generation)
                            return
                        }
                    }
                Native.stop()
            }
            Host.state.value = HostState("Web 启动失败，请检查 17787–17790 端口和存储权限")
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Host.state.value = HostState("内核不可用，请检查安装包和本机密钥")
        }
    }

    override fun onDestroy() {
        scope.cancel()
        runBlocking { Host.gate.withLock { runCatching { Native.stop() } } }
        Host.state.value = HostState("已停止，点击重启 Web 可重新开启")
        super.onDestroy()
    }
}
