package com.bb_docs.hermitix.media.mobile

import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.C
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.MediaItem as ExoMediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.trackselection.DefaultTrackSelector
import androidx.media3.ui.PlayerView
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Hermit Media 手机端：
 * 配对页（mDNS 自动发现填地址 + 扫码/手输配对码 → bind → 加密存 token）→ 媒体库列表 → ExoPlayer 播放。
 *
 * 国际化：中文（默认）/ English / 跟随系统（配对页顶部按钮切换，与 TV 端同策略）。
 * 播放控制：播放/暂停、进度 seek、时间、音轨与字幕选择（对标主流播放器最小集）。
 */
class MainActivity : ComponentActivity() {

    override fun attachBaseContext(newBase: Context?) {
        super.attachBaseContext(newBase?.let { LocaleManager.apply(it) })
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val store = TokenStore(this)
        setContent {
            MaterialTheme {
                var token by remember { mutableStateOf(store.token()) }
                var baseUrl by remember { mutableStateOf(store.baseUrl()) }
                var playing by remember { mutableStateOf<MediaItem?>(null) }
                if (token.isBlank() || baseUrl.isBlank()) {
                    ConnectScreen(
                        initialUrl = store.baseUrl().ifBlank { "http://192.168.1.10:18080" },
                        onBound = { url, t ->
                            store.save(url, t)
                            baseUrl = url
                            token = t
                        },
                    )
                } else {
                    // 返回键：播放页 → 列表（续播上报在 PlayerScreen onDispose 完成）
                    BackHandler(enabled = playing != null) { playing = null }
                    if (playing != null) {
                        PlayerScreen(server = baseUrl, token = token, item = playing!!, onBack = { playing = null })
                    } else {
                        LibraryScreen(
                            baseUrl = baseUrl,
                            token = token,
                            onOpenItem = { playing = it },
                            onLogout = {
                                store.clear()
                                token = ""
                                baseUrl = ""
                            },
                        )
                    }
                }
            }
        }
    }
}

