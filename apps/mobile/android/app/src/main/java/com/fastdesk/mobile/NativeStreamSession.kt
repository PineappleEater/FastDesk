package com.fastdesk.mobile

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Serializes access to the process-wide native stream across screen instances. */
internal class NativeStreamSessionCoordinator(
    private val startNative: (String) -> String,
    private val stopNative: () -> Unit
) {
    private val dispatcher = Dispatchers.IO.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + dispatcher)
    private var owner: Session? = null

    inner class Session {
        @Volatile private var closed = false

        suspend fun <T> start(prepare: () -> String, onStarted: (String) -> T): T? =
            withContext(dispatcher) {
                if (closed) return@withContext null
                val request = prepare()
                ensureActive()
                if (closed) return@withContext null
                owner = this@Session
                onStarted(startNative(request))
            }

        suspend fun stop() = withContext(dispatcher) {
            stopIfOwned()
        }

        fun close(releaseInput: () -> Unit, cleanup: () -> Unit) {
            closed = true
            try {
                releaseInput()
            } finally {
                scope.launch {
                    try {
                        cleanup()
                    } finally {
                        stopIfOwned()
                    }
                }
            }
        }

        private fun stopIfOwned() {
            if (owner === this) {
                owner = null
                stopNative()
            }
        }
    }
}
