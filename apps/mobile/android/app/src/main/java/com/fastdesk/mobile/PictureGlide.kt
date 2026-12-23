package com.fastdesk.mobile

import android.animation.ValueAnimator
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import kotlinx.coroutines.channels.Channel
import kotlin.math.abs
import kotlin.math.exp

/** Carries the picture from where it is to where it belongs, however often the goal changes on the
 * way. A critically damped spring keeps its speed when that happens, so nothing jumps or restarts.
 * `PictureGlide.swift` moves the same way. Places are left, top, right and bottom. */
internal class PictureGlide(private val animated: () -> Boolean = ValueAnimator::areAnimatorsEnabled) {
    private var shown: FloatArray? = null
    private var goal = FloatArray(4)
    private val speed = FloatArray(4)
    private var screen: Any? = null
    private var held = false
    private val wake = Channel<Unit>(Channel.CONFLATED)
    private var frame by mutableIntStateOf(0)
    var moving = false
        private set

    /** The next change comes from a finger. The picture stays under it. */
    fun hold() { held = true }

    /** The next change comes from anything else. */
    fun release() { held = false }

    /** Where to draw a picture that belongs at [next]. A new [on], such as another resolution or a
     * turned screen, has nothing to glide from. */
    fun place(next: FloatArray, on: Any): FloatArray {
        frame // Every step of the glide draws again.
        val now = shown
        if (now == null || on != screen || !animated()) {
            screen = on
            shown = next.copyOf()
            goal = next.copyOf()
            speed.fill(0f)
            moving = false
            held = false
            return next
        }
        if (next.contentEquals(goal)) return now
        if (held) {
            for (i in 0..3) now[i] += next[i] - goal[i]
            held = false
        } else {
            moving = true
            wake.trySend(Unit)
        }
        goal = next.copyOf()
        return now
    }

    /** One step of the glide. */
    fun advance(seconds: Float) {
        val now = shown ?: return
        val dt = seconds.coerceIn(0f, 0.05f)
        val fade = exp(-RATE * dt)
        for (i in 0..3) {
            val away = now[i] - goal[i]
            val drive = speed[i] + RATE * away
            speed[i] = (speed[i] - RATE * drive * dt) * fade
            now[i] = goal[i] + (away + drive * dt) * fade
        }
        if ((0..3).all { abs(now[it] - goal[it]) <= 0.5f && abs(speed[it]) <= 8f }) {
            goal.copyInto(now)
            speed.fill(0f)
            moving = false
        }
    }

    suspend fun run() {
        for (start in wake) {
            var last = withFrameNanos { it }
            while (moving) withFrameNanos { time ->
                advance((time - last) / 1e9f)
                last = time
                frame++
            }
        }
    }

    private companion object {
        /** Settles in about a third of a second. */
        const val RATE = 15f
    }
}

/** Whether the enlarged picture follows the mouse and the text cursor. */
internal const val FOLLOW_POINTER = "remote.followPointer"
