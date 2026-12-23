package com.fastdesk.mobile

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowCircleUp
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.*
import java.io.File

private enum class Phase { Idle, Checking, Current, Available, Downloading, Ready, Error }

@Composable
internal fun UpdateAction(button: @Composable (() -> Unit) -> Unit = { check ->
    LensButton(onClick = check) { Icon(Icons.Outlined.ArrowCircleUp, stringResource(R.string.check_update)) }
}) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val scope = rememberCoroutineScope()
    val current = remember { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
    var phase by remember { mutableStateOf(Phase.Idle) }
    var release by remember { mutableStateOf<AndroidRelease?>(null) }
    var file by remember { mutableStateOf<File?>(null) }
    var percent by remember { mutableIntStateOf(0) }
    var failure by remember { mutableIntStateOf(R.string.update_failed) }
    var job by remember { mutableStateOf<Job?>(null) }

    fun fail(message: Int) {
        failure = message
        phase = Phase.Error
    }

    fun install() {
        val apk = file
        if (apk == null || !apk.isFile) return fail(R.string.update_failed_download)
        runCatching { context.startActivity(installerIntent(context, apk)) }
            .onFailure { fail(R.string.update_installer_failed) }
    }

    val permission = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (phase == Phase.Ready && context.packageManager.canRequestPackageInstalls()) install()
    }

    fun startInstaller() {
        if (context.packageManager.canRequestPackageInstalls()) install()
        else runCatching {
            permission.launch(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + context.packageName)))
        }.onFailure { fail(R.string.update_permission) }
    }

    fun check() {
        phase = Phase.Checking
        job = scope.launch {
            try {
                val latest = withContext(Dispatchers.IO) { checkRelease() }
                release = latest
                if (!isNewerMobileVersion(current, latest.version)) phase = Phase.Current
                else if (context.packageName.endsWith(".preview")) fail(R.string.update_preview)
                else phase = Phase.Available
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                fail(R.string.update_failed)
            }
        }
    }

    fun download() {
        val latest = release ?: return
        percent = 0
        phase = Phase.Downloading
        job = scope.launch {
            try {
                file = withContext(Dispatchers.IO) {
                    downloadUpdate(context.applicationContext, latest) { percent = it }
                }
                phase = Phase.Ready
                // Never bring the installer to the front while another app is active.
                if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) startInstaller()
            } catch (e: CancellationException) {
                throw e
            } catch (_: IncompatibleUpdate) {
                fail(R.string.update_incompatible)
            } catch (_: InvalidUpdate) {
                fail(R.string.update_invalid)
            } catch (_: Exception) {
                fail(R.string.update_failed_download)
            }
        }
    }

    fun dismiss() {
        job?.cancel()
        phase = Phase.Idle
    }

    button { if (phase == Phase.Idle) check() }

    if (phase == Phase.Idle) return
    val busy = phase == Phase.Checking || phase == Phase.Downloading
    AlertDialog(
        onDismissRequest = { if (!busy) dismiss() },
        shape = RoundedCornerShape(16.dp),
        containerColor = MaterialTheme.colorScheme.surface,
        title = { Text(stringResource(R.string.check_update), style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                when (phase) {
                    Phase.Checking -> LinearProgressIndicator(Modifier.fillMaxWidth())
                    Phase.Current -> Text(stringResource(R.string.update_current, current))
                    Phase.Available -> {
                        Text(stringResource(R.string.update_ready, current, release?.version.orEmpty()))
                        Text(stringResource(R.string.update_size, (release?.bytes ?: 0L) / 1048576L))
                    }
                    Phase.Downloading -> {
                        Text(if (percent == 100) stringResource(R.string.update_verifying)
                            else stringResource(R.string.update_progress, percent))
                        LinearProgressIndicator(progress = { percent / 100f }, modifier = Modifier.fillMaxWidth())
                    }
                    Phase.Ready -> Text(stringResource(if (context.packageManager.canRequestPackageInstalls())
                        R.string.update_downloaded else R.string.update_permission))
                    Phase.Error -> Text(stringResource(failure))
                    Phase.Idle -> Unit
                }
            }
        },
        confirmButton = {
            when (phase) {
                Phase.Available -> TextButton(onClick = { download() }) { Text(stringResource(R.string.update_download)) }
                Phase.Ready -> TextButton(onClick = { startInstaller() }) { Text(stringResource(R.string.update_install)) }
                Phase.Error -> TextButton(onClick = {
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("$RELEASES/latest"))) }
                        .onSuccess { dismiss() }
                }) { Text(stringResource(R.string.open_releases)) }
                Phase.Current -> TextButton(onClick = { dismiss() }) { Text(stringResource(android.R.string.ok)) }
                else -> Unit
            }
        },
        dismissButton = {
            if (phase != Phase.Current) TextButton(onClick = { dismiss() }) { Text(stringResource(android.R.string.cancel)) }
        }
    )
}
