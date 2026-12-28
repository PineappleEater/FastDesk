package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowCircleUp
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.*
import java.io.File
import java.util.Locale

private const val UPDATE_SUCCESS_TTL_MS = 4L * 60L * 60L * 1000L
private const val UPDATE_RETRY_TTL_MS = 60L * 1000L

@Stable
internal class AppUpdateState(val currentVersion: String) {
    var release by mutableStateOf<AndroidRelease?>(null)
        private set
    var checking by mutableStateOf(false)
        private set
    private var lastSuccessAt = 0L
    private var lastFailureAt = 0L

    val updateAvailable: Boolean
        get() = release?.let { runCatching { isNewerMobileVersion(currentVersion, it.version) }.getOrDefault(false) } == true

    fun recordRelease(latest: AndroidRelease) {
        release = latest
        lastSuccessAt = SystemClock.elapsedRealtime()
        lastFailureAt = 0L
    }

    suspend fun checkIfNeeded(force: Boolean = false): AndroidRelease? {
        if (checking) return release
        val now = SystemClock.elapsedRealtime()
        if (!force) {
            if (lastSuccessAt > 0L && now - lastSuccessAt < UPDATE_SUCCESS_TTL_MS) return release
            if (lastFailureAt > 0L && now - lastFailureAt < UPDATE_RETRY_TTL_MS) return release
        }
        checking = true
        return try {
            val latest = withContext(Dispatchers.IO) { checkRelease() }
            recordRelease(latest)
            latest
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            lastFailureAt = SystemClock.elapsedRealtime()
            if (force) throw IllegalStateException("update check failed")
            release
        } finally {
            checking = false
        }
    }
}

internal val LocalAppUpdates = compositionLocalOf<AppUpdateState?> { null }

@Composable
internal fun rememberAppUpdateState(context: Context): AppUpdateState {
    val current = remember(context) {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
            .getOrDefault("")
    }
    val state = remember(current) { AppUpdateState(current) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(state) {
        state.checkIfNeeded(force = false)
    }
    LifecycleResumeEffect(state) {
        val job = scope.launch { state.checkIfNeeded(force = false) }
        onPauseOrDispose { job.cancel() }
    }
    return state
}

@Composable
internal fun UpdateBadgeDot(modifier: Modifier = Modifier) {
    Box(
        modifier
            .size(8.dp)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.primary)
            .border(1.5.dp, MaterialTheme.colorScheme.surface, CircleShape)
    )
}

private enum class Phase { Idle, Checking, Current, Available, Downloading, Ready, Error }

@Composable
internal fun UpdateAction(button: @Composable (() -> Unit) -> Unit = { check ->
    val hasUpdate = LocalAppUpdates.current?.updateAvailable == true
    LensButton(onClick = check) {
        Box {
            Icon(Icons.Outlined.ArrowCircleUp, stringResource(R.string.check_update))
            if (hasUpdate) {
                UpdateBadgeDot(
                    Modifier
                        .align(Alignment.TopEnd)
                        .offset(x = 2.dp, y = (-2).dp)
                )
            }
        }
    }
}) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val sharedUpdates = LocalAppUpdates.current
    val scope = rememberCoroutineScope()
    val current = remember(sharedUpdates) {
        sharedUpdates?.currentVersion?.takeIf { it.isNotEmpty() }
            ?: context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()
    }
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

    fun openFromCachedOrCheck() {
        val cached = sharedUpdates?.release
        if (cached != null && sharedUpdates.updateAvailable) {
            release = cached
            if (context.packageName.endsWith(".preview")) fail(R.string.update_preview)
            else phase = Phase.Available
            return
        }
        phase = Phase.Checking
        job = scope.launch {
            try {
                val latest = withContext(Dispatchers.IO) { checkRelease() }
                sharedUpdates?.recordRelease(latest)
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

    button { if (phase == Phase.Idle) openFromCachedOrCheck() }

    if (phase == Phase.Idle) return
    val busy = phase == Phase.Checking || phase == Phase.Downloading
    val isZh = remember(context) {
        val lang = AppLanguage.current(context)
        lang == AppLanguage.CHINESE || (lang == AppLanguage.SYSTEM && Locale.getDefault().language.startsWith("zh"))
    }
    AlertDialog(
        onDismissRequest = { if (!busy) dismiss() },
        shape = Corner.large,
        containerColor = MaterialTheme.colorScheme.surface,
        title = { Text(stringResource(R.string.check_update), style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                when (phase) {
                    Phase.Checking -> LinearProgressIndicator(Modifier.fillMaxWidth())
                    Phase.Current -> Text(stringResource(R.string.update_current, current))
                    Phase.Available -> {
                        Text(stringResource(R.string.update_ready, current, release?.version.orEmpty()))
                        val notes = release?.localizedNotes(isZh).orEmpty()
                        if (notes.isNotEmpty()) {
                            Box(
                                Modifier
                                    .fillMaxWidth()
                                    .heightIn(max = 180.dp)
                                    .verticalScroll(rememberScrollState())
                            ) {
                                Text(
                                    notes,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                        }
                        Text(
                            stringResource(R.string.update_size, ((release?.bytes ?: 0L) / 1048576L).coerceAtLeast(1L)),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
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
