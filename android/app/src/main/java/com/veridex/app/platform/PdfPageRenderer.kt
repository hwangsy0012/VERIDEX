package com.veridex.app.platform

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Native Android PDF page renderer matching PC `Windows.Data.Pdf` (~2600px long edge).
 */
object PdfPageRenderer {
    private const val TARGET_LONG_EDGE = 2600f

    suspend fun renderUriPagesToPng(context: Context, uri: Uri, maxPages: Int = 20): List<ByteArray> =
        withContext(Dispatchers.IO) {
            val pages = mutableListOf<ByteArray>()
            val pfd = context.contentResolver.openFileDescriptor(uri, "r") ?: return@withContext pages
            pfd.use { descriptor ->
                PdfRenderer(descriptor).use { renderer ->
                    val count = renderer.pageCount.coerceAtMost(maxPages)
                    for (i in 0 until count) {
                        renderer.openPage(i).use { page ->
                            val longest = max(page.width, page.height).coerceAtLeast(1).toFloat()
                            val scale = (TARGET_LONG_EDGE / longest).coerceIn(1f, 4f)
                            val w = (page.width * scale).roundToInt().coerceAtLeast(1)
                            val h = (page.height * scale).roundToInt().coerceAtLeast(1)
                            val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                            try {
                                bitmap.eraseColor(Color.WHITE)
                                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_PRINT)
                                val out = ByteArrayOutputStream()
                                bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
                                pages.add(out.toByteArray())
                            } finally {
                                bitmap.recycle()
                            }
                        }
                    }
                }
            }
            pages
        }
}
