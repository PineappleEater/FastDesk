package com.fastdesk.mobile

import android.animation.ValueAnimator
import android.content.Context
import android.content.SharedPreferences
import android.os.SystemClock
import android.view.Choreographer
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.ViewConfiguration
import android.widget.OverScroller
import kotlin.math.abs
import kotlin.math.roundToInt

/** Use the device's normal fling curve; only convert pixels to wheel units at output. */
internal class ScrollMomentum(context: Context, private val emit: (Short, Short) -> Unit) :
    Choreographer.FrameCallback {
    val metrics = ViewConfiguration.get(context)
    /** How far the page moves for a finger, see [ScrollSpeed]. */
    var speed = 1f
    val wheelPerPixel get() = 120f / metrics.scaledVerticalScrollFactor * speed
    private var stripped = false
    private var stripGain = false
    private var edgeStrip = false
    private val scroller = OverScroller(context)
    private val frames = Choreographer.getInstance()
    private var tracker: VelocityTracker? = null
    private var scrolling = false
    private var blocked = false
    private var lastX = 0f
    private var lastY = 0f
    private var lastDeltaY = 0f
    private var brakeVelocityY = 0f
    private var brakeAt = 0L
    private var remainderX = 0f
    private var remainderY = 0f
    private var brake = false
    private var sliding = false
    private var coasting = false
    /** The finger is on the scroll strip beside the pad. */
    private var onStrip = false
    /** Moves the picture and then the page after one finger slid over it. */
    var slide: ((Float, Float) -> Unit)? = null
    /** Moves an enlarged picture on after two fingers let go of it. */
    var pan: ((Float, Float) -> Unit)? = null
    private var panned = false
    private var zoom = 1f
    private var pinchedAt = 0L
    /** The scroll strip of the full-screen trackpad moves the page alone, even while the picture is enlarged. */
    var pageOnly = false

    fun stop() {
        scroller.forceFinished(true)
        frames.removeFrameCallback(this)
        tracker?.recycle()
        tracker = null
        remainderX = 0f
        remainderY = 0f
        scrolling = false
        blocked = false
        brake = false
        sliding = false
        coasting = false
        panned = false
        onStrip = false
        stripGain = false
        edgeStrip = false
        lastDeltaY = 0f
    }

    fun beginTouch() {
        val moving = !scroller.isFinished
        val velY = if (moving && lastDeltaY != 0f) {
            scroller.currVelocity * (if (lastDeltaY > 0f) 1f else -1f)
        } else 0f
        stop()
        brake = moving
        if (moving && velY != 0f) {
            brakeVelocityY = velY
            brakeAt = SystemClock.uptimeMillis()
        } else {
            brakeVelocityY = 0f
        }
    }

    fun brakeOnly(event: MotionEvent) = brake && event.actionMasked == MotionEvent.ACTION_UP

    // Only a translation classified as a scroll by the shared recognizer
    // may coast. Pinches, three-finger commands and drag transfers cannot.
    fun observe(event: MotionEvent, events: List<MoonlightInputEventDto>, holding: Boolean, strip: Boolean) {
        when (event.actionMasked) {
            MotionEvent.ACTION_CANCEL -> { stop(); return }
            MotionEvent.ACTION_DOWN -> tracker = VelocityTracker.obtain()
            MotionEvent.ACTION_POINTER_DOWN -> {
                brake = false
                sliding = false
                if (event.pointerCount == 2) {
                    tracker?.recycle()
                    tracker = VelocityTracker.obtain()
                    scrolling = false
                } else {
                    blocked = true
                    panned = false
                }
            }
        }
        // One finger only produces these on the picture. A pad moves the pointer.
        val one = event.pointerCount == 1
        val view = events.lastOrNull { it.kind == "viewport_changed" }
        val moved = view != null
        if (view != null && abs(view.zoom - zoom) > 0.002f) {
            zoom = view.zoom
            pinchedAt = event.eventTime
        }
        val scrolled = events.any { it.kind == "high_res_scroll" }
        if (holding) blocked = true
        if (moved && !one) {
            panned = event.pointerCount == 2 && !blocked
            if (!panned) blocked = true
        }
        if (one && (moved || scrolled)) {
            sliding = true
            stripGain = strip && !pageOnly
            edgeStrip = strip
            onStrip = stripGain
        }
        if (scrolled || moved) {
            brake = false
        }
        if (scrolled || sliding) scrolling = true
        tracker?.addMovement(event)
        if (event.actionMasked == MotionEvent.ACTION_POINTER_UP && event.pointerCount == 2) {
            // Fingers that just enlarged it rarely lift together. That is no throw.
            if (panned && event.eventTime - pinchedAt < 100) blocked = true
            finish(event, strip = false, edgeStrip = false)
        }
        if (event.actionMasked == MotionEvent.ACTION_UP) {
            coasting = sliding && !pageOnly && !edgeStrip
            if (sliding) finish(event, strip = stripGain, edgeStrip = edgeStrip) else { tracker?.recycle(); tracker = null }
        }
    }

    private fun finish(event: MotionEvent, strip: Boolean, edgeStrip: Boolean) {
        val velocity = tracker ?: return
        tracker = null
        try {
            if (!(scrolling || panned) || blocked || !ValueAnimator.areAnimatorsEnabled()) return
            val maxFling = metrics.scaledMaximumFlingVelocity
            velocity.computeCurrentVelocity(1000, maxFling.toFloat())
            fun speed(horizontal: Boolean): Int {
                var sum = 0f
                for (i in 0 until event.pointerCount) {
                    val id = event.getPointerId(i)
                    sum += if (horizontal) velocity.getXVelocity(id) else velocity.getYVelocity(id)
                }
                val v = sum / event.pointerCount
                return if (abs(v) >= metrics.scaledMinimumFlingVelocity) v.roundToInt() else 0
            }
            val vx = if (strip || edgeStrip || (pageOnly && !panned)) 0 else speed(true)
            var vy = speed(false)
            if (!panned && vy != 0 && brakeVelocityY != 0f &&
                SystemClock.uptimeMillis() - brakeAt < 220L &&
                brakeVelocityY * vy > 0f
            ) {
                vy = (vy + brakeVelocityY * 0.65f).roundToInt().coerceIn(-maxFling, maxFling)
            }
            brakeVelocityY = 0f
            if (vx == 0 && vy == 0) return
            lastX = 0f
            lastY = 0f
            stripped = strip
            // Match native Android scroll friction for smooth inertia parity with trackpad scrolling.
            scroller.setFriction(ViewConfiguration.getScrollFriction() * if (panned) 2.4f else 1f)
            scroller.fling(0, 0, vx, vy, Int.MIN_VALUE, Int.MAX_VALUE, Int.MIN_VALUE, Int.MAX_VALUE)
            frames.postFrameCallback(this)
        } finally {
            velocity.recycle()
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!scroller.computeScrollOffset()) return
        val x = scroller.currX.toFloat()
        val y = scroller.currY.toFloat()
        val dy = y - lastY
        if (dy != 0f) lastDeltaY = dy
        send(x - lastX, dy * if (stripped) STRIP else 1f)
        lastX = x
        lastY = y
        if (!scroller.isFinished) frames.postFrameCallback(this)
    }

    private fun send(dx: Float, dy: Float) {
        val slide = slide
        if (panned) {
            pan?.invoke(dx, dy)
            return
        }
        if (coasting && slide != null) return slide(dx, dy)
        remainderX += dx * wheelPerPixel
        remainderY += dy * wheelPerPixel
        val x = remainderX.toInt().coerceIn(-32767, 32767)
        val y = remainderY.toInt().coerceIn(-32767, 32767)
        remainderX -= x
        remainderY -= y
        if (x != 0 || y != 0) emit(y.toShort(), x.toShort())
    }

    companion object {
        // The strip is short, so it covers more of the page. `STRIP_GAIN` in touch.rs is the same.
        private const val STRIP = 2f
    }
}

