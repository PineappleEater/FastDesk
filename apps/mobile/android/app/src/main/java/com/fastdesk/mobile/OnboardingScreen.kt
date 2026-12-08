package com.fastdesk.mobile

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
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

            OutlinedTextField(
                value = config.passphrase,
                onValueChange = { onConfigChange(config.copy(passphrase = it)) },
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
                    .height(48.dp)
            ) {
                Text("进入加密工作区", fontWeight = FontWeight.SemiBold)
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                OutlinedButton(
                    onClick = { showScanner = true },
                    modifier = Modifier.weight(1f)
                ) {
                    Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("扫码加入")
                }

                OutlinedButton(
                    onClick = { showQrDialog = true },
                    enabled = config.passphrase.isNotEmpty(),
                    modifier = Modifier.weight(1f)
                ) {
                    Icon(Icons.Outlined.QrCode2, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("生成二维码")
                }
            }
        }
    }

    if (showScanner) {
        QrScannerDialog(
            onDismiss = { showScanner = false },
            onDetectedUri = { uri ->
                showScanner = false
                val trimmed = uri.trim()
                if (trimmed.startsWith("fastdesk://relay")) {
                    val raw = NativeCore.parseRelayUri(trimmed)
                    val parsed = runCatching {
                        NativeCore.json.decodeFromString(ParseRelayResp.serializer(), raw)
                    }.getOrNull()
                    if (parsed?.ok == true) {
                        onConfigChange(
                            config.copy(
                                relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                                rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                                inviteCode = parsed.access_token?.ifBlank { null } ?: config.inviteCode
                            )
                        )
                        errorMsg = null
                    } else {
                        errorMsg = parsed?.error ?: "无效的中继配置链接"
                    }
                    return@QrScannerDialog
                }
                val raw = NativeCore.parseQrUri(trimmed)
                val parsed = runCatching {
                    NativeCore.json.decodeFromString(ParseQrResp.serializer(), raw)
                }.getOrNull()
                if (parsed?.ok == true && parsed.passphrase != null) {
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
                } else {
                    errorMsg = parsed?.error ?: "无效的 FastDesk 二维码"
                }
            }
        )
    }

    if (showQrDialog) {
        QrGeneratorDialog(config = config, onDismiss = { showQrDialog = false })
    }
}

@OptIn(ExperimentalGetImage::class)
@Composable
fun QrScannerDialog(
    onDismiss: () -> Unit,
    onDetectedUri: (String) -> Unit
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

    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        hasCameraPerm = granted
    }

    val cameraExecutor = remember { Executors.newSingleThreadExecutor() }
    val barcodeScanner = remember { BarcodeScanning.getClient() }
    val isDisposed = remember { AtomicBoolean(false) }
    var boundCameraProvider by remember { mutableStateOf<ProcessCameraProvider?>(null) }

    DisposableEffect(Unit) {
        onDispose {
            isDisposed.set(true)
            runCatching { boundCameraProvider?.unbindAll() }
            runCatching { barcodeScanner.close() }
            cameraExecutor.shutdown()
        }
    }

    LaunchedEffect(Unit) {
        if (!hasCameraPerm) {
            launcher.launch(Manifest.permission.CAMERA)
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("扫描 FastDesk 二维码") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (hasCameraPerm) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(230.dp)
                            .border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(12.dp))
                    ) {
                        AndroidView(
                            factory = { ctx ->
                                val previewView = PreviewView(ctx)
                                val cameraProviderFuture = ProcessCameraProvider.getInstance(ctx)
                                var delivered = false

                                cameraProviderFuture.addListener({
                                    if (isDisposed.get()) return@addListener
                                    val cameraProvider = runCatching { cameraProviderFuture.get() }.getOrNull()
                                        ?: return@addListener
                                    if (isDisposed.get()) return@addListener
                                    boundCameraProvider = cameraProvider
                                    val preview = Preview.Builder().build().also {
                                        it.surfaceProvider = previewView.surfaceProvider
                                    }
                                    val analysis = ImageAnalysis.Builder()
                                        .setTargetResolution(Size(1280, 720))
                                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                        .build()
                                    analysis.setAnalyzer(cameraExecutor) { imageProxy ->
                                        val mediaImage = imageProxy.image
                                        if (mediaImage != null && !delivered && !isDisposed.get()) {
                                            val img = InputImage.fromMediaImage(
                                                mediaImage,
                                                imageProxy.imageInfo.rotationDegrees
                                            )
                                            barcodeScanner.process(img)
                                                .addOnSuccessListener { barcodes ->
                                                    if (isDisposed.get()) return@addOnSuccessListener
                                                    for (bc in barcodes) {
                                                        if (bc.format == Barcode.FORMAT_QR_CODE) {
                                                            val rawVal = bc.rawValue ?: continue
                                                            if (rawVal.startsWith("fastdesk://") && !delivered) {
                                                                delivered = true
                                                                onDetectedUri(rawVal)
                                                            }
                                                        }
                                                    }
                                                }
                                                .addOnCompleteListener { imageProxy.close() }
                                        } else {
                                            imageProxy.close()
                                        }
                                    }
                                    if (!isDisposed.get()) {
                                        runCatching {
                                            cameraProvider.unbindAll()
                                            cameraProvider.bindToLifecycle(
                                                lifecycleOwner,
                                                CameraSelector.DEFAULT_BACK_CAMERA,
                                                preview,
                                                analysis
                                            )
                                        }
                                    }
                                }, ContextCompat.getMainExecutor(ctx))
                                previewView
                            },
                            modifier = Modifier.fillMaxSize()
                        )
                    }
                } else {
                    Text(
                        "未授予相机权限，可直接粘贴桌面生成的 fastdesk://join 链接。",
                        style = MaterialTheme.typography.bodySmall
                    )
                }

                OutlinedTextField(
                    value = pasteText,
                    onValueChange = { pasteText = it },
                    label = { Text("或粘贴 fastdesk://join 或 relay 链接") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = { onDetectedUri(pasteText.trim()) },
                enabled = pasteText.trim().startsWith("fastdesk://")
            ) {
                Text("导入链接")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        }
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
