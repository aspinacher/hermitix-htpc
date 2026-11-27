package com.bb_docs.hermitix.media.tv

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
    val duration: Int?,
) {
    fun title(): String = titleRaw?.takeIf { it.isNotBlank() } ?: objectKey ?: id
}

data class Category(val id: String, val name: String, val parentId: String?, val sort: Int)

data class PlayInfo(val mediaId: String, val url: String, val proxyUrl: String, val expiresAt: String?)

data class TranscodeTask(
    val id: String,
    val status: String,
    val progress: Int,
    val outputKey: String?,
    val errorMsg: String?,
)

class ApiException(message: String, val code: Int) : Exception(message)

/**
 * 服务端 HTTP 客户端：OkHttp + org.json（避免引入序列化处理器）。
 * 所有方法挂起执行在 IO 线程；非 2xx 抛 [ApiException]。
 */
class ApiClient(private val baseUrl: String, private val token: String? = null) {

    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()

    fun withToken(t: String): ApiClient = ApiClient(baseUrl, t)

    private suspend fun call(method: String, path: String, body: JSONObject? = null): JSONObject =
        withContext(Dispatchers.IO) {
            val payload = body?.toString()?.toRequestBody(JSON_TYPE)
                ?: "{}".toRequestBody(JSON_TYPE)
            val rb = Request.Builder().url(baseUrl + path)
            if (!token.isNullOrBlank()) rb.header("Authorization", "Bearer $token")
            when (method) {
                "POST" -> rb.post(payload)
                "PUT" -> rb.put(payload)
                "DELETE" -> rb.delete()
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

    private suspend fun callList(method: String, path: String): List<JSONObject> =
        withContext(Dispatchers.IO) {
            val rb = Request.Builder().url(baseUrl + path)
            if (!token.isNullOrBlank()) rb.header("Authorization", "Bearer $token")
            http.newCall(rb.build()).execute().use { resp ->
                val text = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) throw ApiException("HTTP ${resp.code}", resp.code)
                val arr = org.json.JSONArray(text)
                (0 until arr.length()).map { arr.getJSONObject(it) }
            }
        }

    private fun JSONObject.strOr(name: String): String? =
        if (isNull(name)) null else optString(name)

    private fun JSONObject.longOr(name: String): Long? = if (isNull(name)) null else optLong(name)
    private fun JSONObject.intOr(name: String): Int? = if (isNull(name)) null else optInt(name)

    // ---------- 发现与鉴权 ----------

    suspend fun discover(): JSONObject = call("GET", "/api/discover")

    suspend fun health(): JSONObject = call("GET", "/api/health")

    /** 代理回落地址补 token（代理路径本身不携带凭据） */
    fun proxyUrlOf(path: String): String {
        val sep = if (path.contains('?')) '&' else '?'
        return baseUrl + path + sep + "token=" + token
    }

    /** 创建扫码配对：返回 pairId 与二维码内容（hermitix://pair/{id}） */
    suspend fun createPair(): Pair<String, String> {
        val r = call("POST", "/api/auth/pair")
        return Pair(r.getString("pair_id"), r.optString("qr_code_data"))
    }

    /** 手机 / Web 端绑定（TV 端一般不调用，保留给调试） */
    suspend fun bindPair(pairId: String, userId: String): String? {
        val r = call("POST", "/api/auth/pair/$pairId/bind",
            JSONObject().put("user_id", userId))
        return r.optString("access_token").ifBlank { null }
    }

    /** 轮询绑定结果：pending / expired / bound(含 token) */
    suspend fun pollPair(pairId: String): Pair<String, String?> {
        val r = call("GET", "/api/auth/pair/$pairId")
        val status = r.optString("status", "pending")
        return Pair(status, r.strOr("access_token"))
    }

    // ---------- 媒体库 ----------

    suspend fun categories(): List<Category> =
        callList("GET", "/api/categories").map {
            Category(
                it.getString("id"),
                it.getString("name"),
                it.strOr("parentId"),
                it.optInt("sort", 100),
            )
        }

    suspend fun media(page: Int, size: Int, categoryId: String? = null): Pair<Long, List<MediaItem>> {
        val cid = categoryId?.takeIf { it.isNotBlank() }?.let { "&category_id=$it" } ?: ""
        val r = call("GET", "/api/media?page=$page&size=$size$cid")
        val items = r.getJSONArray("items")
        return Pair(
            r.optLong("total", 0),
            (0 until items.length()).map { i ->
                val o = items.getJSONObject(i)
                MediaItem(
                    id = o.getString("id"),
                    titleRaw = o.strOr("titleRaw"),
                    objectKey = o.strOr("objectKey"),
                    fileSize = o.longOr("fileSize"),
                    duration = o.intOr("duration"),
                )
            },
        )
    }

    // ---------- 播放 ----------

    suspend fun play(mediaId: String): PlayInfo {
        val r = call("POST", "/api/media/$mediaId/play")
        return PlayInfo(
            mediaId = r.optString("media_id"),
            url = r.getString("url"),
            proxyUrl = r.optString("proxy_url"),
            expiresAt = r.strOr("expires_at"),
        )
    }

    /** 上报续播位置（暂停 / 结束时调用） */
    suspend fun recordPlayback(mediaId: String, positionSeconds: Long, durationSeconds: Long?) {
        val body = JSONObject()
            .put("item_id", mediaId)
            .put("position_seconds", positionSeconds)
        if (durationSeconds != null) body.put("duration_seconds", durationSeconds)
        call("POST", "/api/playback/record", body)
    }

    // ---------- 转码 ----------

    suspend fun submitTranscode(mediaId: String, profile: String = "faststart"): String {
        val r = call("POST", "/api/transcode",
            JSONObject().put("item_id", mediaId).put("profile", profile))
        return r.getString("task_id")
    }

    suspend fun transcodeStatus(taskId: String): TranscodeTask {
        val r = call("GET", "/api/transcode/$taskId")
        return TranscodeTask(
            id = r.getString("id"),
            status = r.getString("status"),
            progress = r.optInt("progress", 0),
            outputKey = r.strOr("outputKey"),
            errorMsg = r.strOr("errorMsg"),
        )
    }

    private companion object {
        val JSON_TYPE = "application/json; charset=utf-8".toMediaType()
    }
}