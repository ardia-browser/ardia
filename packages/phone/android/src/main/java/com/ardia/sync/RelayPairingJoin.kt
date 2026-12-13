package com.ardia.sync

import com.ardia.sync.core.SyncKeys
import com.google.crypto.tink.subtle.Hkdf
import com.google.crypto.tink.subtle.X25519
import java.util.Base64
import java.util.UUID
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Call
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject

internal class RelayPairingJoin(baseUrl: String = RelaySyncClient.DEFAULT_URL) {
    private val url = RelaySyncClient.normalizeBaseUrl(baseUrl)
    private val pending = AtomicBoolean(true)
    @Volatile private var call: Call? = null

    fun cancel() {
        if (pending.compareAndSet(true, false)) call?.cancel()
    }

    fun beginActivation(): Boolean = pending.compareAndSet(true, false)

    suspend fun join(controller: SyncController, input: String) = withContext(Dispatchers.IO) {
        val code = input.trim().replace(" ", "").uppercase()
        require(code.matches(Regex("[A-HJ-NP-Z2-9]{6}")))
        val state = controller.state.value
        check(!state.isEnabled && !state.isDemo)
        val privateKey = X25519.generatePrivateKey()
        val seed = RelayEd25519.generateSeed()
        try {
            val publicKey = X25519.publicFromPrivate(privateKey)
            val body = JSONObject()
                .put("code", code)
                .put("device_name", state.deviceName)
                .put("ed25519_pub", RelayEd25519.base64Url(RelayEd25519.publicKey(seed)))
                .put("joiner_payload", RelayEd25519.base64Url(publicKey))
            val slot = request("join", body)
            val id = slot.getString("slot_id")
            require(UUID.fromString(id).toString() == id)
            val opener = Base64.getUrlDecoder().decode(slot.getString("opener_payload"))
            require(opener.size == 32)
            val approval = withTimeoutOrNull(180_000L) { awaitApproval(id) } ?: throw Expired()
            val chain = approval.getString("chain_tag")
            val bundle = Base64.getUrlDecoder().decode(approval.getString("confirm_bundle"))
            val salt = (code + id).toByteArray() + opener + publicKey
            val shared = X25519.computeSharedSecret(privateKey, opener)
            val plain = openBundle(bundle, shared, salt, "$id:$chain")
            val cdk = plain.copyOf(32)
            try {
                val deviceId = String(plain, 32, plain.size - 32, Charsets.UTF_8)
                require(deviceId.matches(Regex("[A-Za-z0-9_-]{1,128}")))
                require(SyncKeys(cdk).chainTag == chain)
                val client = RelaySyncClient(url, chain, deviceId, seed.copyOf())
                client.hello()
                currentCoroutineContext().ensureActive()
                check(controller.connectPaired(this@RelayPairingJoin, client, cdk, seed) == ConnectResult.Connected)
            } finally {
                cdk.fill(0)
                plain.fill(0)
            }
        } finally {
            privateKey.fill(0)
            seed.fill(0)
        }
    }

    private fun openBundle(bundle: ByteArray, shared: ByteArray, salt: ByteArray, binding: String): ByteArray {
        val key = try {
            require(shared.any { it != 0.toByte() })
            Hkdf.computeHkdf("HmacSHA256", shared, salt, PAIRING_INFO.toByteArray(), 32)
        } finally {
            shared.fill(0)
        }
        try {
            require(bundle.size in 61..188)
            return Cipher.getInstance("AES/GCM/NoPadding").run {
                init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, bundle, 0, 12))
                updateAAD(binding.toByteArray())
                doFinal(bundle, 12, bundle.size - 12)
            }
        } finally {
            key.fill(0)
        }
    }

    private suspend fun awaitApproval(id: String): JSONObject {
        while (pending.get()) {
            delay(2_000)
            val reply = request("$id/poll?consume=true")
            when (reply.getString("status")) {
                "confirmed" -> return reply
                "waiting", "joined" -> continue
                else -> throw Expired()
            }
        }
        throw Expired()
    }

    private fun request(path: String, body: JSONObject? = null): JSONObject {
        val request = Request.Builder().url("$url/v1/pair/$path")
        if (body != null) request.post(body.toString().toRequestBody("application/json".toMediaType()))
        val active = http.newCall(request.build())
        call = active
        try {
            check(pending.get())
            active.execute().use { response ->
                if (response.code == 404 || response.code == 410) throw Expired()
                check(response.isSuccessful)
                val source = requireNotNull(response.body).source()
                require(!source.request(8193L))
                return JSONObject(source.readUtf8())
            }
        } finally {
            call = null
        }
    }

    class Expired : Exception()

    companion object {
        const val PAIRING_INFO = "ardia-sync-pair-cdk/v2"

        private val http = OkHttpClient.Builder()
            .callTimeout(15, TimeUnit.SECONDS)
            .followRedirects(false)
            .retryOnConnectionFailure(false)
            .build()
    }
}
