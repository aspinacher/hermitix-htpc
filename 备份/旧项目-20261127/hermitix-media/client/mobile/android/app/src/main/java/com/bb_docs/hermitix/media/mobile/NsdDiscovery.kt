package com.bb_docs.hermitix.media.mobile

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo

/** 发现的服务端地址 */
data class ServerEndpoint(val host: String, val port: Int)

/**
 * 局域网自动发现：用系统 NsdManager（零第三方依赖）查找
 * 服务端 jmdns 注册的 `_hermitix-media._tcp.local.`（与 TV 端同一实现思路）。
 *
 * 注意：Android NSD 的 serviceType 不带 ".local." 后缀。
 */
class NsdDiscovery(private val context: Context) {

    private val nsd = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    @Volatile private var stopped = false

    fun start(onFound: (ServerEndpoint) -> Unit, onError: (String) -> Unit) {
        stopped = false
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                if (stopped) return
                nsd.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo?, errorCode: Int) {
                        onError("解析服务失败 code=$errorCode")
                    }

                    override fun onServiceResolved(info: NsdServiceInfo) {
                        if (stopped) return
                        val host = info.host?.hostAddress
                        if (host != null) {
                            onFound(ServerEndpoint(host, info.port))
                        }
                    }
                })
            }

            override fun onStartDiscoveryFailed(serviceType: String?, errorCode: Int) {
                onError("启动发现失败 code=$errorCode")
            }

            override fun onStopDiscoveryFailed(serviceType: String?, errorCode: Int) = Unit
            override fun onDiscoveryStarted(serviceType: String?) = Unit
            override fun onServiceLost(serviceInfo: NsdServiceInfo?) = Unit

            override fun onDiscoveryStopped(serviceType: String?) {
                discoveryListener = null
            }
        }
        discoveryListener = listener
        nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
    }

    fun stop() {
        stopped = true
        discoveryListener?.let { listener ->
            try {
                nsd.stopServiceDiscovery(listener)
            } catch (_: Exception) {
                // 已停止时忽略
            }
        }
        discoveryListener = null
    }

    private companion object {
        const val SERVICE_TYPE = "_hermitix-media._tcp."
    }
}
