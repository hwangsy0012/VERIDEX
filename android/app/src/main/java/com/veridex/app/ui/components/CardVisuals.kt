package com.veridex.app.ui.components

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.veridex.app.bridge.SyncDeviceSlot
import com.veridex.app.bridge.VisualTheme
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.ui.theme.VeridexSuccess
import com.veridex.app.ui.theme.parseHexColor
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

fun decodeBytesToImageBitmap(bytes: ByteArray?): ImageBitmap? {
    if (bytes == null || bytes.isEmpty()) return null
    return runCatching {
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
    }.getOrNull()
}

@Composable
fun CardLogoBadge(
    logoBytes: ByteArray?,
    initials: String,
    primaryColorHex: String,
    size: Dp = 44.dp,
) {
    val bitmap = remember(logoBytes) { decodeBytesToImageBitmap(logoBytes) }
    val bgColor = remember(primaryColorHex) { parseHexColor(primaryColorHex, VeridexNavy) }
    if (bitmap != null) {
        Box(
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp))
                .background(Color.White.copy(alpha = 0.96f))
                .border(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.5f), RoundedCornerShape(10.dp))
                .padding(3.dp),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                bitmap = bitmap,
                contentDescription = "회사 로고",
                contentScale = ContentScale.Fit,
                modifier = Modifier.size(size - 6.dp),
            )
        }
    } else {
        Box(
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp))
                .background(bgColor.copy(alpha = 0.14f))
                .border(1.dp, bgColor.copy(alpha = 0.35f), RoundedCornerShape(10.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = initials,
                color = bgColor,
                fontWeight = FontWeight.Bold,
                fontSize = (size.value * 0.34f).sp,
                maxLines = 1,
            )
        }
    }
}

/**
 * Clean GPU gradient header brush (v1.2.7: card background.png extraction/rendering removed).
 */
fun buildThemeGradientBrush(theme: VisualTheme, overlayOpacity: Float): Brush {
    val c1 = parseHexColor(theme.primaryColor, VeridexNavy)
    val c2 = if (theme.backgroundType == "gradient") {
        parseHexColor(theme.secondaryColor, c1.copy(alpha = 0.85f))
    } else {
        Color(
            red = (c1.red * 0.82f + 0.08f).coerceIn(0f, 1f),
            green = (c1.green * 0.82f + 0.08f).coerceIn(0f, 1f),
            blue = (c1.blue * 0.82f + 0.12f).coerceIn(0f, 1f),
            alpha = 1f,
        )
    }
    val scrim = Color.Black.copy(alpha = (overlayOpacity * 0.55f).coerceIn(0f, 0.55f))
    val angleRad = (theme.gradientAngleDeg.toDouble() * PI / 180.0)
    val dx = cos(angleRad).toFloat()
    val dy = sin(angleRad).toFloat()

    // Blend subtle scrim directly into endpoints so text remains crisp without extra layers
    fun blend(base: Color, top: Color): Color {
        val a = top.alpha
        return Color(
            red = top.red * a + base.red * (1f - a),
            green = top.green * a + base.green * (1f - a),
            blue = top.blue * a + base.blue * (1f - a),
            alpha = 1f,
        )
    }
    return Brush.linearGradient(
        colors = listOf(blend(c1, scrim), blend(c2, scrim)),
        start = Offset(if (dx < 0) 900f else 0f, if (dy < 0) 400f else 0f),
        end = Offset(if (dx < 0) 0f else 900f, if (dy < 0) 0f else 400f),
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DeviceSyncBadgeRow(
    registeredDevices: List<SyncDeviceSlot>,
    flags: Map<String, Boolean>,
) {
    val allCols = linkedMapOf<String, String>()
    registeredDevices.forEach { slot -> allCols[slot.columnName] = slot.name }
    flags.keys.sorted().forEach { col ->
        if (!allCols.containsKey(col)) {
            allCols[col] = col.removePrefix("is_")
        }
    }
    if (allCols.isEmpty()) return

    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        allCols.forEach { (col, _) ->
            val synced = flags[col] == true
            val tint = if (synced) VeridexSuccess else MaterialTheme.colorScheme.onSurfaceVariant
            val bg = if (synced) VeridexSuccess.copy(alpha = 0.12f) else MaterialTheme.colorScheme.surfaceVariant
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(bg)
                    .border(
                        width = 1.dp,
                        color = if (synced) VeridexSuccess.copy(alpha = 0.4f) else MaterialTheme.colorScheme.outline.copy(alpha = 0.45f),
                        shape = RoundedCornerShape(8.dp),
                    )
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(
                    imageVector = if (synced) Icons.Filled.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
                    contentDescription = null,
                    tint = tint,
                    modifier = Modifier.size(14.dp),
                )
                Text(
                    text = col,
                    style = MaterialTheme.typography.labelSmall,
                    color = tint,
                    fontWeight = if (synced) FontWeight.SemiBold else FontWeight.Normal,
                )
            }
        }
    }
}

@Composable
fun ImportantMemoBadge(count: Int) {
    if (count <= 0) return
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(VeridexGold.copy(alpha = 0.16f))
            .border(1.dp, VeridexGold.copy(alpha = 0.55f), RoundedCornerShape(999.dp))
            .padding(horizontal = 7.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "★ 중요 $count",
            color = VeridexGold,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Clip,
        )
    }
}
