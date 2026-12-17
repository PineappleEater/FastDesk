package com.fastdesk.mobile

import android.content.Context
import android.hardware.input.InputManager
import android.os.Build
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * Activity-scoped bus allowing MainActivity's dispatchKeyEvent / dispatchGenericMotionEvent
 * to route physical controller events directly to the active StreamScreen gamepad forwarder.
 */
internal object CoreGamepadEventBus {
    @Volatile
    var activeForwarder: CoreGamepadForwarder? = null

    fun dispatchKey(event: KeyEvent): Boolean =
        activeForwarder?.onKeyEvent(event) == true

    fun dispatchMotion(event: MotionEvent): Boolean =
        activeForwarder?.onGenericMotionEvent(event) == true
}

@Serializable
private data class GamepadRumblePollResp(
    val ok: Boolean = false,
    val has_rumble: Boolean = false,
    val slot: Int = 0,
    val low: Int = 0,
    val high: Int = 0
)

internal class CoreGamepadForwarder(private val appContext: Context) {
    var connectedCount by mutableIntStateOf(0)
        private set

    private class SlotState(
        var deviceId: Int = -1,
        var arrived: Boolean = false,
        var arriving: Boolean = false,
        var seq: Int = 0,
        var buttons: Int = 0,
        var hatButtons: Int = 0,
        var lt: Int = 0,
        var rt: Int = 0,
        var lx: Int = 0,
        var ly: Int = 0,
        var rx: Int = 0,
        var ry: Int = 0
    ) {
        fun reset() {
            deviceId = -1
            arrived = false
            arriving = false
            seq = 0
            buttons = 0
            hatButtons = 0
            lt = 0
            rt = 0
            lx = 0
            ly = 0
            rx = 0
            ry = 0
        }
    }

    private val lock = Any()
    private val slots = Array(4) { SlotState() }
    @Volatile
    private var sessionActive = false

    fun setSessionActive(active: Boolean) {
        sessionActive = active
        if (!active) {
            releaseAllSlots()
        } else {
            scanConnectedGamepads()
        }
    }