/** 配对页：mDNS 自动发现填地址 + 扫码 / 手输配对码 → bind */
@Composable
fun ConnectScreen(initialUrl: String, onBound: (String, String) -> Unit) {
    val scope = rememberCoroutineScope()
    val activityContext = LocalContext.current
    val appContext = activityContext.applicationContext
    var url by remember { mutableStateOf(initialUrl) }
    var pairId by remember { mutableStateOf("") }
    var status by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var lang by remember { mutableStateOf(LocaleManager.current(appContext)) }

    val scanLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
        val raw = result.contents
        if (raw != null) {
            val id = ApiClient.pairIdFrom(raw)
            if (id != null) {
                pairId = id
                status = appContext.getString(R.string.scan_identified)
            } else {
                status = appContext.getString(R.string.scan_unrecognized, raw)
            }
        }
    }

    // mDNS 自动发现（仅启动一次；默认占位地址未被用户改动时才覆盖；离开页面即停止发现）
    DisposableEffect(Unit) {
        val discovery = NsdDiscovery(appContext)
        try {
            discovery.start(
                onFound = { ep ->
                    discovery.stop()
                    if (url == initialUrl) {
                        url = "http://${ep.host}:${ep.port}"
                        status = appContext.getString(R.string.discovered, url)
                    }
                },
                onError = { msg -> status = appContext.getString(R.string.discover_failed, msg) },
            )
        } catch (e: Exception) {
            status = appContext.getString(R.string.discover_failed, e.message ?: "?")
        }
        onDispose { discovery.stop() }
    }

    Column(
        Modifier.fillMaxSize().padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineSmall)
            TextButton(onClick = {
                lang = LocaleManager.next(lang)
                LocaleManager.set(appContext, lang)
                (activityContext as? android.app.Activity)?.recreate()
            }) {
                Text(when (lang) {
                    LocaleManager.ZH -> "中文 / English"
                    LocaleManager.EN -> "English / 中文"
                    else -> "Auto / 中文"
                })
            }
        }
        OutlinedTextField(
            value = url,
            onValueChange = { url = it },
            label = { Text(stringResource(R.string.server_address)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        OutlinedTextField(
            value = pairId,
            onValueChange = { pairId = it },
            label = { Text(stringResource(R.string.pair_code_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Button(onClick = {
                val opts = ScanOptions()
                    .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                    .setPrompt(appContext.getString(R.string.scan_prompt))
                    .setBeepEnabled(false)
                    .setOrientationLocked(true)
                scanLauncher.launch(opts)
            }, enabled = !busy) { Text(stringResource(R.string.scan)) }
            Button(onClick = {
                val pid = pairId.trim()
                val u = url.trim().trimEnd('/')
                if (pid.isBlank() || u.isBlank()) {
                    status = appContext.getString(R.string.fill_required)
                    return@Button
                }
                busy = true
                status = appContext.getString(R.string.binding)
                scope.launch {
                    try {
                        val client = ApiClient(u)
                        client.health()
                        val t = client.bindPair(pid, "mobile-" + android.os.Build.MODEL)
                        onBound(u, t)
                    } catch (e: Exception) {
                        status = appContext.getString(R.string.bind_failed, e.message ?: "?")
                    } finally {
                        busy = false
                    }
                }
            }, enabled = !busy) { Text(stringResource(R.string.bind)) }
        }
        if (status.isNotBlank()) {
            Text(status, color = MaterialTheme.colorScheme.error)
        }
        Text(stringResource(R.string.pair_tip), style = MaterialTheme.typography.bodySmall)
    }
}

/** 媒体库列表页：点击条目进入播放 */
@Composable
fun LibraryScreen(baseUrl: String, token: String, onOpenItem: (MediaItem) -> Unit, onLogout: () -> Unit) {
    var items by remember { mutableStateOf<List<MediaItem>>(emptyList()) }
    var total by remember { mutableStateOf(0) }
    var status by remember { mutableStateOf("") }

    val ctx = LocalContext.current
    LaunchedEffect(baseUrl, token) {
        status = ctx.getString(R.string.fetching)
        try {
            val (t, list) = ApiClient(baseUrl, token).media(1, 50)
            items = list
            total = t.toInt()
            status = ctx.getString(R.string.library_count, total)
        } catch (e: Exception) {
            status = ctx.getString(R.string.load_failed, e.message ?: "?")
        }
    }

    Column(Modifier.fillMaxSize().padding(16.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // weight 收缩：窄屏上长状态文本（如错误信息）不把「退出登录」挤出屏外（320dp 模拟器实测发现）
            Text(status, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            TextButton(onClick = onLogout) { Text(stringResource(R.string.logout)) }
        }
        LazyColumn(Modifier.fillMaxSize()) {
            items(items) { m ->
                Column(
                    Modifier.fillMaxWidth().clickable { onOpenItem(m) }.padding(vertical = 8.dp),
                ) {
                    Text(m.title(), style = MaterialTheme.typography.bodyLarge)
                    m.fileSize?.let { sz ->
                        Text("${sz / 1024} KB", style = MaterialTheme.typography.bodySmall)
                    }
                }
                HorizontalDivider()
            }
        }
    }
}

/** 轨道选项（音轨 / 字幕共用） */
private data class TrackOption(
    val label: String,
    val group: Tracks.Group,
    val trackIndex: Int,
    val selected: Boolean,
)

private fun mmss(seconds: Int): String = "%d:%02d".format(seconds / 60, seconds % 60)

/**
 * 播放页：直链优先 → 失败回落服务端 Range 代理（仅一次）→ 指数退避重试（1s/2s/4s，最多 3 次）。
 * 控制条：返回、播放/暂停、进度 seek、时间、音轨与字幕选择（对标主流播放器最小集）。
 */
@Composable
fun PlayerScreen(server: String, token: String, item: MediaItem, onBack: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf(context.getString(R.string.fetching)) }
    var localPlayer by remember { mutableStateOf<ExoPlayer?>(null) }
    var playing by remember { mutableStateOf(true) }
    var position by remember { mutableStateOf(0) }
    var duration by remember { mutableStateOf(0) }
    var audioDialog by remember { mutableStateOf(false) }
    var subDialog by remember { mutableStateOf(false) }
    var audioTracks by remember { mutableStateOf<List<TrackOption>>(emptyList()) }
    var subTracks by remember { mutableStateOf<List<TrackOption>>(emptyList()) }

    fun reloadTracks() {
        val p = localPlayer ?: return
        audioTracks = collectTracks(p, C.TRACK_TYPE_AUDIO, context.getString(R.string.audio_track))
        subTracks = collectTracks(p, C.TRACK_TYPE_TEXT, context.getString(R.string.subtitle))
    }

    DisposableEffect(item.id) {
        onDispose {
            val p = localPlayer
            if (p != null) {
                val pos = p.currentPosition / 1000
                val dur = if (p.duration > 0) p.duration / 1000 else null
                p.release()
                kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO).launch {
                    runCatching { ApiClient(server, token).recordPlayback(item.id, pos, dur) }
                }
            }
            localPlayer = null
        }
    }

    LaunchedEffect(item.id) {
        val api = ApiClient(server, token)
        val play = runCatching { api.play(item.id) }
            .getOrElse { status = context.getString(R.string.play_failed, it.message ?: "?"); return@LaunchedEffect }
        val trackSelector = DefaultTrackSelector(context)
        val exo = ExoPlayer.Builder(context).setTrackSelector(trackSelector).build()
        localPlayer = exo
        var fellBack = false
        var retries = 0
        fun startWith(url: String) {
            exo.setMediaItem(ExoMediaItem.fromUri(url))
            exo.prepare()
            exo.play()
        }
        exo.addListener(object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                if (!fellBack && play.proxyUrl.isNotBlank()) {
                    fellBack = true
                    retries = 0
                    status = context.getString(R.string.fallback)
                    startWith(api.proxyUrlOf(play.proxyUrl))
                    return
                }
                if (retries < 3) {
                    retries++
                    val backoff = minOf(1000L * (1 shl (retries - 1)), 8000L)
                    status = context.getString(R.string.retrying, retries, backoff)
                    scope.launch {
                        delay(backoff)
                        startWith(if (fellBack) api.proxyUrlOf(play.proxyUrl) else play.url)
                    }
                } else {
                    status = context.getString(R.string.play_failed, error.message ?: "?")
                }
            }

            override fun onPlaybackStateChanged(state: Int) {
                when (state) {
                    Player.STATE_BUFFERING -> status = context.getString(R.string.buffering)
                    Player.STATE_READY -> status = context.getString(R.string.playing, item.title())
                    Player.STATE_ENDED -> status = context.getString(R.string.ended)
                    else -> {}
                }
            }

            override fun onTracksChanged(tracks: Tracks) {
                reloadTracks()
            }
        })
        startWith(play.url)
        playing = true
    }

    // 进度 ticker（仅在播放页存活期间运行）
    LaunchedEffect(item.id) {
        while (true) {
            val p = localPlayer
            if (p != null) {
                position = (p.currentPosition / 1000).toInt()
                duration = (if (p.duration > 0) p.duration / 1000 else 0).toInt()
                playing = p.isPlaying
            }
            delay(500)
        }
    }

    if (audioDialog) {
        TrackPickerDialog(
            title = stringResource(R.string.audio_track),
            options = audioTracks,
            onPick = { opt -> localPlayer?.let { p -> opt?.let { o -> selectTrack(p, C.TRACK_TYPE_AUDIO, o) } } },
            onDismiss = { audioDialog = false },
        )
    }
    if (subDialog) {
        TrackPickerDialog(
            title = stringResource(R.string.subtitle),
            options = subTracks,
            offLabel = stringResource(R.string.off),
            onPick = { opt ->
                val p = localPlayer
                if (opt == null) {
                    (p?.trackSelector as? DefaultTrackSelector)?.let { ts ->
                        ts.parameters = ts.buildUponParameters().clearOverridesOfType(C.TRACK_TYPE_TEXT).build()
                    }
                } else {
                    selectTrack(p!!, C.TRACK_TYPE_TEXT, opt)
                }
            },
            onDismiss = { subDialog = false },
        )
    }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = onBack) { Text(stringResource(R.string.play_back)) }
            Text(item.title(), style = MaterialTheme.typography.titleMedium)
        }
        AndroidView(
            factory = { ctx -> PlayerView(ctx) },
            // 必须挂 player：只建 PlayerView 不 setPlayer，解码在跑但 surface 无画面（2026-11-18 实测黑屏）
            update = { view -> view.player = localPlayer },
            modifier = Modifier.fillMaxWidth().height(300.dp),
        )
        Text(status, modifier = Modifier.padding(12.dp))
        // 控制条：播放/暂停 + 进度 + 时间 + 音轨 + 字幕
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TextButton(onClick = {
                localPlayer?.let { p ->
                    p.playWhenReady = !p.playWhenReady
                    playing = p.playWhenReady
                }
            }) { Text(if (playing) stringResource(R.string.pause) else stringResource(R.string.play)) }
            Slider(
                value = position.toFloat().coerceAtMost(duration.toFloat().coerceAtLeast(1f)),
                valueRange = 1f..duration.toFloat().coerceAtLeast(2f),
                onValueChange = { v ->
                    position = v.toInt()
                    localPlayer?.seekTo(v.toLong() * 1000)
                },
                modifier = Modifier.weight(1f),
            )
            Text("${mmss(position)} / ${mmss(duration)}", style = MaterialTheme.typography.bodySmall)
            TextButton(onClick = { reloadTracks(); audioDialog = true }) {
                Text(stringResource(R.string.audio_track))
            }
            TextButton(onClick = { reloadTracks(); subDialog = true }) {
                Text(stringResource(R.string.subtitle))
            }
        }
    }
}

