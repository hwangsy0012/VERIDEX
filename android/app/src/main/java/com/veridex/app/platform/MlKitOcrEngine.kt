package com.veridex.app.platform

import android.graphics.BitmapFactory
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.korean.KoreanTextRecognizerOptions
import com.veridex.app.bridge.ExternalOcrLine
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlin.coroutines.resume

/**
 * On-device offline Korean + Latin OCR powered by Google ML Kit Text Recognition v2.
 * Returns normalized bounding-box lines for the shared Rust `veridex-vision` parser.
 */
object MlKitOcrEngine {
    private val recognizer by lazy {
        TextRecognition.getClient(KoreanTextRecognizerOptions.Builder().build())
    }

    suspend fun recognizeLines(imageBytes: ByteArray): List<ExternalOcrLine> = withContext(Dispatchers.IO) {
        val bitmap = BitmapFactory.decodeByteArray(imageBytes, 0, imageBytes.size)
            ?: return@withContext emptyList()
        val width = bitmap.width.coerceAtLeast(1).toFloat()
        val height = bitmap.height.coerceAtLeast(1).toFloat()
        val input = InputImage.fromBitmap(bitmap, 0)

        try {
            suspendCancellableCoroutine { cont ->
                recognizer.process(input)
                    .addOnSuccessListener { result ->
                        val lines = mutableListOf<ExternalOcrLine>()
                        for (block in result.textBlocks) {
                            for (line in block.lines) {
                                val text = line.text.trim()
                                val box = line.boundingBox
                                if (text.isNotEmpty() && box != null) {
                                    lines.add(
                                        ExternalOcrLine(
                                            text = text,
                                            x = (box.left / width).coerceIn(0f, 1f),
                                            y = (box.top / height).coerceIn(0f, 1f),
                                            w = (box.width() / width).coerceIn(0f, 1f),
                                            h = (box.height() / height).coerceIn(0f, 1f),
                                        ),
                                    )
                                }
                            }
                        }
                        if (cont.isActive) cont.resume(lines)
                    }
                    .addOnFailureListener {
                        if (cont.isActive) cont.resume(emptyList())
                    }
            }
        } finally {
            bitmap.recycle()
        }
    }
}
