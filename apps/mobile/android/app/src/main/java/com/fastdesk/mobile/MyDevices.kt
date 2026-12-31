package com.fastdesk.mobile

import android.content.SharedPreferences
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.*
import org.json.JSONObject

internal class WorkspaceVault(private val prefs: SharedPreferences) {
    private val alias = "fastdesk_personal_devices_v1"
    private val key: SecretKey by lazy {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        store.getKey(alias, null) as? SecretKey ?: KeyGenerator.getInstance("AES", "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build())
            generateKey()
        }
    }
    private fun read(name: String): String? {
        val data = Base64.decode(prefs.getString(name, null) ?: return null, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, data, 0, 12))
        cipher.updateAAD(name.toByteArray())
        return String(cipher.doFinal(data, 12, data.size - 12), Charsets.UTF_8)
    }
    private fun write(name: String, value: String) {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(name.toByteArray())
        val encoded = Base64.encodeToString(cipher.iv + cipher.doFinal(value.toByteArray()), Base64.NO_WRAP)
        check(prefs.edit().putString(name, encoded).commit() && read(name) == value)
    }
    fun load(): JSONObject {
        val identity = read("device.key") ?: NativeCore.generateDeviceIdentity().also { write("device.key", it) }
        check(NativeCore.setDeviceIdentity(identity))
        return read("device.config")?.let { JSONObject(it) } ?: JSONObject()
    }
    fun save(config: WorkspaceConfig) {
        write("device.config", config.settingsJson().put("trust_token", config.trustToken).toString())
        prefs.edit().remove("passphrase").remove("trust_token").remove("invite_code")
            .remove("relay_url").remove("rendezvous_url").apply()
    }
}

private fun WorkspaceConfig.settingsJson() = JSONObject().put("passphrase",passphrase)
    .put("invite_code",inviteCode).put("rendezvous_url",rendezvousUrl)
    .put("relay_url",relayUrl).put("device_group_id",groupId)

private fun JSONObject.rows(key: String): List<JSONObject> {
    val a = optJSONArray(key) ?: return emptyList()
    return (0 until a.length()).map { a.getJSONObject(it) }
}

class PersonalDevices(private val prefs: SharedPreferences, private val scope: CoroutineScope) {
    var visible by mutableStateOf(false)
    var view by mutableStateOf(JSONObject())
    var code by mutableStateOf("")
    var link by mutableStateOf("")
    var issue by mutableStateOf("")
    private var running: Job? = null
    private var later by mutableStateOf(emptySet<String>())
    /** A waiting device the user has not answered or put off. */
    val asking: JSONObject? get() = if (visible || view.optBoolean("offline")) null else
        view.rows("requests").firstOrNull { it.optString("request_id") !in later }
    fun answer(row: JSONObject, action: String?, config: WorkspaceConfig) {
        val id = row.getString("request_id")
        later = later + id
        if (action != null) send(action,config,edit = JSONObject().put("target",row.getString("identity")).put("request_id",id))
    }
    var guestPeer by mutableStateOf<PeerDevice?>(null)
    private var guestConfig: WorkspaceConfig? = null
    var connectGuest: (PeerDevice, WorkspaceConfig) -> Unit = { _, _ -> }
    fun openGuest() {
        connectGuest(guestPeer ?: return,guestConfig ?: return)
        close()
    }
    var install: (WorkspaceConfig, String) -> Unit = { _, _ -> }

    fun hosts(peers: List<PeerDevice>, config: WorkspaceConfig): List<PeerDevice> {
        if (config.groupId.isBlank()) return peers
        if (view.optString("group_id") != config.groupId || !view.optBoolean("admitted")) return emptyList()
        return view.rows("members").mapNotNull { row ->
            val profile = row.getJSONObject("profile")
            val os = profile.optString("platform")
            if (row.optBoolean("is_self") || os !in setOf("macos","windows","linux")) return@mapNotNull null
            val id = row.getString("endpoint")
            val name = profile.optString("note").ifBlank { profile.getString("name") }
            peers.find { it.endpoint_id == id }?.copy(hostname = name)
                ?: PeerDevice(id, name, os, id, online = false, link_mode = "offline")
        }
    }

