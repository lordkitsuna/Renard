package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.Credentials
import app.renard.data.api.LocalNetworkGuard
import app.renard.data.api.RenardApi
import app.renard.data.api.isLocalNetwork
import java.net.InetAddress
import kotlinx.coroutines.test.runTest
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class LocalNetworkGuardTest {
    @Test
    fun knowsPrivateAddresses() {
        val cases = mapOf(
            "192.168.1.5" to true,
            "10.0.2.2" to true,
            "172.31.0.1" to true,
            "169.254.3.4" to true,
            "100.64.0.1" to true,
            "fd12::1" to true,
            "fe80::1" to true,
            "100.128.0.1" to false,
            "172.32.0.1" to false,
            "203.0.113.9" to false,
            "2001:db8::1" to false,
        )
        for ((address, local) in cases) {
            assertEquals(address, local, InetAddress.getByName(address).isLocalNetwork())
        }
    }

    @Test
    fun aNameThatLeadsHomeIsBlockedUntilAllowed() {
        var allowed = false
        val dns = object : Dns {
            override fun lookup(hostname: String): List<InetAddress> = listOf(InetAddress.getByName("192.168.1.5"))
        }
        // Answers at once, so that an allowed request needs no network.
        val http = OkHttpClient.Builder()
            .addInterceptor(LocalNetworkGuard(dns) { allowed })
            .addInterceptor { throw java.io.IOException("passed the guard") }
            .build()
        val credentials = Credentials("https://renard.example.org/".toHttpUrl(), "t")
        val request: () -> Unit = { runTest { RenardApi(http).me(credentials) } }
        assertThrows(ApiException.LocalNetworkBlocked::class.java) { request() }
        allowed = true
        assertThrows(ApiException.Unreachable::class.java) { request() }
    }
}
