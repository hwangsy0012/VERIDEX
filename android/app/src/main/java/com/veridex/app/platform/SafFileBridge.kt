package com.veridex.app.platform

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.net.Uri
import android.provider.OpenableColumns
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream

/**
 * Storage Access Framework (SAF) staging bridge allowing Galaxy S23 Ultra users to open
 * `.vdxdb` / `.sqlite` / `.zip` / image / PDF files directly from My Files, Google Drive, or USB-C.
 */
object SafFileBridge {
    fun persistReadWritePermission(context: Context, uri: Uri) {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        runCatching {
            context.contentResolver.takePersistableUriPermission(uri, flags)
        }.onFailure {
            runCatching {
                context.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
        }
    }

    fun queryDisplayName(context: Context, uri: Uri): String {
        runCatching {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { c ->
                    if (c.moveToFirst()) return c.getString(0)
                }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "veridex_file"
    }

    fun isPdf(context: Context, uri: Uri): Boolean {
        val mime = context.contentResolver.getType(uri)
        if (mime == "application/pdf") return true
        return queryDisplayName(context, uri).lowercase().endsWith(".pdf")
    }

    suspend fun readBytes(context: Context, uri: Uri): ByteArray? = withContext(Dispatchers.IO) {
        runCatching {
            context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        }.getOrNull()
    }

    suspend fun readNormalizedImagePng(context: Context, uri: Uri, maxDim: Int = 2600): ByteArray? =
        withContext(Dispatchers.IO) {
            val raw = readBytes(context, uri) ?: return@withContext null
            val bmp = BitmapFactory.decodeByteArray(raw, 0, raw.size) ?: return@withContext raw
            try {
                val longest = maxOf(bmp.width, bmp.height)
                val scaled = if (longest > maxDim) {
                    val ratio = maxDim.toFloat() / longest.toFloat()
                    Bitmap.createScaledBitmap(
                        bmp,
                        (bmp.width * ratio).toInt().coerceAtLeast(1),
                        (bmp.height * ratio).toInt().coerceAtLeast(1),
                        true,
                    )
                } else {
                    bmp
                }
                val out = ByteArrayOutputStream()
                scaled.compress(Bitmap.CompressFormat.PNG, 100, out)
                if (scaled !== bmp) scaled.recycle()
                out.toByteArray()
            } finally {
                bmp.recycle()
            }
        }

    fun rotateBitmapBytesPng(raw: ByteArray, degreesCw: Float): ByteArray {
        val bmp = BitmapFactory.decodeByteArray(raw, 0, raw.size) ?: return raw
        val matrix = Matrix().apply { postRotate(degreesCw) }
        val rotated = Bitmap.createBitmap(bmp, 0, 0, bmp.width, bmp.height, matrix, true)
        val out = ByteArrayOutputStream()
        rotated.compress(Bitmap.CompressFormat.PNG, 100, out)
        bmp.recycle()
        if (rotated !== bmp) rotated.recycle()
        return out.toByteArray()
    }

    suspend fun copyUriToFile(context: Context, uri: Uri, dest: File): Boolean =
        withContext(Dispatchers.IO) {
            runCatching {
                dest.parentFile?.mkdirs()
                val input = context.contentResolver.openInputStream(uri) ?: return@runCatching false
                input.use { src ->
                    FileOutputStream(dest).use { dst ->
                        src.copyTo(dst)
                    }
                }
                true
            }.getOrDefault(false)
        }

    suspend fun writeFileToUri(context: Context, src: File, uri: Uri): Boolean =
        withContext(Dispatchers.IO) {
            runCatching {
                val out = context.contentResolver.openOutputStream(uri, "wt")
                    ?: context.contentResolver.openOutputStream(uri)
                    ?: return@runCatching false
                out.use { dst ->
                    src.inputStream().use { input -> input.copyTo(dst) }
                }
                true
            }.getOrDefault(false)
        }
}