    fun accept(uri: String, config: WorkspaceConfig): Boolean {
        if (!uri.startsWith("fastdesk://join?data=") || uri.length > 16384) return false
        val data = runCatching {
            JSONObject(String(Base64.decode(uri.substringAfter("?data="), Base64.URL_SAFE or Base64.NO_WRAP), Charsets.UTF_8))
        }.getOrNull() ?: return false
        if (data.optInt("v") == 3) {
            val secret = data.optString("guest_secret")
            val ep = data.optString("endpoint")
            if (secret.length != 64 || ep.length != 64 ||
                data.optLong("expires_at") - System.currentTimeMillis()/1000 !in 1L..300L) return false
            close()
            val addrs = data.optJSONArray("direct_addrs")
            guestPeer = PeerDevice(ep,data.optString("name"),data.optString("os"),ep,
                direct_addrs = (0 until (addrs?.length() ?: 0)).map { addrs!!.optString(it) },
                relay_url = if (data.isNull("relay_url")) "" else data.optString("relay_url"),link_mode = "guest")
            guestConfig = WorkspaceConfig(passphrase = secret)
            visible = true
            return true
        }
        if (data.optInt("v") != 2) return false
        visible = true
        send("join",config,uri)
        return true
    }

    fun close() {
        running?.cancel()
        link = ""
        code = ""
        visible = false
        guestPeer = null
        guestConfig = null
    }

