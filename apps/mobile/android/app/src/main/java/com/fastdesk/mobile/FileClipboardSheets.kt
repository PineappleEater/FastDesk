package com.fastdesk.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FileTransferSheet(
    hostName: String,
    baseUrl: String,
    trustToken: String,
    onDismiss: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var currentPath by remember { mutableStateOf("::desktop") }
    var listing by remember { mutableStateOf<RemoteDirListing?>(null) }
    var loading by remember { mutableStateOf(false) }
    var transferring by remember { mutableStateOf(false) }
    var transferLabel by remember { mutableStateOf<String?>(null) }
    var statusMsg by remember { mutableStateOf<String?>(null) }

    fun loadDir(path: String) {
        currentPath = path
        scope.launch {
            loading = true
            val raw = withContext(Dispatchers.IO) {
                NativeCore.sidecarListFiles(baseUrl, trustToken, path)
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(RemoteDirListing.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                listing = parsed
                statusMsg = null
            } else {
                statusMsg = parsed?.error ?: "读取目录失败"
            }
            loading = false
        }
    }

    fun uploadSelectedUri(uri: Uri) {
        if (transferring) return
        scope.launch {
            transferring = true
            statusMsg = null
            try {
                val fileName = resolveFileName(context, uri)
                transferLabel = "正在读取 $fileName..."
                val bytes = withContext(Dispatchers.IO) {
                    context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }
                if (bytes == null) {
                    statusMsg = "无法读取所选文件：$fileName"
                    return@launch
                }
                val sizeLabel = formatByteSize(bytes.size.toLong())
                transferLabel = "正在上传 $fileName ($sizeLabel)..."
                val targetDir = listing?.current_dir ?: "::desktop"
                val raw = withContext(Dispatchers.IO) {
                    NativeCore.sidecarUploadFile(baseUrl, trustToken, targetDir, fileName, bytes)
                }
                val res = runCatching {
                    NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                }.getOrNull()
                if (res?.ok == true) {
                    statusMsg = "已上传 $fileName ($sizeLabel)"
                    loadDir(targetDir)
                } else {
                    statusMsg = res?.error ?: "上传 $fileName 失败"
                }
            } finally {
                transferring = false
                transferLabel = null
            }
        }
    }

    val documentUploadLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri: Uri? ->
        if (uri != null) {
            uploadSelectedUri(uri)
        }
    }

    val mediaUploadLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia()
    ) { uri: Uri? ->
        if (uri != null) {
            uploadSelectedUri(uri)
        }
    }

    LaunchedEffect(Unit) { loadDir("::desktop") }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 380.dp, max = 620.dp)
                .padding(horizontal = 16.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    "文件传输 · $hostName",
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    modifier = Modifier.weight(1f),
                    maxLines = 1
                )
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    FilledTonalButton(
                        onClick = {
                            mediaUploadLauncher.launch(
                                PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)
                            )
                        },
                        enabled = !transferring,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.PhotoLibrary, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("相册", fontSize = 12.sp)
                    }
                    Button(
                        onClick = { documentUploadLauncher.launch(arrayOf("*/*")) },
                        enabled = !transferring,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("文件", fontSize = 12.sp)
                    }
                }
            }

            if (transferring && transferLabel != null) {
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    tonalElevation = 2.dp,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Text(
                            transferLabel ?: "",
                            style = MaterialTheme.typography.bodySmall,
                            fontWeight = FontWeight.Medium
                        )
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("桌面" to "::desktop", "下载" to "::downloads", "文档" to "::documents").forEach { (lbl, p) ->
                    FilterChip(
                        selected = currentPath == p,
                        onClick = { loadDir(p) },
                        label = { Text(lbl, fontSize = 12.sp) }
                    )
                }
                listing?.parent_dir?.let { parent ->
                    FilterChip(
                        selected = false,
                        onClick = { loadDir(parent) },
                        label = { Text("上一级", fontSize = 12.sp) }
                    )
                }
            }

            listing?.current_dir?.let {
                Text(
                    it,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1
                )
            }

            if (loading) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(200.dp),
                    contentAlignment = Alignment.Center
                ) {
                    CircularProgressIndicator()
                }
            } else {
                LazyColumn(modifier = Modifier.weight(1f, fill = false)) {
                    items(listing?.entries ?: emptyList(), key = { it.path }) { entry ->
                        ListItem(
                            headlineContent = { Text(entry.name, maxLines = 1) },
                            supportingContent = { Text(entry.formattedSize(), fontSize = 12.sp) },
                            leadingContent = {
                                Icon(
                                    if (entry.is_dir) Icons.Outlined.Folder else Icons.Outlined.Description,
                                    contentDescription = null
                                )
                            },
                            trailingContent = {
                                Icon(
                                    if (entry.is_dir) Icons.Outlined.ChevronRight else Icons.Outlined.Download,
                                    contentDescription = null
                                )
                            },
                            modifier = Modifier.clickable(enabled = !transferring) {
                                if (entry.is_dir) {
                                    loadDir(entry.path)
                                } else {
                                    scope.launch {
                                        transferring = true
                                        transferLabel = "正在下载 ${entry.name} (${entry.formattedSize()})..."
                                        try {
                                            val bytes = withContext(Dispatchers.IO) {
                                                NativeCore.sidecarDownloadFile(baseUrl, trustToken, entry.path)
                                            }
                                            if (bytes != null) {
                                                val safeName = File(entry.name.replace('\\', '/')).name
                                                    .ifBlank { "download.bin" }
                                                val outDir = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
                                                    ?: context.cacheDir
                                                val dest = File(outDir, safeName)
                                                withContext(Dispatchers.IO) { dest.writeBytes(bytes) }
                                                statusMsg = "已保存至下载目录: ${dest.name} (${entry.formattedSize()})"
                                            } else {
                                                statusMsg = "下载失败，请检查远端文件权限或网络连接"
                                            }
                                        } finally {
                                            transferring = false
                                            transferLabel = null
                                        }
                                    }
                                }
                            }
                        )
                    }
                }
            }

            if (statusMsg != null) {
                Text(
                    statusMsg ?: "",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary
                )
            }
        }
    }
}

