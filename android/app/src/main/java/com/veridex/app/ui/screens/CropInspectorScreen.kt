package com.veridex.app.ui.screens

import android.graphics.BitmapFactory
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AutoFixHigh
import androidx.compose.material.icons.filled.Colorize
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.ui.theme.parseHexColor
import com.veridex.app.viewmodel.VeridexViewModel
import kotlinx.coroutines.launch

/**
 * Logo / Portrait crop box inspector + eyedropper color picker + Auto-Rectify + Solid/Gradient style.
 * (v1.2.7: card background.png extraction/rendering intentionally removed.)
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CropInspectorScreen(
    cardId: String,
    vm: VeridexViewModel,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var originalBytes by remember { mutableStateOf<ByteArray?>(null) }
    var imageSize by remember { mutableStateOf(IntSize(1, 1)) }
    var targetMode by remember { mutableStateOf("logo") } // logo | portrait | eyedropper
    var transparentLogo by remember { mutableStateOf(true) }
    var bgType by remember { mutableStateOf("solid") } // solid | gradient
    var pickedHex by remember { mutableStateOf<String?>(null) }

    // Logo normalized box (x, y, w, h)
    var logoEnabled by remember { mutableStateOf(false) }
    var lx by remember { mutableFloatStateOf(0.05f) }
    var ly by remember { mutableFloatStateOf(0.08f) }
    var lw by remember { mutableFloatStateOf(0.24f) }
    var lh by remember { mutableFloatStateOf(0.22f) }

    // Portrait normalized box
    var portraitEnabled by remember { mutableStateOf(false) }
    var px by remember { mutableFloatStateOf(0.70f) }
    var py by remember { mutableFloatStateOf(0.12f) }
    var pw by remember { mutableFloatStateOf(0.22f) }
    var ph by remember { mutableFloatStateOf(0.38f) }

    val bitmap = remember(originalBytes) {
        originalBytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
    }

    LaunchedEffect(cardId) {
        val card = vm.getCardSuspend(cardId)
        originalBytes = vm.loadAssetBytes(cardId, card?.assets?.originalFront ?: "original.png")
        card?.let { c ->
            bgType = if (c.visualTheme.backgroundType == "gradient") "gradient" else "solid"
            pickedHex = c.visualTheme.primaryColor
            c.assets.cropRegions.logoBbox?.takeIf { it.size == 4 }?.let { b ->
                logoEnabled = true; lx = b[0]; ly = b[1]; lw = b[2]; lh = b[3]
            }
            c.assets.cropRegions.portraitBbox?.takeIf { it.size == 4 }?.let { b ->
                portraitEnabled = true; px = b[0]; py = b[1]; pw = b[2]; ph = b[3]
            }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = VeridexNavy,
                    titleContentColor = Color.White,
                    navigationIconContentColor = Color.White,
                    actionIconContentColor = Color.White,
                ),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "뒤로")
                    }
                },
                title = { Text("로고·인물·테마 영역 보정", fontWeight = FontWeight.Bold) },
                actions = {
                    IconButton(
                        enabled = originalBytes != null,
                        onClick = {
                            val bytes = originalBytes ?: return@IconButton
                            vm.applyCropInspection(
                                cardId = cardId,
                                originalBytes = bytes,
                                logoBbox = if (logoEnabled) listOf(lx, ly, lw, lh) else null,
                                portraitBbox = if (portraitEnabled) listOf(px, py, pw, ph) else null,
                                transparentLogo = transparentLogo,
                                eyedropperHex = pickedHex,
                                backgroundType = bgType,
                                onDone = onBack,
                            )
                        },
                    ) {
                        Icon(Icons.Filled.Save, "적용 및 저장")
                    }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = targetMode == "logo",
                    onClick = { targetMode = "logo" },
                    label = { Text("로고 영역") },
                )
                FilterChip(
                    selected = targetMode == "portrait",
                    onClick = { targetMode = "portrait" },
                    label = { Text("인물 영역") },
                )
                FilterChip(
                    selected = targetMode == "eyedropper",
                    onClick = { targetMode = "eyedropper" },
                    leadingIcon = { Icon(Icons.Filled.Colorize, null, Modifier.size(16.dp)) },
                    label = { Text("스포이트") },
                )
            }

            // Interactive preview canvas
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(
                        if (bitmap != null && bitmap.height > 0) bitmap.width.toFloat() / bitmap.height.toFloat()
                        else 1.72f,
                    )
                    .clip(RoundedCornerShape(12.dp))
                    .background(Color(0xFFE2E8F0))
                    .onSizeChanged { imageSize = it }
                    .pointerInput(targetMode, bitmap) {
                        detectTapGestures { offset ->
                            val w = imageSize.width.coerceAtLeast(1).toFloat()
                            val h = imageSize.height.coerceAtLeast(1).toFloat()
                            val nx = (offset.x / w).coerceIn(0f, 1f)
                            val ny = (offset.y / h).coerceIn(0f, 1f)
                            when (targetMode) {
                                "logo" -> {
                                    logoEnabled = true
                                    lx = (nx - lw / 2f).coerceIn(0f, 1f - lw)
                                    ly = (ny - lh / 2f).coerceIn(0f, 1f - lh)
                                }
                                "portrait" -> {
                                    portraitEnabled = true
                                    px = (nx - pw / 2f).coerceIn(0f, 1f - pw)
                                    py = (ny - ph / 2f).coerceIn(0f, 1f - ph)
                                }
                                "eyedropper" -> {
                                    bitmap?.let { bmp ->
                                        val bx = (nx * (bmp.width - 1)).toInt().coerceIn(0, bmp.width - 1)
                                        val by = (ny * (bmp.height - 1)).toInt().coerceIn(0, bmp.height - 1)
                                        val pixel = bmp.getPixel(bx, by)
                                        pickedHex = String.format("#%06X", 0xFFFFFF and pixel)
                                    }
                                }
                            }
                        }
                    },
            ) {
                if (bitmap != null) {
                    Image(
                        bitmap = bitmap.asImageBitmap(),
                        contentDescription = "보정 원본",
                        contentScale = ContentScale.FillBounds,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                Canvas(modifier = Modifier.fillMaxSize()) {
                    if (logoEnabled) {
                        drawRect(
                            color = VeridexGold,
                            topLeft = Offset(lx * size.width, ly * size.height),
                            size = Size(lw * size.width, lh * size.height),
                            style = Stroke(width = 5f),
                        )
                    }
                    if (portraitEnabled) {
                        drawRect(
                            color = Color(0xFF0EA5E9),
                            topLeft = Offset(px * size.width, py * size.height),
                            size = Size(pw * size.width, ph * size.height),
                            style = Stroke(width = 5f),
                        )
                    }
                }
            }

            Text(
                when (targetMode) {
                    "logo" -> "이미지를 탭해 로고 영역 중심을 이동하세요. 아래 슬라이더로 크기를 미세 조정할 수 있습니다."
                    "portrait" -> "이미지를 탭해 인물 영역 중심을 이동하세요."
                    else -> "이미지의 원하는 색상을 탭하면 명함 대표 테마 색상이 즉시 변경됩니다."
                },
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            // Fine size sliders for active box
            if (targetMode == "logo") {
                Surface(shape = RoundedCornerShape(12.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(checked = logoEnabled, onCheckedChange = { logoEnabled = it })
                            Text("로고 추출 사용", fontWeight = FontWeight.SemiBold)
                            Spacer(Modifier.width(12.dp))
                            Checkbox(checked = transparentLogo, onCheckedChange = { transparentLogo = it })
                            Text("배경 투명화")
                        }
                        if (logoEnabled) {
                            Text("가로 크기 ${(lw * 100).toInt()}%", style = MaterialTheme.typography.labelSmall)
                            Slider(value = lw, onValueChange = { lw = it; lx = lx.coerceIn(0f, 1f - it) }, valueRange = 0.06f..0.60f)
                            Text("세로 크기 ${(lh * 100).toInt()}%", style = MaterialTheme.typography.labelSmall)
                            Slider(value = lh, onValueChange = { lh = it; ly = ly.coerceIn(0f, 1f - it) }, valueRange = 0.06f..0.60f)
                        }
                    }
                }
            } else if (targetMode == "portrait") {
                Surface(shape = RoundedCornerShape(12.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(checked = portraitEnabled, onCheckedChange = { portraitEnabled = it })
                            Text("인물 사진 추출 사용", fontWeight = FontWeight.SemiBold)
                        }
                        if (portraitEnabled) {
                            Text("가로 크기 ${(pw * 100).toInt()}%", style = MaterialTheme.typography.labelSmall)
                            Slider(value = pw, onValueChange = { pw = it; px = px.coerceIn(0f, 1f - it) }, valueRange = 0.08f..0.60f)
                            Text("세로 크기 ${(ph * 100).toInt()}%", style = MaterialTheme.typography.labelSmall)
                            Slider(value = ph, onValueChange = { ph = it; py = py.coerceIn(0f, 1f - it) }, valueRange = 0.10f..0.75f)
                        }
                    }
                }
            }

            // Theme color & style
            Surface(shape = RoundedCornerShape(12.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(
                            modifier = Modifier
                                .size(30.dp)
                                .clip(CircleShape)
                                .background(parseHexColor(pickedHex ?: "#182C4E"))
                                .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
                        )
                        Text("테마 대표 색상: ${pickedHex ?: "자동"}", fontWeight = FontWeight.SemiBold)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(selected = bgType == "solid", onClick = { bgType = "solid" }, label = { Text("단색") })
                        FilterChip(selected = bgType == "gradient", onClick = { bgType = "gradient" }, label = { Text("그라디언트") })
                    }
                    Text(
                        "안내: v1.2.7부터 원본 명함 배경 이미지(background.png) 적용·추출 기능은 제거되었으며 깔끔한 테마 색상만 적용됩니다.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            // Auto-rectify & Apply buttons
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                OutlinedButton(
                    enabled = originalBytes != null,
                    onClick = {
                        vm.autoRectifyCardFront(cardId) {
                            scope.launch {
                                val frontName = vm.getCardSuspend(cardId)?.assets?.originalFront ?: "original.png"
                                originalBytes = vm.loadAssetBytes(cardId, frontName)
                            }
                        }
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Filled.AutoFixHigh, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("자동 투시 보정")
                }
                Button(
                    enabled = originalBytes != null,
                    onClick = {
                        val bytes = originalBytes ?: return@Button
                        vm.applyCropInspection(
                            cardId = cardId,
                            originalBytes = bytes,
                            logoBbox = if (logoEnabled) listOf(lx, ly, lw, lh) else null,
                            portraitBbox = if (portraitEnabled) listOf(px, py, pw, ph) else null,
                            transparentLogo = transparentLogo,
                            eyedropperHex = pickedHex,
                            backgroundType = bgType,
                            onDone = onBack,
                        )
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text("영역·테마 저장")
                }
            }

            Spacer(Modifier.height(16.dp))
        }
    }
}
