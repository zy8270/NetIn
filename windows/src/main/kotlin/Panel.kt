import java.io.File
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.nio.file.Files
import java.security.MessageDigest
import java.time.Duration
import java.util.UUID
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

private const val ENGINE_SHA256 = "f1e6453b62482a95c9461d2c84d8e1a95567609f739adf6a1227a9b96c578747"

internal fun approved(route: String): Boolean {
    val prefix = route.substringAfter('/', "").toIntOrNull() ?: return false
    val fields = route.substringBefore('/').split('.')
    if (fields.size != 4 || prefix !in 8..32) return false
    val n =
        fields.map { v ->
            v.toIntOrNull()?.takeIf { it in 0..255 && it.toString() == v } ?: return false
        }
    val bits = n.fold(0L) { v, b -> (v shl 8) + b }
    if ((bits and ((1L shl (32 - prefix)) - 1)) != 0L) return false
    return n[0] == 10 ||
        (n[0] == 172 && n[1] in 16..31 && prefix >= 12) ||
        (n[0] == 192 && n[1] == 168 && prefix >= 16)
}

class Panel(address: String) : AutoCloseable {
    private val uri =
        URI(address.trim()).also {
            require(
                it.scheme == "https" &&
                    it.host != null &&
                    it.rawUserInfo == null &&
                    it.path in listOf("", "/") &&
                    it.query == null &&
                    it.fragment == null &&
                    it.port in listOf(-1, 443)
            ) {
                "请填写 HTTPS 面板根地址"
            }
        }
    private val client =
        HttpClient.newBuilder()
            .connectTimeout(Duration.ofSeconds(12))
            .followRedirects(HttpClient.Redirect.NEVER)
            .build()
    @Volatile private var cookie = ""
    @Volatile private var process: Process? = null

    private fun call(path: String, data: JSONObject? = null): JSONObject {
        val request =
            HttpRequest.newBuilder(uri.resolve("/api/" + path))
                .timeout(Duration.ofSeconds(20))
                .header("X-NetIn", "1")
                .header("Accept", "application/json")
        val value = cookie
        if (value.isNotEmpty()) request.header("Cookie", value)
        if (data != null)
            request
                .header("Content-Type", "application/json")
                .POST(HttpRequest.BodyPublishers.ofString(data.toString()))
        val reply = client.send(request.build(), HttpResponse.BodyHandlers.ofString())
        if (reply.statusCode() == 204) return JSONObject()
        val body =
            runCatching { JSONObject(reply.body()) }
                .getOrElse { error("面板未返回 JSON，请核对域名和 HTTPS 入口") }
        if (reply.statusCode() != 200) error(body.optString("error", "面板拒绝请求"))
        if (path == "login") {
            cookie =
                reply
                    .headers()
                    .allValues("set-cookie")
                    .map { it.substringBefore(';') }
                    .firstOrNull { it.matches(Regex("__Host-netin=[A-Za-z0-9_-]{43}")) }
                    ?: error("未收到安全会话")
        }
        return body
    }

    fun challenge(): String? = call("challenge").optString("captcha").takeIf { it.isNotEmpty() }

    fun connect(user: String, password: String, code: String): List<String> {
        val exe = File(System.getProperty("netin.home", "."), "sing-box.exe").canonicalFile
        check(exe.isFile) { "未找到 sing-box.exe，请重新解压完整客户端" }
        val actual =
            MessageDigest.getInstance("SHA-256")
                .digest(Files.readAllBytes(exe.toPath()))
                .joinToString("") { "%02x".format(it) }
        check(actual == ENGINE_SHA256) { "sing-box.exe 版本或 SHA-256 不符，已停止" }
        call("login", JSONObject().put("user", user).put("password", password).put("code", code))
        val cfg = call("vpn", JSONObject())
        val uid = UUID.fromString(cfg.getString("uuid"))
        val routes = cfg.getJSONArray("routes").let { a -> List(a.length()) { a.getString(it) } }
        require(routes.size in 1..16 && routes.all(::approved)) { "拒绝非私有网段或无效路由" }
        val tun =
            JSONObject()
                .put("type", "tun")
                .put("interface_name", "NetIn")
                .put("mtu", 1400)
                .put("address", JSONArray(listOf("172.28.255.1/30")))
                .put("auto_route", true)
                .put("route_address", JSONArray(routes))
                .put("stack", "mixed")
        val ws =
            JSONObject()
                .put("type", "ws")
                .put("path", "/api/vpn/ws")
                .put("headers", JSONObject().put("Cookie", cookie))
        val out =
            JSONObject()
                .put("type", "vless")
                .put("tag", "panel")
                .put("server", uri.host)
                .put("server_port", 443)
                .put("uuid", uid.toString())
                .put("packet_encoding", "")
                .put("tls", JSONObject().put("enabled", true).put("server_name", uri.host))
                .put("transport", ws)
        val profile =
            JSONObject()
                .put("log", JSONObject().put("level", "warn"))
                .put("inbounds", JSONArray().put(tun))
                .put("outbounds", JSONArray().put(out))
                .put("route", JSONObject().put("auto_detect_interface", true).put("final", "panel"))
        val engine =
            ProcessBuilder(exe.path, "run", "-c", "stdin")
                .directory(exe.parentFile)
                .redirectError(ProcessBuilder.Redirect.DISCARD)
                .redirectOutput(ProcessBuilder.Redirect.DISCARD)
                .start()
        process = engine
        engine.outputStream.bufferedWriter().use { it.write(profile.toString()) }
        if (engine.waitFor(1800, TimeUnit.MILLISECONDS)) error("虚拟网卡启动失败，请确认管理员权限及驱动")
        return routes
    }

    fun alive(routes: List<String>): Boolean {
        if (process?.isAlive != true) return false
        val opt = call("status").getJSONObject("options")
        return opt.getBoolean("vpn") && opt.getJSONArray("networks").toList() == routes
    }

    fun stop() {
        process?.destroy()
        process = null
    }

    override fun close() {
        stop()
        if (cookie.isNotEmpty()) runCatching { call("logout", JSONObject()) }
        cookie = ""
    }
}
