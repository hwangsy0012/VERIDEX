package com.veridex.app.platform

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.print.PrintAttributes
import android.print.PrintManager
import android.provider.ContactsContract
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.content.FileProvider
import com.veridex.app.bridge.BusinessCard
import java.io.File

/**
 * Native Android card actions: Dial, SMS, Email, Web/SNS, Copy, Save to Samsung Contacts,
 * Share via FileProvider (.vcf/.csv/.zip), and A4 Print/PDF via WebView PrintManager.
 */
object AndroidCardActions {
    fun dial(context: Context, number: String) {
        val clean = number.replace(Regex("[^0-9+#*]"), "")
        if (clean.isEmpty()) return
        runCatching {
            context.startActivity(Intent(Intent.ACTION_DIAL, Uri.parse("tel:$clean")))
        }
    }

    fun sms(context: Context, number: String) {
        val clean = number.replace(Regex("[^0-9+]"), "")
        if (clean.isEmpty()) return
        runCatching {
            context.startActivity(Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:$clean")))
        }
    }

    fun email(context: Context, address: String) {
        runCatching {
            context.startActivity(Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:${address.trim()}")))
        }
    }

    fun openUrl(context: Context, rawUrl: String) {
        val normalized = if (rawUrl.startsWith("http://") || rawUrl.startsWith("https://")) {
            rawUrl.trim()
        } else {
            "https://${rawUrl.trim()}"
        }
        runCatching {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(normalized)))
        }
    }

    fun copyText(context: Context, label: String, text: String) {
        val cb = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cb.setPrimaryClip(ClipData.newPlainText(label, text))
    }

    fun saveToContacts(context: Context, card: BusinessCard) {
        val p = card.profile
        val intent = Intent(ContactsContract.Intents.Insert.ACTION).apply {
            type = ContactsContract.RawContacts.CONTENT_TYPE
            putExtra(ContactsContract.Intents.Insert.NAME, p.displayName())
            putExtra(ContactsContract.Intents.Insert.COMPANY, p.displayCompany())
            putExtra(ContactsContract.Intents.Insert.JOB_TITLE, p.roleSummary())
            p.primaryPhone()?.let { putExtra(ContactsContract.Intents.Insert.PHONE, it) }
            p.emails.firstOrNull()?.let { putExtra(ContactsContract.Intents.Insert.EMAIL, it) }
            p.addresses.firstOrNull()?.let { putExtra(ContactsContract.Intents.Insert.POSTAL, it) }
            p.websites.firstOrNull()?.let { putExtra(ContactsContract.Intents.Insert.NOTES, "Web: $it") }
        }
        runCatching { context.startActivity(intent) }
    }

    fun shareFile(context: Context, file: File, mimeType: String, title: String) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        val share = Intent(Intent.ACTION_SEND).apply {
            type = mimeType
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runCatching {
            context.startActivity(Intent.createChooser(share, title))
        }
    }

    fun printHtml(context: Context, jobName: String, html: String) {
        val webView = WebView(context).apply {
            settings.javaScriptEnabled = false
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean = true
                override fun onPageFinished(view: WebView?, url: String?) {
                    val pm = context.getSystemService(Context.PRINT_SERVICE) as PrintManager
                    val adapter = createPrintDocumentAdapter(jobName)
                    val attrs = PrintAttributes.Builder()
                        .setMediaSize(PrintAttributes.MediaSize.ISO_A4)
                        .build()
                    pm.print(jobName, adapter, attrs)
                }
            }
        }
        webView.loadDataWithBaseURL(null, html, "text/html", "UTF-8", null)
    }
}
