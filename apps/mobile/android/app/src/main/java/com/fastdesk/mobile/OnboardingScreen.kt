package com.fastdesk.mobile

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.net.Uri
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.OptIn
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

@kotlin.OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OnboardingScreen(
    config: WorkspaceConfig,
    onConfigChange: (WorkspaceConfig) -> Unit,
    onAddKnownPeer: (PeerDevice) -> Unit,
    themePreference: ThemePreference,
    onThemeCycle: () -> Unit,
    onJoinWorkspace: (String) -> Unit
) {
    val scope = rememberCoroutineScope()
    var revealPass by remember { mutableStateOf(false) }
    var showScanner by remember { mutableStateOf(false) }
    var showQrDialog by remember { mutableStateOf(false) }
    var errorMsg by remember { mutableStateOf<String?>(null) }
    var importMessage by remember { mutableStateOf<String?>(null) }
    var nsPreview by remember { mutableStateOf("未派生") }
    var joining by remember { mutableStateOf(false) }

    LaunchedEffect(config.passphrase) {
        val pass = config.passphrase.trim()
        if (pass.isEmpty()) {
            nsPreview = "未派生"
            return@LaunchedEffect
        }
        delay(160)
        val derived = withContext(Dispatchers.IO) {
            val raw = NativeCore.deriveWorkspaceJson(pass)
            runCatching {
                NativeCore.json.decodeFromString(DeriveWorkspaceResp.serializer(), raw)
            }.getOrNull()?.namespace_id
        }
        nsPreview = if (derived != null && derived.length >= 16) {
            "${derived.take(8)}…${derived.takeLast(6)}"
        } else {
            "未派生"
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("FastDesk Mobile", fontWeight = FontWeight.SemiBold) },
                actions = {
                    IconButton(onClick = onThemeCycle) {
                        Icon(
                            imageVector = when (themePreference) {
                                ThemePreference.LIGHT -> Icons.Outlined.LightMode
                                ThemePreference.DARK -> Icons.Outlined.DarkMode
                                ThemePreference.SYSTEM -> Icons.Outlined.Brightness6
                            },
                            contentDescription = "切换主题"
                        )
                    }
                }
            )
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                tonalElevation = 1.dp,
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier.padding(14.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Shield,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text("零知识加密工作区", fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                        Text(
                            "PBKDF2 100k + BLAKE3 + ChaCha20Poly1305，服务端仅见盲化房间号。",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }

            FilledTonalButton(
                onClick = { showScanner = true },
                enabled = !joining,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("扫描桌面二维码或粘贴链接")
            }

            importMessage?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                )
            }

            OutlinedTextField(
                value = config.passphrase,
                onValueChange = {
                    importMessage = null
                    onConfigChange(config.copy(passphrase = it))
                },
                label = { Text("工作区密语") },
                singleLine = true,
                visualTransformation = if (revealPass) VisualTransformation.None else PasswordVisualTransformation(),
                trailingIcon = {
                    IconButton(onClick = { revealPass = !revealPass }) {
                        Icon(
                            if (revealPass) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                            contentDescription = "显示密语"
                        )
                    }
                },
                modifier = Modifier.fillMaxWidth()
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                TextButton(onClick = {
                    val generated = NativeCore.generatePassphrase()
                    onConfigChange(config.copy(passphrase = generated))
                    errorMsg = null
                    importMessage = null
                }) {
                    Icon(Icons.Outlined.AutoAwesome, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("随机生成密语")
                }
                Text(
                    "房间指纹 $nsPreview",
                    fontFamily = FontFamily.Monospace,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }

            if (errorMsg != null) {
                Text(
                    text = errorMsg ?: "",
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall
                )
            }

            Button(
                onClick = {
                    if (joining) return@Button
                    joining = true
                    val pass = config.passphrase
                    scope.launch {
                        val raw = withContext(Dispatchers.IO) {
                            NativeCore.deriveWorkspaceJson(pass)
                        }
                        val parsed = runCatching {
                            NativeCore.json.decodeFromString(DeriveWorkspaceResp.serializer(), raw)
                        }.getOrNull()
                        joining = false
                        if (parsed?.ok == true && parsed.namespace_id != null) {
                            errorMsg = null
                            onJoinWorkspace(parsed.namespace_id)
                        } else {
                            errorMsg = parsed?.error ?: "派生工作区密钥失败"
                        }
                    }
                },
                enabled = config.passphrase.isNotBlank() && !joining,
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 48.dp)
            ) {
                Text("进入加密工作区", fontWeight = FontWeight.SemiBold)
            }

            OutlinedTextField(
                value = config.inviteCode,
                onValueChange = { onConfigChange(config.copy(inviteCode = it)) },
                label = { Text("私有中继访问令牌（仅自建中继需要，留空默认直连）") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth()
            )

            OutlinedTextField(
                value = config.rendezvousUrl,
                onValueChange = { onConfigChange(config.copy(rendezvousUrl = it)) },
                label = { Text("Rendezvous 服务地址（可选，留空默认直连）") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth()
            )

            OutlinedTextField(
                value = config.relayUrl,
                onValueChange = { onConfigChange(config.copy(relayUrl = it)) },
                label = { Text("私有中继 Relay 地址（可选）") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth()
            )

            OutlinedTextField(
                value = config.trustToken,
                onValueChange = { onConfigChange(config.copy(trustToken = it)) },
                label = { Text("Sidecar Trust Token (办公侧通道鉴权)") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth()
            )

            OutlinedButton(
                onClick = { showQrDialog = true },
                enabled = config.passphrase.isNotEmpty() && !joining,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Outlined.QrCode2, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("生成二维码")
            }
        }
    }

    if (showScanner) {
        QrScannerDialog(
            onDismiss = { showScanner = false },
            onDetectedUri = { uri ->
                val trimmed = uri.trim()
                when (classifyFastDeskUri(trimmed)) {
                    FastDeskUriKind.RELAY -> {
                        val parsed = runCatching {
                            val raw = NativeCore.parseRelayUri(trimmed)
                            NativeCore.json.decodeFromString(ParseRelayResp.serializer(), raw)
                        }.getOrNull()
                        if (parsed?.ok != true) {
                            "无法导入中继配置，请让桌面端重新生成链接。"
                        } else {
                            onConfigChange(
                                config.copy(
                                    relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                                    rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                                    inviteCode = parsed.access_token?.ifBlank { null } ?: config.inviteCode
                                )
                            )
                            errorMsg = null
                            importMessage = "已导入中继配置。配对需要工作区密语或桌面配对二维码。"
                            null
                        }
                    }
                    FastDeskUriKind.JOIN -> {
                        val parsed = runCatching {
                            val raw = NativeCore.parseQrUri(trimmed)
                            NativeCore.json.decodeFromString(ParseQrResp.serializer(), raw)
                        }.getOrNull()
                        if (parsed?.ok != true || parsed.passphrase.isNullOrBlank()) {
                            "无法读取配对数据。请重新扫描桌面端二维码或粘贴完整链接。"
                        } else {
                            onConfigChange(
                                config.copy(
                                    passphrase = parsed.passphrase,
                                    rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                                    relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                                    inviteCode = parsed.invite_code?.ifBlank { null } ?: config.inviteCode
                                )
                            )
                            PeerDevice.fromQrResp(parsed)?.let(onAddKnownPeer)
                            errorMsg = null
                            importMessage = "已导入桌面配对配置。点击「进入加密工作区」继续。"
                            null
                        }
                    }
                    null -> "请扫描桌面端的 FastDesk 配对二维码，或粘贴完整的配对链接。"
                }
            }
        )
    }

    if (showQrDialog) {
        QrGeneratorDialog(config = config, onDismiss = { showQrDialog = false })
    }
}

@Composable
private fun QrScannerDialog(
    onDismiss: () -> Unit,
    onDetectedUri: (String) -> String?
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var hasCameraPerm by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED
        )
    }
    var pasteText by remember { mutableStateOf("") }
    var importError by remember { mutableStateOf<String?>(null) }
    var cameraError by remember { mutableStateOf<String?>(null) }
    var settingsError by remember { mutableStateOf<String?>(null) }
    var isScanPaused by remember { mutableStateOf(false) }
    val scanPaused = remember { AtomicBoolean(false) }
    val latestImport by rememberUpdatedState(onDetectedUri)
    val latestDismiss by rememberUpdatedState(onDismiss)

    fun setScanPaused(paused: Boolean) {
        if (paused) {
            scanPaused.set(true)
            isScanPaused = true
        } else {
            isScanPaused = false
            scanPaused.set(false)
        }
    }

    fun dismissDialog() {
        setScanPaused(true)
        latestDismiss()
    }

    fun importLink(value: String) {
        importError = latestImport(value)
        if (importError == null) {
            dismissDialog()
        }
    }

    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (!hasCameraPerm && granted) {
            cameraError = null
            settingsError = null
            setScanPaused(false)
        }
        hasCameraPerm = granted
    }

    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                    PackageManager.PERMISSION_GRANTED
                if (!hasCameraPerm && granted) {
                    cameraError = null
                    settingsError = null
                    setScanPaused(false)
                }
                hasCameraPerm = granted
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    LaunchedEffect(Unit) {
        if (!hasCameraPerm) {
            launcher.launch(Manifest.permission.CAMERA)
        }
    }

    AlertDialog(
        onDismissRequest = ::dismissDialog,
        title = { Text("扫描 FastDesk 二维码") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                if (hasCameraPerm) {
                    if (cameraError != null) {
                        Text(
                            cameraError.orEmpty(),
                            color = MaterialTheme.colorScheme.error,
                            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                        )
                        TextButton(onClick = {
                            setScanPaused(false)
                            cameraError = null
                            importError = null
                        }) { Text("重试相机") }
                    } else {
                        QrCameraPreview(
                            scanPaused = scanPaused,
                            onCode = { code ->
                                setScanPaused(true)
                                importLink(code)
                            },
                            onFailure = {
                                setScanPaused(true)
                                cameraError = it
                            }
                        )
                    }
                } else {
                    Text(
                        "请在系统设置中允许使用相机，或直接粘贴配对链接。",
                        style = MaterialTheme.typography.bodySmall
                    )
                    TextButton(onClick = {
                        settingsError = null
                        val settings = Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.fromParts("package", context.packageName, null)
                        )
                        runCatching {
                            context.startActivity(settings)
                        }.onFailure {
                            settingsError = "无法打开应用设置，请手动前往系统设置开启相机权限，或直接粘贴配对链接。"
                        }
                    }) { Text("打开应用设置") }
                    settingsError?.let { msg ->
                        Text(
                            msg,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                        )
                    }
                }

                OutlinedTextField(
                    value = pasteText,
                    onValueChange = { pasteText = it },
                    label = { Text("粘贴配对或中继链接") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                if (importError != null) {
                    Text(
                        importError.orEmpty(),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                    )
                    if (hasCameraPerm && cameraError == null && isScanPaused) {
                        TextButton(onClick = {
                            importError = null
                            setScanPaused(false)
                        }) { Text("重新扫码") }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                onClick = { importLink(pasteText.trim()) },
                enabled = pasteText.isNotBlank()
            ) {
                Text("导入链接")
            }
        },
        dismissButton = {
            TextButton(onClick = ::dismissDialog) { Text("取消") }
        }
    )
}

@OptIn(ExperimentalGetImage::class)
@Composable
private fun QrCameraPreview(
    scanPaused: AtomicBoolean,
    onCode: (String) -> Unit,
    onFailure: (String) -> Unit
) {
    val lifecycleOwner = LocalLifecycleOwner.current
    val latestCode by rememberUpdatedState(onCode)
    val latestFailure by rememberUpdatedState(onFailure)
    val active = remember { AtomicBoolean(true) }
    val cameraExecutor = remember { Executors.newSingleThreadExecutor() }
    val barcodeScanner = remember {
        BarcodeScanning.getClient(
            BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        )
    }
    val preview = remember { Preview.Builder().build() }
    val analysis = remember {
        ImageAnalysis.Builder()
            .setTargetResolution(Size(1280, 720))
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .build()
    }
    var boundProvider by remember { mutableStateOf<ProcessCameraProvider?>(null) }

    DisposableEffect(Unit) {
        onDispose {
            active.set(false)
            analysis.clearAnalyzer()
            boundProvider?.unbind(preview, analysis)
            barcodeScanner.close()
            cameraExecutor.shutdown()
        }
    }

    AndroidView(
        factory = { context ->
            val previewView = PreviewView(context)
            val mainExecutor = ContextCompat.getMainExecutor(context)
            val provider = ProcessCameraProvider.getInstance(context)
            fun cameraReadFailed() {
                if (active.get() && scanPaused.compareAndSet(false, true)) {
                    latestFailure("相机未能读取二维码。请重试相机或粘贴配对链接。")
                }
            }

            provider.addListener({
                if (!active.get()) return@addListener
                runCatching {
                    val cameraProvider = provider.get()
                    preview.surfaceProvider = previewView.surfaceProvider
                    analysis.setAnalyzer(cameraExecutor) { frame ->
                        val mediaImage = frame.image
                        if (mediaImage == null || !active.get() || scanPaused.get()) {
                            frame.close()
                            return@setAnalyzer
                        }
                        runCatching {
                            val image = InputImage.fromMediaImage(mediaImage, frame.imageInfo.rotationDegrees)
                            barcodeScanner.process(image)
                                .addOnSuccessListener(mainExecutor) { barcodes ->
                                    val codes = barcodes.mapNotNull { it.rawValue }
                                    val code = codes.firstOrNull { isFastDeskUri(it) }
                                        ?: codes.firstOrNull()
                                    if (active.get() && code != null && scanPaused.compareAndSet(false, true)) {
                                        latestCode(code)
                                    }
                                }
                                .addOnFailureListener(mainExecutor) { cameraReadFailed() }
                                .addOnCompleteListener { frame.close() }
                        }.onFailure {
                            frame.close()
                            mainExecutor.execute { cameraReadFailed() }
                        }
                    }
                    cameraProvider.bindToLifecycle(
                        lifecycleOwner,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        analysis
                    )
                    boundProvider = cameraProvider
                }.onFailure {
                    latestFailure("相机无法启动。请重试相机或粘贴配对链接。")
                }
            }, mainExecutor)
            previewView
        },
        modifier = Modifier.fillMaxWidth().height(220.dp)
            .border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(12.dp))
    )
}

@Composable
fun QrGeneratorDialog(
    config: WorkspaceConfig,
    onDismiss: () -> Unit
) {
    val context = LocalContext.current
    val uriString = remember(config) {
        val payload = QrPayloadModel(
            v = 1,
            passphrase = config.passphrase,
            rendezvous_url = config.rendezvousUrl,
            relay_url = config.relayUrl,
            invite_code = config.inviteCode
        )
        val payloadJson = NativeCore.json.encodeToString(QrPayloadModel.serializer(), payload)
        val raw = NativeCore.buildQrUri(payloadJson)
        runCatching {
            NativeCore.json.decodeFromString(BuildQrResp.serializer(), raw).uri.orEmpty()
        }.getOrDefault("")
    }

    val qrBitmap = remember(uriString) {
        if (uriString.isEmpty()) null else generateQrBitmap(uriString, 512)
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("端到端工作区二维码") },
        text = {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                if (qrBitmap != null) {
                    Box(
                        modifier = Modifier
                            .background(androidx.compose.ui.graphics.Color.White, RoundedCornerShape(12.dp))
                            .padding(10.dp)
                    ) {
                        Image(
                            bitmap = qrBitmap.asImageBitmap(),
                            contentDescription = "FastDesk QR",
                            modifier = Modifier.size(200.dp)
                        )
                    }
                }
                Text(
                    "仅含零知识工作区密钥参数，扫码即可加入同房间。",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("FastDesk Join URI", uriString))
                onDismiss()
            }) {
                Text("复制链接")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("关闭") }
        }
    )
}