/** 收集当前播放器的音轨/字幕选项 */
@OptIn(UnstableApi::class)
private fun collectTracks(player: ExoPlayer, type: Int, defaultLabel: String): List<TrackOption> {
    val out = mutableListOf<TrackOption>()
    try {
        val overridden = (player.trackSelector as? DefaultTrackSelector)?.parameters?.overrides ?: emptyMap()
        for (group in player.currentTracks.groups) {
            if (group.type != type) continue
            val isOverridden = overridden.keys.any { it == group.mediaTrackGroup }
            for (i in 0 until group.length) {
                val format = group.getTrackFormat(i)
                val label = format.label ?: format.language ?: "$defaultLabel ${i + 1}"
                out += TrackOption(label, group, i, isOverridden)
            }
        }
    } catch (_: Exception) {
        // trackSelector 获取失败时退化为空列表（控制条按钮点了不弹轨）
    }
    return out
}

/** 选中指定音轨/字幕（ExoPlayer track override） */
@OptIn(UnstableApi::class)
private fun selectTrack(player: ExoPlayer, type: Int, opt: TrackOption) {
    try {
        val ts = player.trackSelector as? DefaultTrackSelector ?: return
        ts.parameters = ts.buildUponParameters()
            .setOverrideForType(TrackSelectionOverride(opt.group.mediaTrackGroup, opt.trackIndex))
            .build()
    } catch (_: Exception) {
    }
}

/** 轨道选择弹层（字幕多一项“关”） */
@Composable
private fun TrackPickerDialog(
    title: String,
    options: List<TrackOption>,
    onPick: (TrackOption?) -> Unit,
    onDismiss: () -> Unit,
    offLabel: String? = null,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        confirmButton = { TextButton(onClick = onDismiss) { Text("OK") } },
        text = {
            Column {
                if (offLabel != null) {
                    TextButton(onClick = { onPick(null) }, modifier = Modifier.fillMaxWidth()) {
                        Text(offLabel)
                    }
                }
                for (opt in options) {
                    TextButton(onClick = { onPick(opt) }, modifier = Modifier.fillMaxWidth()) {
                        Text(opt.label + if (opt.selected) " ✓" else "")
                    }
                }
            }
        },
    )
}
