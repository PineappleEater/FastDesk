package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.FileProvider
import androidx.core.content.pm.PackageInfoCompat
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import java.io.File
import java.net.URL
import java.security.MessageDigest
import javax.net.ssl.HttpsURLConnection

internal const val RELEASES = "https://github.com/PineappleEater/FastDesk/releases"
private const val APK = "FastDesk-Android-universal.apk"
private const val MAX_BYTES = 512L * 1024 * 1024

internal class UpdateFileProvider : FileProvider()
internal class InvalidUpdate : Exception()
internal class IncompatibleUpdate : Exception()

internal fun isNewerMobileVersion(current: String, candidate: String): Boolean {
    fun components(raw: String): List<Int> {
        require(raw.matches(Regex("""[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}""")))
        return raw.split('.').map(String::toInt)
    }
    val a = components(current.substringBefore('-'))
    val b = components(candidate)
    for (i in 0..2) if (a[i] != b[i]) return a[i] < b[i]
    return false
}

internal data class AndroidRelease(
    val version: String,
    val bytes: Long,
    val sha256: String,
    val notesZh: String = "",
    val notesEn: String = ""
) {
    val url = "$RELEASES/download/v$version/$APK"
    init {
        require(isNewerMobileVersion("0.0.0", version))
        require(bytes in 1..MAX_BYTES && sha256.matches(Regex("[a-f0-9]{64}")))
    }

    fun localizedNotes(isZh: Boolean): String =
        (if (isZh) notesZh.ifBlank { notesEn } else notesEn.ifBlank { notesZh }).trim()
}

private inline fun <T> fetch(url: String, block: (HttpsURLConnection) -> T): T {
    val conn = URL(url).openConnection() as HttpsURLConnection
    conn.connectTimeout = 10000
    conn.readTimeout = 20000
    conn.useCaches = false
    conn.setRequestProperty("Accept-Encoding", "identity")
    return try {
        check(conn.responseCode == 200 && conn.url.protocol == "https")
        block(conn)
    } finally {
        conn.disconnect()
    }
}

internal fun parseAndroidManifest(text: String): AndroidRelease {
    val manifest = Json.parseToJsonElement(text).jsonObject
    val assets = manifest.getValue("assets").jsonArray
    val apk = assets.map { it.jsonObject }.single { it.getValue("name").jsonPrimitive.content == APK }
    val byLang = manifest["notes_by_lang"]?.jsonObject
    val notesZh = byLang?.get("zh")?.jsonPrimitive?.content?.trim().orEmpty()
    val notesEn = byLang?.get("en")?.jsonPrimitive?.content?.trim().orEmpty().ifBlank {
        manifest["notes"]?.jsonPrimitive?.content?.trim().orEmpty()
    }
    // Derive the URL from a validated tag. Never follow an arbitrary link supplied in the manifest.
    return AndroidRelease(
        version = manifest.getValue("version").jsonPrimitive.content,
        bytes = apk.getValue("size").jsonPrimitive.long,
        sha256 = apk.getValue("sha256").jsonPrimitive.content,
        notesZh = notesZh,
        notesEn = notesEn
    )
}

internal fun checkRelease(): AndroidRelease = fetch("$RELEASES/latest/download/latest.json") { conn ->
    val text = conn.inputStream.bufferedReader().use { reader ->
        val buffer = CharArray(65537)
        var count = 0
        while (count < buffer.size) {
            val n = reader.read(buffer, count, buffer.size - count)
            if (n < 0) break
            count += n
        }
        require(count < buffer.size)
        String(buffer, 0, count)
    }
    parseAndroidManifest(text)
}

@Suppress("DEPRECATION")
private fun verifyIdentity(context: Context, file: File, release: AndroidRelease) {
    fun PackageInfo.signers() = if (Build.VERSION.SDK_INT >= 28) {
        signingInfo?.apkContentsSigners.orEmpty().toSet()
    } else signatures.orEmpty().toSet()

    val pm = context.packageManager
    val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES
        else PackageManager.GET_SIGNATURES
    val current = pm.getPackageInfo(context.packageName, flags)
    val next = pm.getPackageArchiveInfo(file.path, flags) ?: throw InvalidUpdate()
    if (next.packageName != current.packageName || next.versionName != release.version ||
        PackageInfoCompat.getLongVersionCode(next) <= PackageInfoCompat.getLongVersionCode(current) ||
        next.signers().isEmpty() || next.signers() != current.signers()) throw IncompatibleUpdate()
}

internal suspend fun downloadUpdate(context: Context, release: AndroidRelease, progress: (Int) -> Unit): File {
    val directory = File(context.cacheDir, "verified-updates").apply { mkdirs() }
    directory.listFiles()?.filter { it.name.startsWith("update-") }?.forEach { it.delete() }
    val part = File.createTempFile("update-", ".apk", directory)
    val digest = MessageDigest.getInstance("SHA-256")
    var total = 0L
    var last = -1
    try {
        fetch(release.url) { conn ->
            if (conn.contentLengthLong >= 0 && conn.contentLengthLong != release.bytes) throw InvalidUpdate()
            part.outputStream().buffered().use { output ->
                conn.inputStream.use { input ->
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        currentCoroutineContext().ensureActive()
                        val count = input.read(buffer)
                        if (count == -1) break
                        total += count
                        if (total > release.bytes) throw InvalidUpdate()
                        output.write(buffer, 0, count)
                        digest.update(buffer, 0, count)
                        val value = (100L * total / release.bytes).toInt()
                        if (value != last) {
                            last = value
                            progress(value)
                        }
                    }
                }
            }
        }
        val hash = digest.digest().joinToString("") { "%02x".format(it) }
        if (total != release.bytes || hash != release.sha256) throw InvalidUpdate()
        currentCoroutineContext().ensureActive()
        verifyIdentity(context, part, release)
        currentCoroutineContext().ensureActive()
        val apk = File(directory, "FastDesk.apk")
        if (apk.exists()) apk.delete()
        check(part.renameTo(apk))
        return apk
    } finally {
        part.delete()
    }
}

internal fun installerIntent(context: Context, file: File): Intent {
    val uri = FileProvider.getUriForFile(context, context.packageName + ".updates", file)
    return Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
}
