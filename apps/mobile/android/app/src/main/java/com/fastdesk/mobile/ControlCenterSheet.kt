package com.fastdesk.mobile

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ControlCenterSheet(
    hostName: String,
    hostOs: String,
    linkBadge: String,
    sidecarBaseUrl: String,
    trustToken: String,
    options: StreamSessionOptions,
    onOptionsChange: (StreamSessionOptions) -> Unit,
    onSendShortcut: (String) -> Unit,
    onDisconnect: () -> Unit,
    onDismiss: () -> Unit
) {
    val scope = rememberCoroutineScope()
    var dpiOptions by remember { mutableStateOf(listOf(100, 125, 150, 175, 200)) }
    var notice by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) {
        if (hostOs.equals("windows", ignoreCase = true)) {
            val raw = withContext(Dispatchers.IO) {
                NativeCore.sidecarGetDisplayScale(sidecarBaseUrl, trustToken)
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                onOptionsChange(options.copy(dpiPercent = parsed.percent))
                if (parsed.available.isNotEmpty()) {
                    dpiOptions = parsed.available.filter { it in 100..250 }
                }
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text(hostName, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                    Text(
                        "$hostOs · $linkBadge",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Button(
                    onClick = {
                        onDismiss()
                        onDisconnect()
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)
                ) {
                    Text("断开连接")
                }
            }

            HorizontalDivider()

            Text("画质预设", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                StreamPreset.entries.forEach { preset ->
                    FilterChip(
                        selected = options.preset == preset,
                        onClick = {
                            onOptionsChange(
                                options.copy(
                                    preset = preset,
                                    fps = preset.fps,
                                    chroma444 = preset.chroma444
                                )
                            )
                        },
                        label = { Text(preset.title) },
                        modifier = Modifier.fillMaxWidth()
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("帧率上限")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(60, 120).forEach { fpsVal ->
                        FilterChip(
                            selected = options.fps == fpsVal,
                            onClick = { onOptionsChange(options.copy(fps = fpsVal)) },
                            label = { Text("${fpsVal}Hz") }
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text("HEVC 10-bit 4:4:4 无损文字")
                    Text(
                        if (options.chroma444) "开启真彩 4:4:4 采样" else "标准 4:2:0 省流量采样",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(
                    checked = options.chroma444,
                    onCheckedChange = { onOptionsChange(options.copy(chroma444 = it)) }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text("远端隐私屏 (黑屏防窥)")
                    Text(
                        "被控端物理显示器关闭显示",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(
                    checked = options.privacyScreen,
                    onCheckedChange = { enabled ->
                        val prev = options.privacyScreen
                        onOptionsChange(options.copy(privacyScreen = enabled))
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSetPrivacy(sidecarBaseUrl, trustToken, enabled)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            if (res?.ok == true) {
                                notice = if (enabled) "远端隐私屏已开启" else "远端显示器已恢复"
                            } else {
                                onOptionsChange(options.copy(privacyScreen = prev))
                                notice = res?.error ?: "远端隐私屏切换失败"
                            }
                        }
                    }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("静音本机播放")
                Switch(
                    checked = options.localAudioMuted,
                    onCheckedChange = { onOptionsChange(options.copy(localAudioMuted = it)) }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("静音被控主机扬声器")
                Switch(
                    checked = options.hostAudioMuted,
                    onCheckedChange = { muted ->
                        val prev = options.hostAudioMuted
                        onOptionsChange(options.copy(hostAudioMuted = muted))
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(
                                    sidecarBaseUrl,
                                    trustToken,
                                    "mute_host",
                                    if (muted) 1 else 0
                                )
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            if (res?.ok != true) {
                                onOptionsChange(options.copy(hostAudioMuted = prev))
                                notice = res?.error ?: "主机静音设置失败"
                            }
                        }
                    }
                )
            }

            if (hostOs.equals("windows", ignoreCase = true)) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Windows DPI 缩放", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        dpiOptions.forEach { pct ->
                            FilterChip(
                                selected = options.dpiPercent == pct,
                                onClick = {
                                    val prev = options.dpiPercent
                                    onOptionsChange(options.copy(dpiPercent = pct))
                                    scope.launch {
                                        val raw = withContext(Dispatchers.IO) {
                                            NativeCore.sidecarSetDisplayScale(sidecarBaseUrl, trustToken, pct)
                                        }
                                        val res = runCatching {
                                            NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), raw)
                                        }.getOrNull()
                                        if (res?.ok == true) {
                                            notice = "远端 DPI 已设为 $pct%"
                                        } else {
                                            onOptionsChange(options.copy(dpiPercent = prev))
                                            notice = res?.error ?: "设置远端 DPI 失败"
                                        }
                                    }
                                },
                                label = { Text("$pct%") }
                            )
                        }
                    }
                }
            }

            Text("远端系统快捷操作", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedButton(
                    onClick = {
                        onSendShortcut("ctrl_alt_del")
                        onDismiss()
                    },
                    modifier = Modifier.weight(1f)
                ) {
                    Text("Ctrl+Alt+Del", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(sidecarBaseUrl, trustToken, "taskmgr", -1)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            notice = if (res?.ok == true) "已发送任务管理器指令" else (res?.error ?: "发送指令失败")
                        }
                    },
                    modifier = Modifier.weight(1f)
                ) {
                    Text("任务管理器", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(sidecarBaseUrl, trustToken, "lock", -1)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            notice = if (res?.ok == true) "远端已锁屏" else (res?.error ?: "锁屏指令失败")
                        }
                    },
                    modifier = Modifier.weight(1f)
                ) {
                    Text("锁屏", fontSize = 12.sp)
                }
            }

            if (notice != null) {
                Text(
                    notice ?: "",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary
                )
            }
        }
    }
}
