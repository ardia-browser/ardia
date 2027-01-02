package com.ardia.blocking

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import com.ardia.browser.SystemTrust
import com.ardia.browser.reachesInternet
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.net.URL
import java.net.UnknownHostException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class FetchResponse(
    val status: Int,
    val body: ByteArray,
    val etag: String? = null,
    val lastModified: String? = null,
)

open class NetworkUnavailableException(message: String = "network unavailable") : IOException(message)

class ExpensiveNetworkException(message: String = "metered network") : NetworkUnavailableException(message)

class ResponseTooLargeException : IOException("response too large")

interface FilterListDownloader {
    suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse
}

interface NetworkStatus {
    val isOnline: Boolean
    val isExpensive: Boolean
}

class AndroidNetworkStatus(context: Context) : NetworkStatus {
    private val app = context.applicationContext ?: context

    override val isOnline: Boolean
        get() = app.reachesInternet()

    override val isExpensive: Boolean
        get() {
            val connectivity = app.getSystemService(ConnectivityManager::class.java) ?: return false
            val network = connectivity.activeNetwork ?: return false
            val capabilities = connectivity.getNetworkCapabilities(network) ?: return false
            if (!capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return false
            return connectivity.isActiveNetworkMetered
        }
}

class HttpFilterListDownloader internal constructor(
    private val network: NetworkStatus,
    private val timeoutMillis: Int,
    private val openConnection: (URL) -> HttpURLConnection,
) : FilterListDownloader {
    constructor(network: NetworkStatus, timeoutMillis: Int = 60_000) : this(network, timeoutMillis, SystemTrust::open)

    override suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse =
        withContext(Dispatchers.IO) {
            if (!network.isOnline) throw NetworkUnavailableException()
            if (!allowExpensive && network.isExpensive) throw ExpensiveNetworkException()
            val connection = openConnection(URL(url))
            try {
                connection.connectTimeout = timeoutMillis
                connection.readTimeout = timeoutMillis
                connection.useCaches = false
                connection.instanceFollowRedirects = true
                etag?.let { connection.setRequestProperty("If-None-Match", it) }
                lastModified?.let { connection.setRequestProperty("If-Modified-Since", it) }
                val status = connection.responseCode
                val body = if (status in 200..299) {
                    connection.inputStream.use { input ->
                        val out = ByteArrayOutputStream()
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val read = input.read(buffer)
                            if (read < 0) break
                            out.write(buffer, 0, read)
                            if (out.size() >= FilterLists.MAX_LIST_BYTES) throw ResponseTooLargeException()
                        }
                        out.toByteArray()
                    }
                } else {
                    ByteArray(0)
                }
                FetchResponse(status, body, connection.getHeaderField("ETag"), connection.getHeaderField("Last-Modified"))
            } catch (error: ResponseTooLargeException) {
                throw error
            } catch (error: IOException) {
                if (!network.isOnline) throw NetworkUnavailableException()
                throw error
            } finally {
                connection.disconnect()
            }
        }
}

internal object DownloadMessages {
    const val NOT_CONNECTED = "Your phone isn’t connected to the internet."
    const val TIMED_OUT = "The server took too long to respond. Ardia will try again later."
    const val NOT_FOUND = "The server can’t be found. Check the address and try again."
    const val GENERIC = "This list couldn’t be downloaded. Ardia will try again later."
    const val SERVER = "The server couldn’t provide this list right now. Ardia will try again later."

    fun forError(error: Throwable): String = when (error) {
        is FilterListException -> error.error.message
        is NetworkUnavailableException -> NOT_CONNECTED
        is SocketTimeoutException -> TIMED_OUT
        is UnknownHostException -> NOT_FOUND
        else -> GENERIC
    }
}
