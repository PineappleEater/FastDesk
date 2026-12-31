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
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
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
                statusMsg = parsed?.error ?: words("读取目录失败", "Could not open the folder")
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
                transferLabel = words("正在读取 $fileName...", "Reading $fileName…")
                val bytes = withContext(Dispatchers.IO) {
                    context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }
                if (bytes == null) {
                    statusMsg = words("无法读取所选文件：$fileName", "Could not read $fileName")
                    return@launch
                }
                val sizeLabel = formatByteSize(bytes.size.toLong())
                transferLabel = words("正在上传 $fileName ($sizeLabel)...", "Uploading $fileName ($sizeLabel)…")
                val targetDir = listing?.current_dir ?: "::desktop"
                val raw = withContext(Dispatchers.IO) {
                    NativeCore.sidecarUploadFile(baseUrl, trustToken, targetDir, fileName, bytes)
                }
                val res = runCatching {
                    NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                }.getOrNull()
                if (res?.ok == true) {
                    statusMsg = words("已上传 $fileName ($sizeLabel)", "Uploaded $fileName ($sizeLabel)")
                    loadDir(targetDir)
                } else {
                    statusMsg = res?.error ?: words("上传 $fileName 失败", "Could not upload $fileName")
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

    val cfg = LocalConfiguration.current
    val shortSheet = cfg.screenHeightDp < 480
    val maxSheetH = (cfg.screenHeightDp * 0.85f).dp
    GlassSheet(onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = maxSheetH)
                .then(if (shortSheet) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                .padding(horizontal = 16.dp)
                .padding(bottom = if (shortSheet) 12.dp else 24.dp),
            verticalArrangement = Arrangement.spacedBy(if (shortSheet) 6.dp else 10.dp)
        ) {
            val headerStack = cfg.screenWidthDp < 360 || (!shortSheet && cfg.fontScale >= 1.3f)
            val uploadActions: @Composable () -> Unit = {
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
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
                        Text(words("相册", "Photos"), fontSize = 12.sp)
                    }
                    Button(
                        onClick = { documentUploadLauncher.launch(arrayOf("*/*")) },
                        enabled = !transferring,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text(words("文件", "Files"), fontSize = 12.sp)
                    }
                }
            }
            if (headerStack) {
                Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        words("文件传输 · $hostName", "Files · $hostName"),
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 16.sp,
                        maxLines = 1,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
                    )
                    uploadActions()
                }
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        words("文件传输 · $hostName", "Files · $hostName"),
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 16.sp,
                        modifier = Modifier.weight(1f),
                        maxLines = 1,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
                    )
                    uploadActions()
                }
            }

            if (transferring && transferLabel != null) {
                Surface(
                    shape = Corner.medium,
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

            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                listOf(words("桌面", "Desktop") to "::desktop", words("下载", "Downloads") to "::downloads", words("文档", "Documents") to "::documents").forEach { (lbl, p) ->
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
                        label = { Text(words("上一级", "Up"), fontSize = 12.sp) }
                    )
                }
            }

            listing?.current_dir?.let {
                Text(
                    it,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
                )
            }

            if (loading) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 64.dp, max = if (shortSheet) 96.dp else 160.dp),
                    contentAlignment = Alignment.Center
                ) {
                    CircularProgressIndicator()
                }
            } else {
                LazyColumn(
                    modifier = if (shortSheet) Modifier.fillMaxWidth().heightIn(min = 88.dp, max = (cfg.screenHeightDp * 0.50f).dp)
                    else Modifier.weight(1f, fill = false)
                ) {
                    items(listing?.entries ?: emptyList(), key = { it.path }) { entry ->
                        ListItem(
                            headlineContent = { Text(entry.name, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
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
                                        transferLabel = words("正在下载 ${entry.name} (${entry.formattedSize()})...", "Downloading ${entry.name} (${entry.formattedSize()})…")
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
                                                statusMsg = words("已保存至下载目录: ${dest.name} (${entry.formattedSize()})", "Saved to Downloads: ${dest.name} (${entry.formattedSize()})")
                                            } else {
                                                statusMsg = words("没有下载成功，请检查文件权限和网络", "Download failed. Check the file permissions and the network.")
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
    onDismiss: () -> Unit,
    more: @Composable () -> Unit = {}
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
            statusMsg = words("请提供有效的纯文本", "Enter plain text")
            return
        }
        busy = true
        statusMsg = words("正在发送…", "Sending…")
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
                    statusMsg = words("已送到电脑的剪贴板", "Sent to the computer’s clipboard")
                } else {
                    statusMsg = response?.error ?: words("电脑没有确认，请重试", "The computer did not confirm. Try again.")
                }
            } finally {
                busy = false
            }
        }
    }

    GlassSheet(onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text(words("剪贴板 · $hostName", "Clipboard · $hostName"), fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
            if (!sessionReady) Text(words("等待连接…", "Waiting for the connection…"), style = MaterialTheme.typography.bodySmall)

            val clipCfg = LocalConfiguration.current
            val clipStack = clipCfg.screenWidthDp < 360 || clipCfg.fontScale >= 1.3f
            val sendBtn: @Composable (Modifier) -> Unit = { m ->
                Button(
                    onClick = {
                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        val clip = runCatching { cm.primaryClip }.getOrNull()
                        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
                        if (text.isNullOrEmpty()) statusMsg = words("这台设备的剪贴板里没有文字", "There is no text on this device’s clipboard")
                        else sendText(text, fromEditor = false)
                    },
                    enabled = ready,
                    modifier = m
                ) {
                    Text(words("发到电脑", "Send to the computer"), style = MaterialTheme.typography.labelLarge)
                }
            }
            val getBtn: @Composable (Modifier) -> Unit = { m ->
                OutlinedButton(
                    onClick = {
                        if (busy || !sessionReady) return@OutlinedButton
                        busy = true
                        statusMsg = words("正在读取…", "Reading…")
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
                                    res?.ok != true -> res?.error ?: words("没有读到电脑的剪贴板", "Could not read the computer’s clipboard")
                                    !res.changed || res.payload == null -> words("电脑的剪贴板是空的", "The computer’s clipboard is empty")
                                    text == null -> words("电脑的剪贴板里不是文字", "The computer’s clipboard holds no text")
                                    else -> runCatching {
                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                        cm.setPrimaryClip(ClipData.newPlainText("FastDesk", text))
                                        remotePreview = text
                                        words("已复制到这台设备", "Copied to this device")
                                    }.getOrDefault(words("没有复制到这台设备", "Could not copy to this device"))
                                }
                            } finally {
                                busy = false
                            }
                        }
                    },
                    enabled = ready,
                    modifier = m
                ) {
                    Text(words("从电脑取回", "Get from the computer"), style = MaterialTheme.typography.labelLarge)
                }
            }
            if (clipStack) {
                Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    sendBtn(Modifier.fillMaxWidth())
                    getBtn(Modifier.fillMaxWidth())
                }
            } else {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    sendBtn(Modifier.weight(1f))
                    getBtn(Modifier.weight(1f))
                }
            }

            OutlinedTextField(
                value = composeText,
                onValueChange = { composeText = it },
                label = { Text(words("输入文字，发到电脑的剪贴板", "Text for the computer’s clipboard")) },
                trailingIcon = {
                    TextButton(
                        onClick = { sendText(composeText, fromEditor = true) },
                        enabled = ready && composeText.isNotEmpty()
                    ) {
                        Text(words("发送", "Send"))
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

            more()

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