    private fun isGamepadSource(sources: Int): Boolean =
        (sources and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (sources and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK

    private fun isPhysicalGamepad(device: InputDevice?): Boolean {
        if (device == null || device.isVirtual) return false
        if (!isGamepadSource(device.sources)) return false
        val hasButtons = device.hasKeys(
            KeyEvent.KEYCODE_BUTTON_A,
            KeyEvent.KEYCODE_BUTTON_B,
            KeyEvent.KEYCODE_BUTTON_START
        ).any { it }
        val hasSticks = device.motionRanges.any {
            it.axis == MotionEvent.AXIS_X || it.axis == MotionEvent.AXIS_Z
        }
        return hasButtons || hasSticks
    }

    @Suppress("DEPRECATION")
    private fun deviceVibrator(device: InputDevice): Vibrator? {
        return if (Build.VERSION.SDK_INT >= 31) {
            device.vibratorManager.defaultVibrator.takeIf { it.hasVibrator() }
        } else {
            device.vibrator.takeIf { it.hasVibrator() }
        }
    }

    private fun detectKindAndCaps(device: InputDevice): Pair<Int, Int> {
        val name = device.name.lowercase()
        val kind = when {
            device.vendorId == 0x054C && ("dualsense" in name || device.productId >= 0x0CE6) -> 3
            device.vendorId == 0x054C || "dualshock" in name || "wireless controller" in name -> 2
            else -> 1 // Xbox360 XUSB
        }
        val caps = if (deviceVibrator(device) != null) 1 else 0
        return kind to caps
    }

    fun scanConnectedGamepads() {
        if (!sessionActive) return
        for (id in InputDevice.getDeviceIds()) {
            val dev = InputDevice.getDevice(id)
            if (isPhysicalGamepad(dev)) {
                ensureSlotAssigned(dev!!)
            }
        }
    }

    fun onDeviceRemoved(deviceId: Int) {
        var removedSlot = -1
        synchronized(lock) {
            for (i in slots.indices) {
                if (slots[i].deviceId == deviceId) {
                    val wasArrived = slots[i].arrived
                    slots[i].reset()
                    updateConnectedCountLocked()
                    if (wasArrived) removedSlot = i
                    break
                }
            }
        }
        if (removedSlot >= 0) {
            Thread {
                runCatching { NativeCore.coreGamepadDisconnect(removedSlot) }
            }.start()
        }
    }

    private fun updateConnectedCountLocked() {
        connectedCount = slots.count { it.deviceId >= 0 }
    }

    private fun ensureSlotAssigned(device: InputDevice): Int {
        var assignSlot = -1
        synchronized(lock) {
            for (i in slots.indices) {
                if (slots[i].deviceId == device.id) return i
            }
            for (i in slots.indices) {
                if (slots[i].deviceId < 0) {
                    slots[i].reset()
                    slots[i].deviceId = device.id
                    slots[i].arriving = true
                    assignSlot = i
                    updateConnectedCountLocked()
                    break
                }
            }
        }
        if (assignSlot >= 0) {
            val (kind, caps) = detectKindAndCaps(device)
            val targetDeviceId = device.id
            Thread({
                val ok = runCatching {
                    NativeCore.json.decodeFromString(
                        GenericOkResp.serializer(),
                        NativeCore.coreGamepadArrive(assignSlot, kind, caps)
                    ).ok
                }.getOrDefault(false)
                synchronized(lock) {
                    val s = slots[assignSlot]
                    if (s.deviceId == targetDeviceId) {
                        s.arriving = false
                        s.arrived = ok
                        if (!ok) {
                            s.reset()
                            updateConnectedCountLocked()
                        }
                    }
                }
            }, "fastdesk-gamepad-arrive-$assignSlot").start()
        }
        return assignSlot
    }

    fun onKeyEvent(event: KeyEvent): Boolean {
        if (!sessionActive || !isGamepadSource(event.source)) return false
        val device = event.device ?: return false
        if (!isPhysicalGamepad(device)) return false
        val bit = mapKeyCodeToButtonBit(event.keyCode)
        val isTriggerKey = event.keyCode == KeyEvent.KEYCODE_BUTTON_L2 ||
            event.keyCode == KeyEvent.KEYCODE_BUTTON_R2
        if (bit == 0 && !isTriggerKey) return false

        val slotIdx = ensureSlotAssigned(device)
        if (slotIdx < 0) return false
        val pressed = event.action == KeyEvent.ACTION_DOWN

        var sendArgs: IntArray? = null
        synchronized(lock) {
            val s = slots[slotIdx]
            if (bit != 0) {
                s.buttons = if (pressed) (s.buttons or bit) else (s.buttons and bit.inv())
            }
            if (event.keyCode == KeyEvent.KEYCODE_BUTTON_L2 && (s.lt == 0 || s.lt == 255)) {
                s.lt = if (pressed) 255 else 0
            }
            if (event.keyCode == KeyEvent.KEYCODE_BUTTON_R2 && (s.rt == 0 || s.rt == 255)) {
                s.rt = if (pressed) 255 else 0
            }
            if (s.arrived) {
                s.seq = (s.seq + 1) and 0xFFFF
                if (s.seq == 0) s.seq = 1
                sendArgs = intArrayOf(
                    slotIdx, s.seq, s.buttons or s.hatButtons,
                    s.lt, s.rt, s.lx, s.ly, s.rx, s.ry
                )
            }
        }
        sendArgs?.let { a ->
            NativeCore.coreGamepadSendState(
                a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], SystemClock.uptimeMillis()
            )
        }
        return true
    }

    fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (!sessionActive || event.action != MotionEvent.ACTION_MOVE || !isGamepadSource(event.source)) {
            return false
        }
        val device = event.device ?: return false
        if (!isPhysicalGamepad(device)) return false
        val slotIdx = ensureSlotAssigned(device)
        if (slotIdx < 0) return false

        val hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y)
        var hatMask = 0
        if (hatY < -0.5f) hatMask = hatMask or (1 shl 0) // DPAD_UP
        if (hatY > 0.5f) hatMask = hatMask or (1 shl 1)  // DPAD_DOWN
        if (hatX < -0.5f) hatMask = hatMask or (1 shl 2) // DPAD_LEFT
        if (hatX > 0.5f) hatMask = hatMask or (1 shl 3)  // DPAD_RIGHT

