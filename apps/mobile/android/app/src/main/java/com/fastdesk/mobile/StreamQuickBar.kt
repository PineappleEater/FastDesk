package com.fastdesk.mobile

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp

private val shortcutTarget = 48.dp
private val itemInset = 4.dp
private val barInset = 6.dp
private val itemGap = 2.dp

@Composable
internal fun quickBarLabelWidths(vararg labels: String): List<Int> {
    val measure = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold)
    return with(LocalDensity.current) {
        labels.map { label ->
            val textWidth = measure.measure(AnnotatedString(label), style, softWrap = false).size.width
            (textWidth + itemInset.roundToPx() * 2).coerceAtLeast(shortcutTarget.roundToPx())
        }
    }
}

@Composable
internal fun StreamQuickBar(
    labelWidths: List<Int>,
    ballTop: Int,
    ballSize: Int,
    ballOnRight: Boolean,
    route: String,
    content: @Composable RowScope.(weights: List<Float>) -> Unit
) {
    Layout(
        modifier = Modifier.fillMaxSize(),
        content = {
            Surface(
                color = Color(0xF2151821),
                shape = RoundedCornerShape(18.dp),
                border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.22f)),
                shadowElevation = 8.dp
            ) {
                Column(Modifier.padding(horizontal = barInset, vertical = 5.dp)) {
                    Text(
                        route,
                        modifier = Modifier.fillMaxWidth(),
                        style = MaterialTheme.typography.labelSmall,
                        color = Color.White.copy(alpha = 0.9f),
                        textAlign = TextAlign.Center
                    )
                    BoxWithConstraints {
                        val weights = with(LocalDensity.current) {
                            val minimum = shortcutTarget.roundToPx()
                            val spare = (maxWidth.roundToPx() - itemGap.roundToPx() * (labelWidths.size - 1) -
                                minimum * labelWidths.size).coerceAtLeast(0)
                            val wanted = labelWidths.sum() - minimum * labelWidths.size
                            labelWidths.map { width ->
                                minimum.toFloat() + if (wanted > 0) spare.toFloat() * (width - minimum) / wanted else 0f
                            }
                        }
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(itemGap),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            content(weights)
                        }
                    }
                }
            }
        }
    ) { children, constraints ->
        val margin = 10.dp.roundToPx()
        val gap = 8.dp.roundToPx()
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val fullWidth = (width - 2 * margin).coerceAtLeast(0)
        val sideWidth = (fullWidth - ballSize - gap).coerceAtLeast(0)
        val preferredWidth = labelWidths.sum() + 2 * barInset.roundToPx() +
            (labelWidths.size - 1) * itemGap.roundToPx()
        val fitsBeside = preferredWidth <= sideWidth
        val availableWidth = if (fitsBeside) sideWidth else fullWidth
        val barWidth = preferredWidth.coerceAtMost(availableWidth)
        val bar = children.single().measure(
            Constraints(minWidth = barWidth, maxWidth = barWidth, maxHeight = height)
        )

        val above = ballTop - bar.height - gap
        val below = ballTop + ballSize + gap
        val yMargin = margin.coerceAtMost((height - bar.height) / 2)
        val y = when {
            fitsBeside -> ballTop + (ballSize - bar.height) / 2
            below + bar.height <= height - margin -> below
            above >= margin -> above
            ballTop > height - (ballTop + ballSize) -> above
            else -> below
        }.coerceIn(yMargin, height - bar.height - yMargin)
        val x = when {
            fitsBeside && ballOnRight -> width - margin - ballSize - gap - bar.width
            fitsBeside -> margin + ballSize + gap
            ballOnRight -> width - margin - bar.width
            else -> margin
        }.coerceIn(0, (width - bar.width).coerceAtLeast(0))
        layout(width, height) { bar.place(x, y) }
    }
}

@Composable
internal fun QuickBarActionItem(
    modifier: Modifier = Modifier,
    icon: ImageVector,
    label: String,
    active: Boolean = false,
    spokenState: String? = null,
    onClick: () -> Unit
) {
    val background = if (active) Color(0xFF274672) else Color.Transparent
    Column(
        modifier = modifier
            .sizeIn(minWidth = shortcutTarget, minHeight = shortcutTarget)
            .clip(RoundedCornerShape(12.dp))
            .background(background)
            .semantics { if (spokenState != null) stateDescription = spokenState }
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = itemInset, vertical = 5.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically)
    ) {
        Icon(icon, contentDescription = null, tint = Color.White, modifier = Modifier.size(18.dp))
        Text(
            text = label,
            color = Color.White,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
            textAlign = TextAlign.Center
        )
    }
}