    fun send(action: String, config: WorkspaceConfig, uri: String = "", edit: JSONObject = JSONObject()) {
        if (action == "refresh" && (running?.isActive == true || link.isNotEmpty() || guestPeer != null)) return
        running?.cancel()
        issue = ""
        link = ""
        code = ""
        running = scope.launch {
            try {
                var verb = action
                var rid = ""
                while (isActive) {
                    val result = withContext(Dispatchers.IO) {
                        val payload = JSONObject().put("action",verb).put("uri",uri).put("request_id",rid)
                            .put("settings",config.settingsJson()).put("edit",edit)
                            .put("profile",JSONObject().put("name",Build.MODEL.take(60)).put("platform","android"))
                        prefs.getString("directory." + config.groupId, null)?.let { payload.put("replica", JSONObject(it)) }
                        JSONObject(NativeCore.deviceGroupAction(payload.toString()))
                    }
                    check(result.optBoolean("ok")) { result.optString("error") }
                    if (result.optBoolean("pending")) {
                        rid = result.getString("request_id")
                        code = rid.take(8)
                        verb = "poll"
                        delay(2200)
                        continue
                    }
                    val next = result.getJSONObject("view")
                    val id = next.getString("group_id")
                    result.optJSONObject("settings")?.let { s ->
                        val cfg = WorkspaceConfig(s.getString("passphrase"), s.getString("rendezvous_url"),
                            s.getString("relay_url"),s.getString("invite_code"), groupId = id)
                        val ns = withContext(Dispatchers.IO) {
                            JSONObject(NativeCore.deriveWorkspaceJson(cfg.passphrase)).getString("namespace_id")
                        }
                        install(cfg, ns)
                    }
                    prefs.edit().putString("directory." + id, result.getJSONObject("replica").toString()).apply()
                    view = next
                    if (!next.optBoolean("offline")) {
                        val pending = next.rows("requests").map { it.getString("request_id") }
                        // My devices lists the same requests, so they count as shown there.
                        later = if (visible) pending.toSet() else later intersect pending.toSet()
                    }
                    code = ""
                    link = result.optString("link")
                    if (action == "join" || action == "recover") visible = false
                    break
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                issue = e.message.orEmpty()
                code = ""
                // The answer came from the join request dialog, so show why it failed.
                if (action == "approve" || action == "reject") visible = true
            }
        }
    }
}

@Composable
internal fun JoinRequestDialog(devices: PersonalDevices, cfg: WorkspaceConfig, row: JSONObject) {
    AlertDialog(onDismissRequest = { devices.answer(row,null,cfg) },
        title = { Text(words("新设备想加入“我的设备”","A new device wants to join My devices")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(row.getJSONObject("profile").getString("name"))
                Text(row.getString("request_id").take(8), style = MaterialTheme.typography.headlineSmall,
                    fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace)
                Text(words("请核对新设备上的代码是否相同。加入后，它可以控制你的电脑。如果不是你在添加，请拒绝。",
                    "Check that the new device shows the same code. Once added, it can control your computers. Decline if you did not start this."))
            }
        },
        confirmButton = { TextButton(onClick = { devices.answer(row,"approve",cfg) }) { Text(words("允许","Allow")) } },
        dismissButton = {
            Row {
                TextButton(onClick = { devices.answer(row,null,cfg) }) { Text(words("稍后","Later")) }
                TextButton(onClick = { devices.answer(row,"reject",cfg) }) { Text(words("拒绝","Decline")) }
            }
        })
}

@Composable
internal fun MyDevicesDialog(devices: PersonalDevices, cfg: WorkspaceConfig) {
    val clipboard = LocalClipboardManager.current
    var scanning by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf("") }
    var note by remember { mutableStateOf("") }
    var group by remember { mutableStateOf("") }
    var recovery by remember { mutableStateOf("") }
    fun act(row: JSONObject, action: String, updates: JSONObject = JSONObject()) {
        devices.send(action,cfg,edit = updates.put("target",row.getString("identity"))
            .put("request_id",row.getString("request_id")))
        confirm = ""
        editing = ""
    }
    AlertDialog(onDismissRequest = { devices.close() }, title = { Text(words("我的设备","My devices")) },
        confirmButton = { TextButton(onClick = { devices.close() }) { Text(words("完成","Done")) } },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                devices.guestPeer?.let { host ->
                    Text(words("仅本次连接，不加入我的设备。","One session only. No devices are added."))
                    Button(onClick = { devices.openGuest() }) { Text(words("临时连接 ","Connect once to ") + host.hostname) }
                }
                if (devices.issue.isNotEmpty()) Text(devices.issue, color = MaterialTheme.colorScheme.error)
                if (devices.code.isNotEmpty()) Text(words("请在已有设备上确认 · ","Approve on another device · ") + devices.code)
                if (devices.view.optBoolean("offline")) Text(words("离线 · 上次同步","Offline · saved devices"))
                if (devices.view.has("admitted") && !devices.view.optBoolean("admitted")) Text(words("已移除，请重新扫码","Removed. Scan to join again."))
                devices.view.rows("requests").forEach { row ->
                    Text(row.getJSONObject("profile").getString("name") + " · " + row.getString("request_id").take(8))
                    Row {
                        Button(onClick = { act(row, "approve") }) { Text(words("允许加入","Allow")) }
                        TextButton(onClick = { act(row, "reject") }) { Text(words("拒绝","Decline")) }
                    }
                }
                TextButton(onClick = { scanning = true }) { Text(words("扫码加入","Scan to join")) }
                if (cfg.groupId.isEmpty()) {
                    if (cfg.passphrase.isNotBlank()) Text(words("启用后原有设备需要重新扫码。","Pair existing devices again after enabling sync."))
                    Button(onClick = { devices.send("create",cfg) }) { Text(words("启用同步","Enable sync")) }
                } else if (devices.view.optBoolean("admitted")) {
                    Button(onClick = { devices.send("invite",cfg) }) { Text(words("邀请新设备","Invite device")) }
                }
                if (devices.link.isNotEmpty()) {
                    if (devices.link.startsWith("fastdesk://")) {
                        val bitmap = remember(devices.link) { generateQrBitmap(devices.link, 720) }
                        bitmap?.let {
                            Image(
                                it.asImageBitmap(),
                                "QR",
                                Modifier.fillMaxWidth().heightIn(max = 240.dp),
                                contentScale = androidx.compose.ui.layout.ContentScale.Fit
                            )
                        }
                        Text(words("五分钟内扫码，在已有设备上确认。","Scan within five minutes, then approve."))
                    } else Text(words("恢复密钥请离线保管，切勿分享。","Store the recovery key offline. Never share it."))
                    TextButton(onClick = { clipboard.setText(AnnotatedString(devices.link)) }) { Text(words("复制","Copy")) }
                }
                devices.view.rows("members").forEach { row ->
                    val p = row.getJSONObject("profile")
                    val id = row.getString("identity")
                    BoxWithConstraints(Modifier.fillMaxWidth()) {
                        val stackMember = maxWidth < 260.dp || androidx.compose.ui.platform.LocalDensity.current.fontScale >= 1.3f
                        val nameBtn: @Composable (Modifier) -> Unit = { m ->
                            TextButton(modifier = m, contentPadding = PaddingValues(horizontal = 4.dp, vertical = 4.dp), onClick = {
                                note = p.optString("note"); group = p.optString("group")
                                editing = if (editing == id) "" else id
                            }) { Text(p.optString("note").ifBlank { p.getString("name") }, maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) }
                        }
                        val favBtn: @Composable () -> Unit = {
                            IconButton(modifier = Modifier.size(40.dp), onClick = { act(row,"profile",JSONObject().put("favorite",!p.optBoolean("favorite"))) }) {
                                Text(if (p.optBoolean("favorite")) "★" else "☆")
                            }
                        }
                        val removeBtn: @Composable () -> Unit = {
                            if (!row.optBoolean("is_self")) TextButton(contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp), onClick = { confirm = id }) {
                                Text(words("移除","Remove"), color = MaterialTheme.colorScheme.error)
                            }
                        }
                        if (stackMember) {
                            Column(Modifier.fillMaxWidth()) {
                                nameBtn(Modifier.fillMaxWidth())
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                    favBtn()
                                    removeBtn()
                                }
                            }
                        } else {
                            Row(Modifier.fillMaxWidth(), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                nameBtn(Modifier.weight(1f))
                                favBtn()
                                removeBtn()
                            }
                        }
                    }
                    if (editing == id) {
                        OutlinedTextField(note, {note = it}, label = { Text(words("备注名","Name")) })
                        OutlinedTextField(group, {group = it}, label = { Text(words("分组","Group")) })
                        Button(onClick = { act(row,"profile",JSONObject().put("note",note).put("group",group)) }) { Text(words("保存","Save")) }
                    }
                    if (confirm == id) {
                        Text(words("移除后原恢复密钥失效。","Removal invalidates your recovery key."))
                        Button(onClick = { act(row,"remove") }) { Text(words("确认移除","Confirm removal")) }
                    }
                }
                if (devices.view.optBoolean("admitted")) TextButton(onClick = {
                    if (confirm == "backup") { devices.send("backup",cfg); confirm = "" } else confirm = "backup"
                }) { Text(if (confirm == "backup") words("确认替换旧密钥","Replace old key") else words("生成恢复密钥","New recovery key")) }
                OutlinedTextField(recovery,{ recovery = it },label = {Text(words("恢复密钥","Recovery key"))},visualTransformation = PasswordVisualTransformation())
                if (recovery.startsWith("FD-RECOVER-")) {
                    Text(words("恢复将移除其他所有设备","Restoring removes all other devices"))
                    Button(onClick = { devices.send("recover",cfg,recovery); recovery = "" }) { Text(words("确认恢复","Restore")) }
                }
            }
        })
    if (scanning) QrScannerDialog(onDismiss = { scanning = false }, onDetectedUri = {
        if (devices.accept(it.trim(),cfg)) null else words("请使用新版邀请","Use a current invitation")
    })
}
