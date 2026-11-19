package com.bb_docs.hermitix.media.mobile

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/** 服务端返回的媒体条目（camelCase JSON） */
data class MediaItem(
    val id: String,
    val titleRaw: String?,
    val objectKey: String?,
    val fileSize: Long?,
) {
    fun title(): String = titleRaw?.takeIf { it.isNotBlank() } ?: objectKey ?: id
}

class ApiException(message: String, val code: Int) : Exception(message)

/** /play 返回的播放地址（预签名直链 + 服务端 Range 代理回落） */
data class PlayInfo(
    val mediaId: String,
    val url: String,
    val proxyUrl: String,
    val expiresAt: String?,
)

/**
 * 服务端 HTTP 客户端：OkHttp + org.json（与 TV 端同一套依赖与风格）。
 * 手机端职责：绑定扫码得到的 pairId 换 token，再带 token 浏览与播放。
 */
class ApiClient(private val baseUrl: String, private val token: String? = null) {

    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .build()

    private suspend fun call(method: String, path: String, body: JSONObject? = null): JSONObject =
        withContext(Dispatchers.IO) {
            val payload = body?.toString()?.toRequestBody(JSON_TYPE) ?: "{}".toRequestBody(JSON_TYPE)
            val rb = Request.Builder().url(baseUrl + path)
            if (!token.isNullOrBlank()) rb.header("Authorization", "Bearer $token")
            when (method) {
                "POST" -> rb.post(payload)
                else -> rb.get()
            }
            http.newCall(rb.build()).execute().use { resp ->
                val text = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    val msg = try { JSONObject(text).optString("message") } catch (_: Exception) { "" }
                    throw ApiException(msg.ifBlank { "HTTP ${resp.code}" }, resp.code)
                }
                if (text.isBlank()) JSONObject() else JSONObject(text)
            }
        }

    /** 健康检查：绑定前先确认服务器可达，给出可读错误而非笼统超时 */
    suspend fun health(): JSONObject = call("GET", "/api/health")

    /** 绑定扫码得到的 pairId，换 7 天 access_token；410 = 配对不存在或已过期 */
    suspend fun bindPair(pairId: String, userId: String): String {
        val r = call("POST", "/api/auth/pair/$pairId/bind", JSONObject().put("user_id", userId))
        return r.getString("access_token")
    }

    /** 媒体库分页列表：返回 (总数, 本页条目) */
    suspend fun media(page: Int, size: Int): Pair<Long, List<MediaItem>> =
        withContext(Dispatchers.IO) {
            val r = call("GET", "/api/media?page=$page&size=$size")
            val items = r.getJSONArray("items")
            Pair(
                r.optLong("total", 0),
                (0 until items.length()).map { i ->
                    val o = items.getJSONObject(i)
                    MediaItem(
                        id = o.getString("id"),
                        titleRaw = o.strOr("titleRaw"),
                        objectKey = o.strOr("objectKey"),
                        fileSize = o.longOr("fileSize"),
                    )
                },
            )
        }

    /** 取播放地址：预签名直链 + 服务端 Range 代理回落 */
    suspend fun play(mediaId: String): PlayInfo {
        val r = call("POST", "/api/media/$mediaId/play")
        return PlayInfo(
            mediaId = r.optString("media_id"),
            url = r.getString("url"),
            proxyUrl = r.optString("proxy_url"),
            expiresAt = r.strOr("expires_at"),
        )
    }

    /** 上报续播位置（返回列表 / 退出时调用，与 TV 端同语义） */
    suspend fun recordPlayback(mediaId: String, positionSeconds: Long, durationSeconds: Long?) {
        val body = JSONObject()
            .put("item_id", mediaId)
            .put("position_seconds", positionSeconds)
        if (durationSeconds != null) body.put("duration_seconds", durationSeconds)
        call("POST", "/api/playback/record", body)
    }

    /** 代理回落地址补 token（代理路径本身不携带凭据） */
    fun proxyUrlOf(path: String): String {
        val sep = if (path.contains('?')) '&' else '?'
        return baseUrl + path + sep + "token=" + token
    }

    private fun JSONObject.strOr(name: String): String? = if (isNull(name)) null else optString(name)
    private fun JSONObject.longOr(name: String): Long? = if (isNull(name)) null else optLong(name)
    companion object {
        val JSON_TYPE = "application/json; charset=utf-8".toMediaType()

        /**
         * 从扫码内容提取 pairId：
         * 支持 hermitix://pair/{id}（TV 端二维码内容）与裸 pairId（32 位十六进制）。
         * @return null = 无法识别的内容
         */
        fun pairIdFrom(contents: String): String? {
            val s = contents.trim()
            val prefix = "hermitix://pair/"
            return when {
                s.startsWith(prefix) -> s.removePrefix(prefix).takeIf { it.isNotBlank() }
                s.matches(Regex("[0-9a-fA-F]{16,64}")) -> s
                else -> null
            }
        }
    }
}
