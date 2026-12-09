package dev.fileforge.fileforge

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.Executors

/**
 * Receives documents from other apps (ACTION_VIEW "Open with", ACTION_SEND /
 * SEND_MULTIPLE "Share to FileForge"). The content:// URIs granted through the
 * Storage Access Framework are copied into the app cache on a background
 * thread, because the Rust engine works on real file paths.
 */
class MainActivity : FlutterActivity() {
    private var channel: MethodChannel? = null
    private var initial: List<String> = emptyList()
    private val io = Executors.newSingleThreadExecutor()

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.fileforge/intake").also {
            it.setMethodCallHandler { call, result ->
                when (call.method) {
                    "initialFiles" -> {
                        val uris = urisFrom(intent)
                        intent = Intent(Intent.ACTION_MAIN) // consume once
                        io.execute {
                            val paths = copyToCache(uris)
                            runOnUiThread { result.success(paths) }
                        }
                    }
                    else -> result.notImplemented()
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val uris = urisFrom(intent)
        if (uris.isEmpty()) return
        io.execute {
            val paths = copyToCache(uris)
            runOnUiThread { channel?.invokeMethod("files", paths) }
        }
    }

    @Suppress("DEPRECATION")
    private fun urisFrom(i: Intent?): List<Uri> {
        if (i == null) return emptyList()
        return when (i.action) {
            Intent.ACTION_VIEW -> listOfNotNull(i.data)
            Intent.ACTION_SEND -> listOfNotNull(
                if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                else i.getParcelableExtra(Intent.EXTRA_STREAM)
            )
            Intent.ACTION_SEND_MULTIPLE -> (
                if (Build.VERSION.SDK_INT >= 33) i.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                else i.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            ) ?: emptyList()
            else -> emptyList()
        }
    }

    private fun displayName(uri: Uri): String {
        if (uri.scheme == "file") return File(uri.path ?: "file").name
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val n = c.getString(0)
                if (!n.isNullOrBlank()) return n
            }
        }
        return "archivo-${System.currentTimeMillis()}"
    }

    private fun copyToCache(uris: List<Uri>): List<String> {
        val dir = File(cacheDir, "incoming/${System.currentTimeMillis()}").apply { mkdirs() }
        return uris.mapNotNull { uri ->
            try {
                // Never trust the provider's name for the path: keep only the last segment.
                val name = displayName(uri).substringAfterLast('/').ifBlank { "archivo" }
                val out = File(dir, name)
                contentResolver.openInputStream(uri)?.use { input ->
                    out.outputStream().use { input.copyTo(it, 1 shl 16) }
                } ?: return@mapNotNull null
                out.absolutePath
            } catch (e: Exception) {
                null
            }
        }
    }
}
