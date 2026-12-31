package com.fastdesk.mobile

import android.graphics.Bitmap
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Green while the computer can be reached. It stands before the name instead of a word. */
@Composable
internal fun OnlineDot(online: Boolean) {
    val state = if (online) words("在线", "Online") else words("离线", "Offline")
    Box(Modifier.size(8.dp).clip(CircleShape)
        .background(if (online) Color(0xFF19B365) else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = .5f))
        .semantics { contentDescription = state })
}

/** Everything that needs no desktop, for one computer. The tools page of the iPhone app has the
 * same parts in the same order. */
@Composable
internal fun PeerTools(
    peer: PeerDevice, picture: Bitmap?, onDismiss: () -> Unit,
    terminal: () -> Unit, files: () -> Unit, clipboard: () -> Unit, unlock: () -> Unit,
    send: (action: String, done: String) -> Unit
) {
    var asking by remember { mutableStateOf<PowerAction?>(null) }
    val large = LocalDensity.current.fontScale >= 1.5f
    val scheme = MaterialTheme.colorScheme
    val mac = peer.isMacOs()
    GlassSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())
            .padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp)) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val thumbW = minOf(136.dp, maxWidth * 0.36f)
                val thumbH = thumbW * 0.625f
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Box(Modifier.size(thumbW, thumbH).clip(Corner.medium).background(scheme.onSurface.copy(alpha = .08f)),
                        contentAlignment = Alignment.Center) {
                        Crossfade(picture, animationSpec = tween(250), label = "Picture") { image ->
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                if (image != null) Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                else Icon(if (mac) Icons.Outlined.LaptopMac else Icons.Outlined.DesktopWindows, null,
                                    Modifier.size(28.dp), tint = scheme.onSurfaceVariant)
                            }
                        }
                    }
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OnlineDot(peer.online)
                            Text(peer.hostname, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                                maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                        Text(peer.os + " · " + if (peer.online) mobileRouteLabel(peer.link_mode, peer.rtt_ms) else words("离线", "Offline"),
                            style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                    }
                }
            }
            Section(words("打开", "Open"), peer.online) {
                val cards = listOf<@Composable (Modifier) -> Unit>(
                    { ToolCard(Icons.Outlined.Terminal, words("终端", "Terminal"), words("在电脑上运行命令", "Run commands"), peer.online, it, terminal) },
                    { ToolCard(Icons.Outlined.Folder, words("文件", "Files"), words("浏览、上传和下载", "Browse and transfer"), peer.online, it, files) },
                    { ToolCard(Icons.Outlined.ContentPaste, words("剪贴板", "Clipboard"), words("两边互相传送", "Send either way"), peer.online, it, clipboard) },
                    {
                        ToolCard(Icons.Outlined.Memory, if (mac) words("活动监视器", "Activity Monitor") else words("任务管理器", "Task Manager"),
                            words("在电脑上打开", "Opens on the computer"), peer.online, it) {
                            send("taskmgr", if (mac) words("已在电脑上打开活动监视器", "Activity Monitor opened")
                                else words("已在电脑上打开任务管理器", "Task Manager opened"))
                        }
                    }
                )
                cards.chunked(if (large) 1 else 2).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { row.forEach { it(Modifier.weight(1f)) } }
                }
            }
            Section(words("这台电脑", "This computer"), peer.online) {
                val tiles = listOfNotNull<@Composable (Modifier) -> Unit>(
                    if (peer.isWindows() && !mac) ({ PowerTile(Icons.Outlined.LockOpen, words("解锁", "Unlock"), peer.online, it, unlock) }) else null,
                    { PowerTile(Icons.Outlined.Lock, words("锁屏", "Lock"), peer.online, it) { send("lock", words("已锁屏", "Locked")) } },
                    { PowerTile(Icons.Outlined.Bedtime, PowerAction.SLEEP.button, peer.online, it) { asking = PowerAction.SLEEP } },
                    { PowerTile(Icons.Outlined.RestartAlt, PowerAction.RESTART.button, peer.online, it) { asking = PowerAction.RESTART } }
                )
                tiles.chunked(if (large) 2 else tiles.size).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { row.forEach { it(Modifier.weight(1f)) } }
                }
            }
        }
    }
    asking?.let { action ->
        PowerQuestion(action, dismiss = { asking = null }) {
            asking = null
            send(action.wire, action.done)
        }
    }
}

/** Sleep and Restart ask first, with the desktop open or not. */
@Composable
internal fun PowerQuestion(action: PowerAction, dismiss: () -> Unit, confirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss, shape = Corner.large,
        title = { Text(action.question) },
        text = { Column(Modifier.verticalScroll(rememberScrollState())) { Text(action.message) } },
        confirmButton = { TextButton(onClick = confirm) { Text(action.button, color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = dismiss) { Text(words("取消", "Cancel")) } }
    )
}

@Composable
private fun Section(title: String, on: Boolean, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().alpha(if (on) 1f else .45f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        content()
    }
}

@Composable
private fun ToolCard(icon: ImageVector, title: String, detail: String, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier.fillMaxWidth().clip(Corner.medium).background(scheme.onSurface.copy(alpha = .08f))
        .clickable(on, role = Role.Button, onClick = onClick).padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon(icon, null, Modifier.size(24.dp), tint = scheme.primary)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun PowerTile(icon: ImageVector, title: String, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    PanelTile(icon, title, modifier, enabled = on, onClick = onClick)
}