        val rawLt = maxOf(
            event.getAxisValue(MotionEvent.AXIS_LTRIGGER),
            event.getAxisValue(MotionEvent.AXIS_BRAKE)
        )
        val rawRt = maxOf(
            event.getAxisValue(MotionEvent.AXIS_RTRIGGER),
            event.getAxisValue(MotionEvent.AXIS_GAS)
        )
        val lt = applyTriggerDeadzone(rawLt)
        val rt = applyTriggerDeadzone(rawRt)

        val (lx, ly) = applyRadialDeadzone(
            event.getAxisValue(MotionEvent.AXIS_X),
            event.getAxisValue(MotionEvent.AXIS_Y)
        )
        val (rx, ry) = applyRadialDeadzone(
            event.getAxisValue(MotionEvent.AXIS_Z),
            event.getAxisValue(MotionEvent.AXIS_RZ)
        )

        var sendArgs: IntArray? = null
        synchronized(lock) {
            val s = slots[slotIdx]
            val changed = s.hatButtons != hatMask || s.lt != lt || s.rt != rt ||
                s.lx != lx || s.ly != ly || s.rx != rx || s.ry != ry
            s.hatButtons = hatMask
            s.lt = lt
            s.rt = rt
            s.lx = lx
            s.ly = ly
            s.rx = rx
            s.ry = ry
            if (changed && s.arrived) {
                s.seq = (s.seq + 1) and 0xFFFF
                if (s.seq == 0) s.seq = 1
                sendArgs = intArrayOf(
                    slotIdx, s.seq, s.buttons or s.hatButtons,
                    s.lt, s.rt, s.lx, s.ly, s.rx, s.ry
                )
            }
        }
        sendArgs?.let { a ->
            NativeCore.coreGamepadSendState(
                a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], SystemClock.uptimeMillis()
            )
        }
        return true
    }

    suspend fun runWatchdogRefreshLoop() = withContext(Dispatchers.IO) {
        while (isActive && sessionActive) {
            delay(480L)
            val activeSlots = synchronized(lock) {
                slots.indices.filter { slots[it].arrived }
            }
            for (slot in activeSlots) {
                runCatching { NativeCore.coreGamepadRefresh(slot) }
            }
        }
    }

    suspend fun runRumbleLoop() = withContext(Dispatchers.IO) {
        while (isActive && sessionActive) {
            val hasArrived = synchronized(lock) { slots.any { it.arrived } }
            if (!hasArrived) {
                delay(250L)
                continue
            }
            val resp = runCatching {
                NativeCore.json.decodeFromString(
                    GamepadRumblePollResp.serializer(),
                    NativeCore.coreGamepadPollRumble()
                )
            }.getOrNull()
            if (resp?.ok == true && resp.has_rumble) {
                val devId = synchronized(lock) {
                    slots.getOrNull(resp.slot)?.takeIf { it.arrived }?.deviceId ?: -1
                }
                if (devId >= 0) {
                    val dev = InputDevice.getDevice(devId)
                    val vib = dev?.let(::deviceVibrator)
                    if (vib != null) {
                        val amp = ((maxOf(resp.low, resp.high) * 255) / 65535).coerceIn(0, 255)
                        runCatching {
                            if (amp <= 2) {
                                vib.cancel()
                            } else {
                                vib.vibrate(VibrationEffect.createOneShot(220L, amp))
                            }
                        }
                    }
                }
            } else {
                delay(40L)
            }
        }
    }

    fun releaseAllSlots() {
        val toDisconnect = mutableListOf<Int>()
        synchronized(lock) {
            for (i in slots.indices) {
                if (slots[i].arrived) toDisconnect += i
                slots[i].reset()
            }
            updateConnectedCountLocked()
        }
        if (toDisconnect.isNotEmpty()) {
            Thread {
                for (slot in toDisconnect) {
                    runCatching { NativeCore.coreGamepadDisconnect(slot) }
                }
            }.start()
        }
    }

    private fun mapKeyCodeToButtonBit(keyCode: Int): Int = when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP -> 1 shl 0
        KeyEvent.KEYCODE_DPAD_DOWN -> 1 shl 1
        KeyEvent.KEYCODE_DPAD_LEFT -> 1 shl 2
        KeyEvent.KEYCODE_DPAD_RIGHT -> 1 shl 3
        KeyEvent.KEYCODE_BUTTON_START -> 1 shl 4
        KeyEvent.KEYCODE_BUTTON_SELECT -> 1 shl 5
        KeyEvent.KEYCODE_BUTTON_THUMBL -> 1 shl 6
        KeyEvent.KEYCODE_BUTTON_THUMBR -> 1 shl 7
        KeyEvent.KEYCODE_BUTTON_L1 -> 1 shl 8
        KeyEvent.KEYCODE_BUTTON_R1 -> 1 shl 9
        KeyEvent.KEYCODE_BUTTON_MODE -> 1 shl 10
        KeyEvent.KEYCODE_BUTTON_A -> 1 shl 12
        KeyEvent.KEYCODE_BUTTON_B -> 1 shl 13
        KeyEvent.KEYCODE_BUTTON_X -> 1 shl 14
        KeyEvent.KEYCODE_BUTTON_Y -> 1 shl 15
        else -> 0
    }

    private fun applyTriggerDeadzone(raw: Float): Int {
        val dz = 0.04f
        if (raw <= dz) return 0
        return (((raw - dz) / (1f - dz)).coerceIn(0f, 1f) * 255f).roundToInt()
    }

    private fun applyRadialDeadzone(x: Float, y: Float): Pair<Int, Int> {
        val dz = 0.08f
        val mag = hypot(x, y)
        if (mag <= dz) return 0 to 0
        val scaled = ((mag - dz) / (1f - dz)).coerceIn(0f, 1f) / mag
        val nx = (x * scaled).coerceIn(-1f, 1f)
        val ny = (y * scaled).coerceIn(-1f, 1f)
        val sx = if (nx < 0f) (nx * 32768f).roundToInt() else (nx * 32767f).roundToInt()
        val sy = if (ny < 0f) (ny * 32768f).roundToInt() else (ny * 32767f).roundToInt()
        return sx.coerceIn(-32768, 32767) to sy.coerceIn(-32768, 32767)
    }
}

