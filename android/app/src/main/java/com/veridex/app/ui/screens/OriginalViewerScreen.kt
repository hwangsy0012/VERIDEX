package com.veridex.app.ui.screens

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.FitScreen
import androidx.compose.material.icons.filled.RotateLeft
import androidx.compose.material.icons.filled.RotateRight
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.veridex.app.ui.components.decodeBytesToImageBitmap
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OriginalViewerScreen(
    cardId: String,
    state: VeridexUiState,
    vm: VeridexViewModel,
    onBack: () -> Unit,
) {
    var side by remember { mutableStateOf("front") }
    var imageBytes by remember { mutableStateOf<ByteArray?>(null) }
    var hasBack by remember { mutableStateOf(false) }

    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }

    val transformState = rememberTransformableState { zoomChange, panChange, _ ->
        scale = (scale * zoomChange).coerceIn(1f, 3.5f)
        offset = if (scale > 1f) offset + panChange else Offset.Zero
    }

    LaunchedEffect(cardId, side, state.assetVersion) {
        val card = vm.getCardSuspend(cardId)
        hasBack = card?.assets?.originalBack != null
        val filename = if (side == "back") "original_back.png" else (card?.assets?.originalFront ?: "original.png")
        imageBytes = vm.loadAssetBytes(cardId, filename)
        scale = 1f
        offset = Offset.Zero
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
                title = { Text("원본 명함 크게 보기", fontWeight = FontWeight.Bold) },
                actions = {
                    IconButton(onClick = { scale = 1f; offset = Offset.Zero }) {
                        Icon(Icons.Filled.FitScreen, "화면 맞춤")
                    }
                    IconButton(onClick = { vm.rotateAndSaveCardAsset(cardId, side, 3) }) {
                        Icon(Icons.Filled.RotateLeft, "반시계 90° 회전 저장")
                    }
                    IconButton(onClick = { vm.rotateAndSaveCardAsset(cardId, side, 1) }) {
                        Icon(Icons.Filled.RotateRight, "시계 90° 회전 저장")
                    }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(Color(0xFF0B1120))
                .padding(padding),
        ) {
            if (hasBack) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilterChip(
                        selected = side == "front",
                        onClick = { side = "front" },
                        label = { Text("앞면 원본") },
                    )
                    FilterChip(
                        selected = side == "back",
                        onClick = { side = "back" },
                        label = { Text("뒷면 원본") },
                    )
                }
            }

            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .transformable(state = transformState),
                contentAlignment = Alignment.Center,
            ) {
                val bmp = remember(imageBytes) { decodeBytesToImageBitmap(imageBytes) }
                if (bmp != null) {
                    Image(
                        bitmap = bmp,
                        contentDescription = "원본 명함",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxSize()
                            .graphicsLayer(
                                scaleX = scale,
                                scaleY = scale,
                                translationX = offset.x,
                                translationY = offset.y,
                            ),
                    )
                } else {
                    Text("저장된 원본 이미지가 없습니다.", color = Color.White.copy(alpha = 0.7f))
                }
            }
        }
    }
}
