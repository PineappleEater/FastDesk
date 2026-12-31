package com.fastdesk.mobile

import android.content.Context
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.serialization.builtins.ListSerializer

private const val SAVED_TEXT = "stream_custom_macros_json"

/** Text the user types often. A tap types it on the computer. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SavedText(type: (String) -> Unit) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    val format = remember { ListSerializer(CustomMacro.serializer()) }
    var items by remember {
        mutableStateOf(prefs.getString(SAVED_TEXT, null)?.let { raw ->
            runCatching { NativeCore.json.decodeFromString(format, raw) }.getOrNull()
        }.orEmpty())
    }
    var adding by remember { mutableStateOf(false) }
    fun save(next: List<CustomMacro>) {
        items = next
        prefs.edit().putString(SAVED_TEXT, NativeCore.json.encodeToString(format, next)).apply()
    }
    Text(words("常用文字，轻点输入到电脑", "Saved text. Tap to type it on the computer"), style = MaterialTheme.typography.labelLarge)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items.forEach { item ->
            InputChip(selected = false, onClick = { type(item.command) }, shape = Corner.small,
                label = { Text(item.label, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 180.dp)) },
                trailingIcon = {
                    IconButton(onClick = { save(items - item) }, modifier = Modifier.size(24.dp)) {
                        Icon(Icons.Outlined.Close, words("删除 ${item.label}", "Delete ${item.label}"), Modifier.size(16.dp))
                    }
                })
        }
        AssistChip(onClick = { adding = true }, shape = Corner.small, label = { Text(words("添加", "Add")) },
            leadingIcon = { Icon(Icons.Outlined.Add, null, Modifier.size(16.dp)) })
    }
    if (!adding) return
    var name by remember { mutableStateOf("") }
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { adding = false }, shape = Corner.large,
        title = { Text(words("添加常用文字", "Add saved text")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text(words("要输入的文字", "Text to type")) })
                OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text(words("名称，可不填", "Name (optional)")) })
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotEmpty(), onClick = {
                save(items + CustomMacro("macro_${System.currentTimeMillis()}", name.trim().ifEmpty { text.take(12) }, text))
                adding = false
            }) { Text(words("保存", "Save")) }
        },
        dismissButton = { TextButton(onClick = { adding = false }) { Text(words("取消", "Cancel")) } }
    )
}