@Composable
internal fun rememberCoreGamepadForwarder(enabledInSession: Boolean): CoreGamepadForwarder {
    val context = LocalContext.current
    val forwarder = remember { CoreGamepadForwarder(context.applicationContext) }

    DisposableEffect(forwarder) {
        CoreGamepadEventBus.activeForwarder = forwarder
        val inputManager = context.getSystemService(Context.INPUT_SERVICE) as? InputManager
        val listener = object : InputManager.InputDeviceListener {
            override fun onInputDeviceAdded(deviceId: Int) = forwarder.scanConnectedGamepads()
            override fun onInputDeviceChanged(deviceId: Int) = forwarder.scanConnectedGamepads()
            override fun onInputDeviceRemoved(deviceId: Int) = forwarder.onDeviceRemoved(deviceId)
        }
        inputManager?.registerInputDeviceListener(listener, null)
        onDispose {
            inputManager?.unregisterInputDeviceListener(listener)
            forwarder.setSessionActive(false)
            if (CoreGamepadEventBus.activeForwarder === forwarder) {
                CoreGamepadEventBus.activeForwarder = null
            }
        }
    }

    LaunchedEffect(enabledInSession) {
        forwarder.setSessionActive(enabledInSession)
        if (enabledInSession) {
            forwarder.runWatchdogRefreshLoop()
        }
    }

    LaunchedEffect(enabledInSession) {
        if (enabledInSession) {
            forwarder.runRumbleLoop()
        }
    }

    return forwarder
}