private enum class FastDeskUriKind { JOIN, RELAY }

private fun isFastDeskUri(uri: String): Boolean =
    runCatching { Uri.parse(uri.trim()).scheme }.getOrNull()
        .equals("fastdesk", ignoreCase = true)

private fun classifyFastDeskUri(uri: String): FastDeskUriKind? {
    val parsed = runCatching { Uri.parse(uri.trim()) }.getOrNull() ?: return null
    if (!parsed.scheme.equals("fastdesk", ignoreCase = true)) return null
    val host = parsed.host.orEmpty()
    val path = parsed.path.orEmpty()
    return when {
        host.equals("relay", ignoreCase = true) -> FastDeskUriKind.RELAY
        host.equals("join", ignoreCase = true) -> FastDeskUriKind.JOIN
        path.equals("/relay", ignoreCase = true) -> FastDeskUriKind.RELAY
        path.equals("/join", ignoreCase = true) -> FastDeskUriKind.JOIN
        else -> null
    }
}

private fun generateQrBitmap(text: String, size: Int): Bitmap? = runCatching {
    val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
    val bmp = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    for (x in 0 until size) {
        for (y in 0 until size) {
            bmp.setPixel(x, y, if (matrix.get(x, y)) AndroidColor.BLACK else AndroidColor.WHITE)
        }
    }
    bmp
}.getOrNull()