/** How far the mouse goes for a finger on a trackpad. The setting of the computer has no part in it,
 * because the phone says where the mouse is. */
internal object PointerSpeed {
    val range = 0.5f..2f
    private const val KEY = "remote.pointerSpeed"

    fun get(prefs: SharedPreferences) = prefs.getFloat(KEY, 1f).coerceIn(range)
    fun set(prefs: SharedPreferences, speed: Float) = prefs.edit().putFloat(KEY, speed).apply()
}

/** Kept on this phone for every computer, and separately for each input mode: a finger on the full
 * screen travels much further than one on a small pad. */
internal object ScrollSpeed {
    val range = 0.25f..3f

    private fun key(mode: TouchControlMode) = when (mode) {
        TouchControlMode.DIRECT_TOUCH -> "remote.scrollSpeed"
        TouchControlMode.TRACKPAD_RELATIVE -> "remote.scrollSpeed.pad"
        TouchControlMode.FULL_TRACKPAD -> "remote.scrollSpeed.full"
    }

    fun get(prefs: SharedPreferences, mode: TouchControlMode) =
        prefs.getFloat(key(mode), 1f).coerceIn(range)

    fun set(prefs: SharedPreferences, mode: TouchControlMode, speed: Float) =
        prefs.edit().putFloat(key(mode), speed).apply()
}
