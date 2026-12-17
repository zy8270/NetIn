package io.netin.host

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.documentfile.provider.DocumentFile
import org.json.JSONArray
import org.json.JSONObject

/** A single tree granted by the device owner. Untrusted callers never select a content URI. */
object Share {
    private lateinit var app: Context

    fun init(ctx: Context) {
        app = ctx.applicationContext
    }

    private val prefs
        get() = app.getSharedPreferences("share", Context.MODE_PRIVATE)

    private val access =
        Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

    @Synchronized
    fun select(uri: Uri?) {
        val resolver = app.contentResolver
        val old = prefs.getString("tree", null)?.let(Uri::parse)
        if (uri != null) resolver.takePersistableUriPermission(uri, access)
        prefs.edit().putString("tree", uri?.toString()).commit()
        if (old != null && old != uri)
            runCatching { resolver.releasePersistableUriPermission(old, access) }
    }

    @JvmStatic
    @Synchronized
    fun dispatch(request: String): String =
        runCatching {
                val msg = JSONObject(request)
                val root =
                    requireNotNull(
                        DocumentFile.fromTreeUri(
                            app,
                            Uri.parse(requireNotNull(prefs.getString("tree", null))),
                        )
                    )
                val path = msg.getString("path")
                val parts = if (path.isBlank()) listOf() else path.split('/')
                require(
                    parts.size <= 32 &&
                        parts.none { it in listOf("", ".", "..") || it.contains('\\') }
                )
                val dir =
                    parts.dropLast(1).fold(root) { d, n ->
                        requireNotNull(d.findFile(n)).also { require(it.isDirectory) }
                    }
                val name = parts.lastOrNull().orEmpty()
                val target = if (parts.isEmpty()) root else dir.findFile(name)
                val result = JSONObject()
                when (msg.getString("op")) {
                    "list" -> {
                        val files = requireNotNull(target).listFiles()
                        require(files.size <= 5000)
                        val a = JSONArray()
                        for (entry in files) {
                            val fileName = entry.name ?: continue
                            if (fileName.contains('/') || fileName.startsWith(".netin-")) continue
                            a.put(
                                JSONObject()
                                    .put("name", fileName)
                                    .put("dir", entry.isDirectory)
                                    .put("size", entry.length())
                                    .put("mime", entry.type ?: "application/octet-stream")
                            )
                        }
                        result.put("items", a)
                    }
                    "read" -> {
                        requireNotNull(target)
                        require(target.isFile)
                        val pfd =
                            requireNotNull(app.contentResolver.openFileDescriptor(target.uri, "r"))
                        result.put("fd", pfd.detachFd())
                    }
                    "mkdir" -> {
                        require(target == null)
                        requireNotNull(dir.createDirectory(name))
                    }
                    "delete" -> {
                        requireNotNull(target)
                        require(
                            target != root && (!target.isDirectory || target.listFiles().isEmpty())
                        )
                        check(target.delete())
                    }
                    "rename" -> {
                        val to = msg.getString("to")
                        requireNotNull(target)
                        require(target != root && !to.contains('/') && dir.findFile(to) == null)
                        check(target.renameTo(to))
                    }
                    "write" -> {
                        require(target == null)
                        val type =
                            MimeTypeMap.getSingleton()
                                .getMimeTypeFromExtension(name.substringAfterLast('.').lowercase())
                                ?: "application/octet-stream"
                        val new = requireNotNull(dir.createFile(type, name))
                        try {
                            val pfd =
                                requireNotNull(app.contentResolver.openFileDescriptor(new.uri, "w"))
                            result.put("fd", pfd.detachFd())
                        } catch (e: Exception) {
                            new.delete()
                            throw e
                        }
                    }
                    else -> error("Unsupported operation")
                }
                result.put("ok", true).toString()
            }
            .getOrDefault("{}")
}
