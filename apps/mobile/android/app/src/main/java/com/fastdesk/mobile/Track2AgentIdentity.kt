package com.fastdesk.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

internal object LocalAgentIdentity {
    private const val STORE_KEY = "agent_identity_v1"
    private val hex = Regex("[0-9a-fA-F]{64}")

    @Serializable
    private class NativeIdentity(
        val secret: String = "",
        @SerialName("public_id") val publicId: String = ""
    )

    fun coreSecret(context: Context): String? =
        SecurePasswordStore.getPassword(context, STORE_KEY, encryptedOnly = true)
            ?.takeIf(hex::matches)

    fun publicId(context: Context): String? {
        val stored = coreSecret(context) ?: return null
        return resolve(stored)?.publicId
    }

    @Synchronized
    fun create(context: Context): String? {
        val stored = coreSecret(context)
        val identity = resolve(stored.orEmpty()) ?: return null
        if (stored == null && !SecurePasswordStore.saveEncryptedValue(context, STORE_KEY, identity.secret)) {
            return null
        }
        return identity.publicId
    }

    private fun resolve(secret: String): NativeIdentity? = runCatching {
        val identity = NativeCore.json.decodeFromString<NativeIdentity>(NativeCore.agentIdentity(secret))
        identity.takeIf {
            hex.matches(it.secret) && hex.matches(it.publicId) &&
                (secret.isEmpty() || it.secret.equals(secret, ignoreCase = true))
        }
    }.getOrNull()
}

@Composable
internal fun AgentIdentityDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var publicId by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(true) }
    var failed by remember { mutableStateOf(false) }
    var copied by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        publicId = withContext(Dispatchers.IO) { LocalAgentIdentity.publicId(context) }
        loading = false
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("AI 助手授权") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("在手机上创建助手身份，将公开授权 ID 添加到电脑的授权名单，然后重新连接桌面。")
                if (loading) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                publicId?.let { id ->
                    SelectionContainer {
                        Text(id, fontFamily = FontFamily.Monospace)
                    }
                }
                if (failed) Text("未能将助手身份加密保存在本机。")
            }
        },
        confirmButton = {
            val id = publicId
            if (id != null) {
                TextButton(onClick = {
                    context.getSystemService(ClipboardManager::class.java)
                        ?.setPrimaryClip(ClipData.newPlainText("FastDesk AI 授权 ID", id))
                    copied = true
                }) { Text(if (copied) "已复制公开 ID" else "复制公开 ID") }
            } else {
                TextButton(
                    enabled = !loading,
                    onClick = {
                        loading = true
                        failed = false
                        scope.launch {
                            publicId = withContext(Dispatchers.IO) { LocalAgentIdentity.create(context) }
                            failed = publicId == null
                            loading = false
                        }
                    }
                ) { Text("创建助手身份") }
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("关闭") } }
    )
}
