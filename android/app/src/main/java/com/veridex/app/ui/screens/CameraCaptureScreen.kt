package com.veridex.app.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.CameraAlt
import androidx.compose.material.icons.filled.FlashOff
import androidx.compose.material.icons.filled.FlashOn
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.veridex.app.platform.SafFileBridge
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.viewmodel.VeridexViewModel
import java.io.File

/**
 * CameraX high-resolution capture screen tuned for Galaxy S23 Ultra (9:5 business card guide,
 * tap-to-focus, torch/flash toggle, Front/Back switcher).
 */
@Composable
fun CameraCaptureScreen(
    initialFront: Boolean,
    vm: VeridexViewModel,
    onCaptured: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current

    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted -> hasPermission = granted }

    LaunchedEffect(Unit) {
        if (!hasPermission) permissionLauncher.launch(Manifest.permission.CAMERA)
    }

    var isFront by remember { mutableStateOf(initialFront) }
    var torchOn by remember { mutableStateOf(false) }
    var capturing by remember { mutableStateOf(false) }
    var cameraRef by remember { mutableStateOf<Camera?>(null) }
    var imageCapture by remember { mutableStateOf<ImageCapture?>(null) }
    val previewView = remember { PreviewView(context) }

    LaunchedEffect(hasPermission) {
        if (!hasPermission) return@LaunchedEffect
        val providerFuture = ProcessCameraProvider.getInstance(context)
        providerFuture.addListener({
            val provider = providerFuture.get()
            val preview = Preview.Builder().build().also {
                it.surfaceProvider = previewView.surfaceProvider
            }
            val capture = ImageCapture.Builder()
                .setCaptureMode(ImageCapture.CAPTURE_MODE_MAXIMIZE_QUALITY)
                .build()
            imageCapture = capture
            runCatching {
                provider.unbindAll()
                cameraRef = provider.bindToLifecycle(
                    lifecycleOwner,
                    CameraSelector.DEFAULT_BACK_CAMERA,
                    preview,
                    capture,
                )
            }
        }, ContextCompat.getMainExecutor(context))
    }

    if (!hasPermission) {
        Box(
            modifier = Modifier.fillMaxSize().background(Color(0xFF0F172A)),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("명함 촬영을 위해 카메라 권한이 필요합니다.", color = Color.White)
                Button(onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) }) {
                    Text("권한 허용")
                }
                Button(onClick = onBack) { Text("닫기") }
            }
        }
        return
    }

    Box(modifier = Modifier.fillMaxSize().background(Color.Black)) {
        AndroidView(
            factory = { previewView },
            modifier = Modifier
                .fillMaxSize()
                .pointerInput(Unit) {
                    detectTapGestures { offset ->
                        val point = previewView.meteringPointFactory.createPoint(offset.x, offset.y)
                        cameraRef?.cameraControl?.startFocusAndMetering(
                            FocusMeteringAction.Builder(point).build(),
                        )
                    }
                },
        )

        // 9:5 business card alignment frame
        Canvas(modifier = Modifier.fillMaxSize()) {
            val frameW = size.width * 0.88f
            val frameH = frameW * (5f / 9f)
            val left = (size.width - frameW) / 2f
            val top = (size.height - frameH) / 2f - 40f

            drawRect(color = Color.Black.copy(alpha = 0.42f))
            drawRoundRect(
                color = VeridexGold,
                topLeft = Offset(left, top),
                size = Size(frameW, frameH),
                cornerRadius = CornerRadius(24f, 24f),
                style = Stroke(width = 5f),
            )
        }

        // Top controls
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 18.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, "뒤로", tint = Color.White)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = isFront,
                    onClick = { isFront = true },
                    label = { Text("앞면") },
                )
                FilterChip(
                    selected = !isFront,
                    onClick = { isFront = false },
                    label = { Text("뒷면") },
                )
            }
            IconButton(
                onClick = {
                    torchOn = !torchOn
                    cameraRef?.cameraControl?.enableTorch(torchOn)
                },
            ) {
                Icon(
                    if (torchOn) Icons.Filled.FlashOn else Icons.Filled.FlashOff,
                    "플래시",
                    tint = if (torchOn) VeridexGold else Color.White,
                )
            }
        }

        // Bottom shutter
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 36.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Surface(
                color = Color.Black.copy(alpha = 0.55f),
                shape = RoundedCornerShape(999.dp),
            ) {
                Text(
                    "가이드 안에 명함을 맞추고 화면을 탭해 초점을 맞추세요",
                    color = Color.White,
                    style = MaterialTheme.typography.labelSmall,
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
                )
            }
            Surface(
                onClick = {
                    val cap = imageCapture ?: return@Surface
                    if (capturing) return@Surface
                    capturing = true
                    val tmpFile = File.createTempFile("vdx_cap_", ".jpg", context.cacheDir)
                    val opts = ImageCapture.OutputFileOptions.Builder(tmpFile).build()
                    cap.takePicture(
                        opts,
                        ContextCompat.getMainExecutor(context),
                        object : ImageCapture.OnImageSavedCallback {
                            override fun onImageSaved(outputFileResults: ImageCapture.OutputFileResults) {
                                val bytes = tmpFile.readBytes()
                                val exifDeg = runCatching {
                                    when (
                                        android.media.ExifInterface(tmpFile.absolutePath)
                                            .getAttributeInt(
                                                android.media.ExifInterface.TAG_ORIENTATION,
                                                android.media.ExifInterface.ORIENTATION_NORMAL,
                                            )
                                    ) {
                                        android.media.ExifInterface.ORIENTATION_ROTATE_90 -> 90f
                                        android.media.ExifInterface.ORIENTATION_ROTATE_180 -> 180f
                                        android.media.ExifInterface.ORIENTATION_ROTATE_270 -> 270f
                                        else -> 0f
                                    }
                                }.getOrDefault(0f)
                                tmpFile.delete()
                                val rotated = SafFileBridge.rotateBitmapBytesPng(bytes, exifDeg)
                                vm.setCapturedImage(isFront, rotated)
                                capturing = false
                                onCaptured()
                            }

                            override fun onError(exception: ImageCaptureException) {
                                tmpFile.delete()
                                capturing = false
                            }
                        },
                    )
                },
                shape = CircleShape,
                color = Color.White,
                shadowElevation = 6.dp,
                modifier = Modifier.size(72.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        Icons.Filled.CameraAlt,
                        contentDescription = "촬영",
                        tint = Color(0xFF0F172A),
                        modifier = Modifier.size(32.dp),
                    )
                }
            }
        }
    }
}
