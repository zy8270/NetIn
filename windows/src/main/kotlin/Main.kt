import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.*
import io.netin.brand.Res
import io.netin.brand.netin
import java.util.Base64
import kotlinx.coroutines.*
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.skia.Image

fun main() = application {
    var current by remember { mutableStateOf<Panel?>(null) }
    val scope = rememberCoroutineScope()
    val logo = painterResource(Res.drawable.netin)
    Window(
        title = "NetIn · 内网连接",
        icon = logo,
        state = rememberWindowState(width = 475.dp, height = 685.dp),
        onCloseRequest = {
            current?.stop()
            exitApplication()
        },
    ) {
        var site by remember { mutableStateOf("") }
        var user by remember { mutableStateOf("") }
        var pass by remember { mutableStateOf("") }
        var code by remember { mutableStateOf("") }
        var image by remember { mutableStateOf<String?>(null) }
        var routes by remember { mutableStateOf(emptyList<String>()) }
        var info by remember { mutableStateOf("填写安卓主机的 HTTPS 面板地址") }
        var busy by remember { mutableStateOf(false) }
        val primary = Color(0xff096d5e)
        val running = routes.isNotEmpty()
        fun disconnect(reason: String) {
            val panel = current
            panel?.stop()
            current = null
            routes = emptyList()
            info = reason
            scope.launch(Dispatchers.IO) { panel?.close() }
        }
        LaunchedEffect(running) {
            if (running)
                while (isActive) {
                    delay(12000)
                    val saved = current ?: break
                    val alive =
                        withContext(Dispatchers.IO) {
                            runCatching { saved.alive(routes) }.getOrDefault(false)
                        }
                    if (current === saved && !alive) {
                        disconnect("连接已失效，已移除虚拟网卡")
                        break
                    }
                }
        }
        MaterialTheme(colorScheme = lightColorScheme(primary = primary)) {
            Column(
                Modifier.fillMaxSize().background(Color(0xfff5f8f7)).padding(34.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Image(logo, contentDescription = null, modifier = Modifier.size(38.dp))
                    Text("NetIn", fontSize = 32.sp, color = primary, fontWeight = FontWeight.Bold)
                }
                Text(
                    if (running) "已启用内网路由" else "连接安卓主机",
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Medium,
                )
                Text(info, color = Color(0xff48625d), fontSize = 14.sp)
                if (running) {
                    Text(site)
                    Text("允许访问的私有网段")
                    Text(routes.joinToString("   "), fontWeight = FontWeight.Bold)
                    Text("仅这些网段的 TCP 和 UDP 使用虚拟网卡。退出后恢复本地路由。")
                    Button(onClick = { disconnect("已断开连接") }) { Text("断开") }
                } else {
                    OutlinedTextField(
                        site,
                        {
                            site = it
                            image = null
                        },
                        singleLine = true,
                        enabled = !busy,
                        label = { Text("面板地址") },
                        placeholder = { Text("https://panel.example.com") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        user,
                        { user = it },
                        singleLine = true,
                        enabled = !busy,
                        label = { Text("账号") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        pass,
                        { pass = it },
                        singleLine = true,
                        enabled = !busy,
                        label = { Text("密码") },
                        visualTransformation = PasswordVisualTransformation(),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    image?.let { data ->
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            OutlinedTextField(
                                code,
                                { code = it },
                                singleLine = true,
                                label = { Text("验证码") },
                                modifier = Modifier.weight(1f),
                            )
                            Image(
                                remember(data) {
                                    Image.makeFromEncoded(Base64.getDecoder().decode(data))
                                        .toComposeImageBitmap()
                                },
                                "验证码",
                            )
                        }
                    }
                    Button(
                        enabled =
                            !busy && pass.isNotEmpty() && user.isNotBlank() && site.isNotBlank(),
                        onClick = {
                            busy = true
                            info = "正在验证面板和账号…"
                            scope.launch {
                                val result = runCatching {
                                    val p = Panel(site)
                                    current = p
                                    withContext(Dispatchers.IO) { p.connect(user, pass, code) }
                                }
                                pass = ""
                                code = ""
                                result
                                    .onSuccess {
                                        routes = it
                                        image = null
                                        info = "网卡进程运行中，访问服务时将建立连接"
                                    }
                                    .onFailure { err ->
                                        val p = current
                                        current = null
                                        info = err.message?.take(100) ?: "连接失败"
                                        image =
                                            withContext(Dispatchers.IO) {
                                                p?.close()
                                                runCatching { p?.challenge() }.getOrNull()
                                            }
                                    }
                                busy = false
                            }
                        },
                        modifier = Modifier.fillMaxWidth().height(50.dp),
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(if (busy) "正在连接…" else "连接内网")
                    }
                    Text("需要管理员权限。仅连接自己管理或获授权的主机。", fontSize = 13.sp, color = Color.Gray)
                }
            }
        }
    }
}