private fun resolveFileName(context: Context, uri: Uri): String {
    context.contentResolver.query(uri, null, null, null, null)?.use { cursor ->
        val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (idx >= 0 && cursor.moveToFirst()) {
            val name = cursor.getString(idx)?.trim()
            if (!name.isNullOrEmpty()) return name
        }
    }
    val rawLast = uri.lastPathSegment?.substringAfterLast('/')?.trim().orEmpty()
    val mime = context.contentResolver.getType(uri)
    val ext = mime?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
    if (rawLast.isNotEmpty() && rawLast.contains('.')) {
        return rawLast
    }
    val base = if (rawLast.isNotEmpty()) rawLast else "media_${System.currentTimeMillis() / 1000L}"
    return if (!ext.isNullOrBlank()) "$base.$ext" else "$base.bin"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ClipboardSyncSheet(
    hostName: String,
    baseUrl: String,
    trustToken: String,
    coreGeneration: Long? = null,
    sessionReady: Boolean = true,
    onDismiss: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var composeText by remember { mutableStateOf("") }
    var remotePreview by remember { mutableStateOf<String?>(null) }
    var statusMsg by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val ready = !busy && sessionReady

    fun sendText(text: String, fromEditor: Boolean) {
        if (busy || !sessionReady) return
        if (text.isEmpty() || '\u0000' in text) {
            statusMsg = "请提供有效的纯文本"
            return
        }
        busy = true
        statusMsg = "正在发送…"
        scope.launch {
            try {
                val response = withContext(Dispatchers.IO) {
                    val raw = if (coreGeneration != null) {
                        NativeCore.streamPushClipboardText(coreGeneration, baseUrl, trustToken, text)
                    } else {
                        NativeCore.sidecarPushClipboardText(baseUrl, trustToken, text)
                    }
                    runCatching { NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw) }.getOrNull()
                }
                if (response?.ok == true) {
                    if (fromEditor && composeText == text) composeText = ""
                    statusMsg = "文本已复制到桌面剪贴板"
                } else {
                    statusMsg = response?.error ?: "未收到桌面确认，请检查远端剪贴板"
                }
            } finally {
                busy = false
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text("剪贴板同步 · $hostName", fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
            if (!sessionReady) Text("等待串流连接…", style = MaterialTheme.typography.bodySmall)

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Button(
                    onClick = {
                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        val clip = runCatching { cm.primaryClip }.getOrNull()
                        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
                        if (text.isNullOrEmpty()) statusMsg = "本机剪贴板中没有可发送的文本"
                        else sendText(text, fromEditor = false)
                    },
                    enabled = ready,
                    modifier = Modifier.weight(1f)
                ) {
                    Text("发送本机剪贴板", fontSize = 12.sp)
                }

                OutlinedButton(
                    onClick = {
                        if (busy || !sessionReady) return@OutlinedButton
                        busy = true
                        statusMsg = "正在读取…"
                        scope.launch {
                            try {
                                // A manual pull must fetch the current content even if the
                                // user changed the local clipboard after the previous pull.
                                val res = withContext(Dispatchers.IO) {
                                    val raw = NativeCore.sidecarGetClipboard(baseUrl, trustToken, "")
                                    runCatching {
                                        NativeCore.json.decodeFromString(ClipboardGetResp.serializer(), raw)
                                    }.getOrNull()
                                }
                                val text = res?.payload?.text
                                remotePreview = null
                                statusMsg = when {
                                    res?.ok != true -> res?.error ?: "无法读取桌面剪贴板"
                                    !res.changed || res.payload == null -> "桌面剪贴板没有可读取的内容"
                                    text == null -> "桌面剪贴板内容不是文本"
                                    else -> runCatching {
                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                        cm.setPrimaryClip(ClipData.newPlainText("FastDesk", text))
                                        remotePreview = text
                                        "文本已复制到本机剪贴板"
                                    }.getOrDefault("本机剪贴板写入失败")
                                }
                            } finally {
                                busy = false
                            }
                        }
                    },
                    enabled = ready,
                    modifier = Modifier.weight(1f)
                ) {
                    Text("拉取桌面剪贴板", fontSize = 12.sp)
                }
            }

            OutlinedTextField(
                value = composeText,
                onValueChange = { composeText = it },
                label = { Text("输入文本直接推送至远端") },
                trailingIcon = {
                    TextButton(
                        onClick = { sendText(composeText, fromEditor = true) },
                        enabled = ready && composeText.isNotEmpty()
                    ) {
                        Text("发送")
                    }
                },
                modifier = Modifier.fillMaxWidth()
            )

            if (remotePreview != null) {
                Surface(tonalElevation = 1.dp, shape = MaterialTheme.shapes.medium) {
                    Text(
                        remotePreview ?: "",
                        modifier = Modifier.padding(12.dp),
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 4
                    )
                }
            }

            if (statusMsg != null) {
                Text(
                    statusMsg ?: "",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary
                )
            }
        }
    }
}
