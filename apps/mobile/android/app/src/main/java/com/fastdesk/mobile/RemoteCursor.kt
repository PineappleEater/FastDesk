package com.fastdesk.mobile

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The mouse of the computer, as a fraction of the desktop. */
internal data class RemoteCursor(val x: Float, val y: Float, val drawn: Drawn, val shape: Long) {
    enum class Drawn {
        /** The computer has it in the picture. Its position arrives later than the finger moves. */
        IN_PICTURE,
        HERE,
        /** An app hides it, or it is on another display. */
        NOWHERE
    }

    companion object {
        fun now(): RemoteCursor {
            val now = NativeCore.cursor()?.takeIf { it.size == 5 } ?: return RemoteCursor(.5f, .5f, Drawn.IN_PICTURE, 0)
            return RemoteCursor(now[0].toFloat(), now[1].toFloat(), Drawn.entries.getOrElse(now[2].toInt()) { Drawn.IN_PICTURE }, now[3].toLong())
        }
    }
}

/** The shape of the mouse as the computer sent it. [hot] is the point that clicks, in pixels of the
 * image, and [span] its width as a part of the desktop. */
internal class CursorShape(val image: ImageBitmap, val hot: Offset, val span: Float) {
    companion object {
        /** The number follows from the shape, so it is the same for every computer. */
        private val known = HashMap<Long, CursorShape>()

        /** Six little-endian 16-bit numbers, then premultiplied BGRA. */
        fun of(id: Long): CursorShape? = known[id] ?: NativeCore.cursorShape(id)?.let(::parse)?.also {
            if (known.size >= 256) known.clear()
            known[id] = it
        }

        private fun parse(bytes: ByteArray): CursorShape? {
            if (bytes.size <= 12) return null
            val head = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            val width = head.short.toInt() and 0xffff
            val height = head.short.toInt() and 0xffff
            val hot = Offset(head.short.toFloat(), head.short.toFloat())
            val span = (head.short.toInt() and 0xffff) / 65535f
            if (width == 0 || height == 0 || bytes.size != 12 + width * height * 4) return null
            // The memory of a bitmap has red first.
            val pixels = bytes.copyOfRange(12, bytes.size)
            for (i in pixels.indices step 4) {
                val blue = pixels[i]
                pixels[i] = pixels[i + 2]
                pixels[i + 2] = blue
            }
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
            return CursorShape(bitmap.asImageBitmap(), hot, span)
        }
    }
}

/** How the mouse lies over the picture. On a phone its real size can be a tenth of an inch, so it
 * does not get smaller than what the eye finds. */
internal object CursorPlacement {
    const val SMALLEST = 24f

    fun frame(size: Size, hot: Offset, span: Float, x: Float, y: Float, picture: Rect, density: Float): Rect {
        val scale = maxOf(span * picture.width / size.width, SMALLEST * density / maxOf(size.width, size.height))
        return Rect(Offset(picture.left + x * picture.width - hot.x * scale, picture.top + y * picture.height - hot.y * scale), size * scale)
    }
}

/** [picture] is where the whole desktop lies on the screen right now. */
internal fun DrawScope.drawCursor(cursor: RemoteCursor, picture: Rect) {
    if (cursor.drawn != RemoteCursor.Drawn.HERE) return
    val shape = CursorShape.of(cursor.shape) ?: return
    val size = Size(shape.image.width.toFloat(), shape.image.height.toFloat())
    val at = CursorPlacement.frame(size, shape.hot, shape.span, cursor.x, cursor.y, picture, density)
    translate(at.left, at.top) {
        scale(at.width / size.width, pivot = Offset.Zero) {
            drawImage(shape.image, filterQuality = FilterQuality.High)
        }
    }
}
