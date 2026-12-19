package com.ardia.android.document

import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.Process
import android.util.Base64
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.ardia.android.R
import com.ardia.android.theme.ArdiaRustTheme
import com.ardia.android.theme.ThemeChoice
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

private sealed interface DocumentPreview {
    data object Loading : DocumentPreview
    data object Unavailable : DocumentPreview
    data object TooLarge : DocumentPreview
    data class Ready(val html: String) : DocumentPreview
}

class HtmlDocumentActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val preview by produceState<DocumentPreview>(DocumentPreview.Loading) {
                value = readDocument(intent)
            }
            ArdiaRustTheme(ThemeChoice(null, null, "system")) {
                Surface(Modifier.fillMaxSize()) {
                    Column(Modifier.safeDrawingPadding()) {
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(stringResource(R.string.html_document_title), style = MaterialTheme.typography.titleMedium)
                            TextButton(onClick = ::finish) { Text(stringResource(R.string.html_document_close)) }
                        }
                        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                            when (val result = preview) {
                                DocumentPreview.Loading -> CircularProgressIndicator()
                                DocumentPreview.Unavailable -> Text(stringResource(R.string.html_document_unavailable))
                                DocumentPreview.TooLarge -> Text(stringResource(R.string.html_document_too_large))
                                is DocumentPreview.Ready -> AndroidView(
                                    factory = { context ->
                                        WebView(context).apply {
                                            settings.javaScriptEnabled = false
                                            settings.allowFileAccess = false
                                            settings.allowContentAccess = false
                                            settings.blockNetworkLoads = true
                                            webViewClient = object : WebViewClient() {
                                                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true
                                            }
                                            loadData(result.html, "text/html;charset=utf-8", "base64")
                                        }
                                    },
                                    modifier = Modifier.fillMaxSize(),
                                    onRelease = { it.destroy() },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private suspend fun readDocument(request: Intent): DocumentPreview = withContext(Dispatchers.IO) {
        val uri = request.data ?: return@withContext DocumentPreview.Unavailable
        val authority = uri.authority
        val hasReadGrant = request.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0
        if (!HtmlDocument.canRead(request.action, uri.scheme, authority, hasReadGrant)) {
            return@withContext DocumentPreview.Unavailable
        }
        try {
            if (authority == null ||
                checkUriPermission(uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION) != PackageManager.PERMISSION_GRANTED ||
                packageManager.resolveContentProvider(authority, 0)?.packageName == packageName ||
                (request.type ?: contentResolver.getType(uri)) != HtmlDocument.MIME_TYPE
            ) return@withContext DocumentPreview.Unavailable
            val input = contentResolver.openInputStream(uri) ?: return@withContext DocumentPreview.Unavailable
            val content = input.use { HtmlDocument.read(it) { ensureActive() } }
                ?: return@withContext DocumentPreview.TooLarge
            DocumentPreview.Ready(Base64.encodeToString(content, Base64.NO_WRAP))
        } catch (_: IOException) {
            DocumentPreview.Unavailable
        } catch (_: SecurityException) {
            DocumentPreview.Unavailable
        } catch (_: IllegalArgumentException) {
            DocumentPreview.Unavailable
        }
    }
}
