package com.fastdesk.mobile

import android.animation.ValueAnimator
import android.content.Context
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
    /** How far the page moves for a finger. Kept on this phone for every computer. */
    var speed = 1f
    val wheelPerPixel get() = 120f / metrics.scaledVerticalScrollFactor * speed
    private var stripped = false
    private val scroller = OverScroller(context)
    private val frames = Choreographer.getInstance()
    private var tracker: VelocityTracker? = null
    private var scrolling = false
    private var blocked = false
    private var lastX = 0f
    private var lastY = 0f
    private var remainderX = 0f
    private var remainderY = 0f
    private var brake = false
    private var sliding = false
    private var coasting = false
    /** Moves the picture and then the page after one finger slid over it. */
    var slide: ((Float, Float) -> Unit)? = null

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
    }

    fun beginTouch() {
        val moving = !scroller.isFinished
        stop()
        brake = moving
    }

    fun brakeOnly(event: MotionEvent) = brake && event.actionMasked == MotionEvent.ACTION_UP

    // Only a translation classified as a scroll by the shared recognizer
    // may coast. Pinches, three-finger commands and drag transfers cannot.
    fun observe(event: MotionEvent, events: List<MoonlightInputEventDto>, holding: Boolean) {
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
                } else blocked = true
            }
        }
        // One finger only produces these on the picture. A pad moves the pointer.
        val one = event.pointerCount == 1
        val moved = events.any { it.kind == "viewport_changed" }
        val scrolled = events.any { it.kind == "high_res_scroll" }
        if (holding || (moved && !one)) blocked = true
        if (one && (moved || scrolled)) sliding = true
        if (scrolled || sliding) scrolling = true
        tracker?.addMovement(event)
        if (event.actionMasked == MotionEvent.ACTION_POINTER_UP && event.pointerCount == 2) {
            finish(event, strip = false)
        }
        if (event.actionMasked == MotionEvent.ACTION_UP) {
            coasting = sliding
            if (sliding) finish(event, strip = false) else { tracker?.recycle(); tracker = null }
        }
    }

    fun strip(event: MotionEvent, holding: Boolean): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                stop()
                tracker = VelocityTracker.obtain()
                lastY = event.y
            }
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> { stop(); return true }
            MotionEvent.ACTION_MOVE -> {
                if (tracker != null) {
                    send(0f, (event.y - lastY) * STRIP)
                    lastY = event.y
                    scrolling = true
                }
            }
        }
        tracker?.addMovement(event)
        if (event.actionMasked == MotionEvent.ACTION_UP) {
            blocked = holding
            finish(event, strip = true)
        }
        return true
    }

    private fun finish(event: MotionEvent, strip: Boolean) {
        val velocity = tracker ?: return
        tracker = null
        try {
            if (!scrolling || blocked || !ValueAnimator.areAnimatorsEnabled()) return
            velocity.computeCurrentVelocity(1000, metrics.scaledMaximumFlingVelocity.toFloat())
            fun speed(horizontal: Boolean): Int {
                var sum = 0f
                for (i in 0 until event.pointerCount) {
                    val id = event.getPointerId(i)
                    sum += if (horizontal) velocity.getXVelocity(id) else velocity.getYVelocity(id)
                }
                val v = sum / event.pointerCount
                return if (abs(v) >= metrics.scaledMinimumFlingVelocity) v.roundToInt() else 0
            }
            val vx = if (strip) 0 else speed(true)
            val vy = speed(false)
            if (vx == 0 && vy == 0) return
            lastX = 0f
            lastY = 0f
            stripped = strip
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
        send(x - lastX, (y - lastY) * if (stripped) STRIP else 1f)
        lastX = x
        lastY = y
        if (!scroller.isFinished) frames.postFrameCallback(this)
    }

    private fun send(dx: Float, dy: Float) {
        val slide = slide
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
        const val PREFERENCE = "remote.scrollSpeed"
        // The strip is short, so it covers more of the page than a finger on it would.
        private const val STRIP = 2f
    }
}
