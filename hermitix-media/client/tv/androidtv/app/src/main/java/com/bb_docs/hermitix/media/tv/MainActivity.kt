package com.bb_docs.hermitix.media.tv

import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.foundation.layout.width
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.MediaItem as ExoMediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.trackselection.DefaultTrackSelector
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Android TV 客户端：
 * mDNS 发现 → 扫码配对（TV 显示配对码，手机 / Web 端绑定）→ 媒体列表 → ExoPlayer 播放。
 *
 * 状态机：Discover → Pairing → Library → Player（Back 键与播放页返回按钮均可回退，退出播放时上报续播）。
 * 国际化：中文（默认）/ English / 跟随系统，发现页顶部按钮切换（LocaleManager）。
 * 播放控制：播放/暂停、进度 seek、时间、音轨与字幕选择（对标主流播放器最小集）。
 */
class MainActivity : ComponentActivity() {

    override fun attachBaseContext(newBase: Context?) {
        super.attachBaseContext(newBase?.let { LocaleManager.apply(it) })
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { HermitTvApp() }
    }
}

private sealed interface Screen {
    data object Discover : Screen
    data class Pairing(val pairId: String, val qrContent: String) : Screen
    data object Library : Screen
    data class Player(val item: MediaItem) : Screen
}

private data class LibraryData(
    val categories: List<Category> = emptyList(),
    val selectedCategory: String? = null,
    val items: List<MediaItem> = emptyList(),
    val total: Long = 0,
)

@Composable
private fun HermitTvApp() {
    MaterialTheme {
        val scope = rememberCoroutineScope()
        val appContext = LocalContext.current.applicationContext
        var screen by remember { mutableStateOf<Screen>(Screen.Discover) }
        var server by remember { mutableStateOf("") }
        var token by remember { mutableStateOf("") }
        var status by remember { mutableStateOf(appContext.getString(R.string.discovering)) }
        var library by remember { mutableStateOf(LibraryData()) }
        val player = remember { mutableStateOf<ExoPlayer?>(null) }
        val playingItem = remember { mutableStateOf<MediaItem?>(null) }
        var lang by remember { mutableStateOf(LocaleManager.current(appContext)) }

        fun connect(base: String) {
            server = base
            status = appContext.getString(R.string.connecting, base)
            scope.launch {
                val api = ApiClient(base)
                runCatching { api.health() }
                    .onFailure { status = "服务不可用：${it.message}"; return@launch }
                runCatching { api.createPair() }
                    .onSuccess { (pairId, qr) -> screen = Screen.Pairing(pairId, qr) }
                    .onFailure { status = "配对失败：${it.message}" }
            }
        }

        // 播放页返回（按钮与 Back 键同路）：上报续播 → 释放 → 回列表
        fun leavePlayer() {
            val p = player.value
            val item = playingItem.value
            if (p != null && item != null) {
                val position = p.currentPosition / 1000
                val duration = if (p.duration > 0) p.duration / 1000 else null
                p.release()
                player.value = null
                scope.launch {
                    runCatching {
                        ApiClient(server, token).recordPlayback(item.id, position, duration)
                    }
                }
            }
            screen = Screen.Library
        }

        // mDNS 发现（仅启动一次；手动输入作为兜底）
        LaunchedEffect(Unit) {
            val discovery = NsdDiscovery(appContext)
            try {
                discovery.start(
                    onFound = { ep ->
                        discovery.stop()
                        connect("http://${ep.host}:${ep.port}")
                    },
                    onError = { msg -> status = appContext.getString(R.string.discover_failed, msg) },
                )
            } catch (e: Exception) {
                status = appContext.getString(R.string.discover_unavailable, e.message ?: "?")
            }
        }

        BackHandler(enabled = screen !is Screen.Discover) {
            when (val s = screen) {
                is Screen.Player -> leavePlayer()
                is Screen.Library -> screen = Screen.Discover
                is Screen.Pairing -> screen = Screen.Discover
                is Screen.Discover -> Unit
            }
        }

        when (val s = screen) {
            is Screen.Discover -> DiscoverScreen(
                status = status,
                initialServer = server,
                langLabel = lang,
                onToggleLang = {
                    lang = LocaleManager.next(lang)
                    LocaleManager.set(appContext, lang)
                    // 切换语言：整窗重建以套新 locale（settings/lang 设置页在发现页顶部）
                    (appContext as? android.app.Activity)?.recreate()
                },
                onConnect = ::connect,
            )

            is Screen.Pairing -> PairingScreen(
                pairId = s.pairId,
                qrContent = s.qrContent,
                server = server,
                onBound = { t ->
                    token = t
                    status = appContext.getString(R.string.login_ok)
                    screen = Screen.Library
                },
                onExpired = {
                    status = appContext.getString(R.string.pair_expired)
                    screen = Screen.Discover
                },
            )

            is Screen.Library -> LibraryScreen(
                server = server,
                token = token,
                library = library,
                onLibrary = { library = it },
                onLogout = { screen = Screen.Discover },
                onPlay = { item ->
                    playingItem.value = item
                    screen = Screen.Player(item)
                },
            )

            is Screen.Player -> PlayerScreen(
                server = server,
                token = token,
                item = s.item,
                onPlayerReady = { p ->
                    player.value = p
                    playingItem.value = s.item
                },
                onBack = { leavePlayer() },
            )
        }
    }
}

/** 发现 / 连接页（顶部含语言切换） */
@Composable
private fun DiscoverScreen(
    status: String,
    initialServer: String,
    langLabel: String,
    onToggleLang: () -> Unit,
    onConnect: (String) -> Unit,
) {
    var manual by remember { mutableStateOf(if (initialServer.isNotBlank()) initialServer else "") }
    Column(
        Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium)
            TextButton(onClick = onToggleLang) {
                Text(
                    when (langLabel) {
                        LocaleManager.ZH -> "中文 / English"
                        LocaleManager.EN -> "English / 中文"
                        else -> "Auto / 中文"
                    }
                )
            }
        }
        Text(status)
        CircularProgressIndicator()
        OutlinedTextField(
            value = manual,
            onValueChange = { manual = it },
            label = { Text(stringResource(R.string.server_address_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Button(onClick = { if (manual.isNotBlank()) onConnect(manual.trim()) }) {
            Text(stringResource(R.string.connect))
        }
    }
}

/** 配对页：展示配对码，等待手机 / Web 绑定 */
@Composable
private fun PairingScreen(
    pairId: String,
    qrContent: String,
    server: String,
    onBound: (String) -> Unit,
    onExpired: () -> Unit,
) {
    val context = LocalContext.current
    var hint by remember { mutableStateOf(context.getString(R.string.pairing_hint)) }

    LaunchedEffect(pairId) {
        val api = ApiClient(server)
        while (true) {
            delay(1500)
            val (state, token) = runCatching { api.pollPair(pairId) }
                .getOrElse { "error" to null }
            if (state == "bound" && !token.isNullOrBlank()) {
                onBound(token)
                return@LaunchedEffect
            }
            if (state == "expired") {
                onExpired()
                return@LaunchedEffect
            }
        }
    }

    Column(
        Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium)
        Text(hint)
        Text(pairId, style = MaterialTheme.typography.headlineSmall)
        Text(qrContent, style = MaterialTheme.typography.bodySmall)
    }
}

/** 媒体库页：分类筛选 + 条目列表 */
@Composable
private fun LibraryScreen(
    server: String,
    token: String,
    library: LibraryData,
    onLibrary: (LibraryData) -> Unit,
    onLogout: () -> Unit,
    onPlay: (MediaItem) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }

    fun reload(categoryId: String?) {
        if (busy) return
        busy = true
        scope.launch {
            val api = ApiClient(server, token)
            runCatching {
                val cats = api.categories()
                val (total, items) = api.media(1, 50, categoryId)
                onLibrary(
                    LibraryData(
                        categories = cats,
                        selectedCategory = categoryId,
                        items = items,
                        total = total,
                    )
                )
            }
            busy = false
        }
    }

    LaunchedEffect(Unit) { reload(null) }

    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(
                "${stringResource(R.string.library_title)}（${library.total}）",
                style = MaterialTheme.typography.titleMedium,
            )
            TextButton(onClick = onLogout) { Text(stringResource(R.string.logout)) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.horizontalScroll(rememberScrollState())) {
            Button(onClick = { reload(null) }) { Text(stringResource(R.string.category_all)) }
            for (c in library.categories) {
                Button(onClick = { reload(c.id) }) { Text(c.name) }
            }
        }
        Button(onClick = { reload(library.selectedCategory) }) {
            Text(stringResource(R.string.refresh))
        }
        if (library.items.isEmpty()) {
            Text(stringResource(R.string.empty_category), style = MaterialTheme.typography.bodyLarge)
        } else {
            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(library.items, key = { it.id }) { item ->
                    Button(onClick = { onPlay(item) }, modifier = Modifier.fillMaxWidth()) {
                        val size = item.fileSize?.let { " · ${it / 1048576}MB" } ?: ""
                        Text("${item.title()}$size")
                    }
                }
            }
        }
        Text(stringResource(R.string.play_tip), style = MaterialTheme.typography.bodySmall)
    }
}

/** 轨道选项（音轨 / 字幕共用的数据结构） */
private data class TrackOption(
    val label: String,
    val group: Tracks.Group,
    val trackIndex: Int,
    val selected: Boolean,
)

private fun mmss(seconds: Int): String = "%d:%02d".format(seconds / 60, seconds % 60)

@Composable
private fun PlayerScreen(
    server: String,
    token: String,
    item: MediaItem,
    onPlayerReady: (ExoPlayer) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf(context.getString(R.string.player_fetching)) }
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
        audioTracks = collectTracks(p, C.TRACK_TYPE_AUDIO)
        subTracks = collectTracks(p, C.TRACK_TYPE_TEXT)
    }

    DisposableEffect(item.id) {
        onDispose {
            val p = localPlayer
            if (p != null) {
                val pos = p.currentPosition / 1000
                val dur = if (p.duration > 0) p.duration / 1000 else null
                p.release()
                kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO).launch {
                    runCatching {
                        ApiClient(server, token).recordPlayback(item.id, pos, dur)
                    }
                }
            }
            localPlayer = null
        }
    }

    LaunchedEffect(item.id) {
        val api = ApiClient(server, token)
        val play = runCatching { api.play(item.id) }
            .getOrElse { status = context.getString(R.string.player_failed, it.message ?: "?"); return@LaunchedEffect }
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
                    status = context.getString(R.string.player_fallback)
                    startWith(api.proxyUrlOf(play.proxyUrl))
                    return
                }
                if (retries < 3) {
                    retries++
                    val backoff = minOf(1000L * (1 shl (retries - 1)), 8000L)
                    status = context.getString(R.string.player_retrying, retries, backoff)
                    scope.launch {
                        delay(backoff)
                        startWith(if (fellBack) api.proxyUrlOf(play.proxyUrl) else play.url)
                    }
                } else {
                    status = context.getString(R.string.player_failed, error.message ?: "?")
                }
            }

            override fun onPlaybackStateChanged(state: Int) {
                when (state) {
                    Player.STATE_BUFFERING -> status = context.getString(R.string.player_buffering)
                    Player.STATE_READY -> status = context.getString(R.string.player_playing, item.title())
                    Player.STATE_ENDED -> status = context.getString(R.string.player_ended)
                    else -> {}
                }
            }

            override fun onTracksChanged(tracks: Tracks) {
                reloadTracks()
            }
        })
        startWith(play.url)
        playing = true
        onPlayerReady(exo)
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
            title = stringResource(R.string.player_audio),
            options = audioTracks,
            onPick = { opt -> localPlayer?.let { p -> opt?.let { o -> selectTrack(p, C.TRACK_TYPE_AUDIO, o) } } },
            onDismiss = { audioDialog = false },
        )
    }
    if (subDialog) {
        TrackPickerDialog(
            title = stringResource(R.string.player_subtitle),
            options = subTracks,
            offLabel = stringResource(R.string.player_off),
            onPick = { opt ->
                val p = localPlayer
                if (opt == null) {
                    p?.trackSelector?.let { ts ->
                        (p.trackSelector as? DefaultTrackSelector)?.let { ts ->
                            ts.parameters = ts.buildUponParameters().clearOverridesOfType(C.TRACK_TYPE_TEXT).build()
                        }
                    }
                } else {
                    selectTrack(p!!, C.TRACK_TYPE_TEXT, opt)
                }
            },
            onDismiss = { subDialog = false },
        )
    }

    Column(Modifier.fillMaxSize()) {
        // 顶栏：返回 + 标题（修复“播放界面无法退出”）
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = onBack) { Text(stringResource(R.string.player_back)) }
            Text(item.title(), style = MaterialTheme.typography.titleMedium)
        }
        AndroidView(
            factory = { ctx -> PlayerView(ctx) },
            // 必须挂 player：只建 PlayerView 不 setPlayer，解码在跑但 surface 无画面（2026-11-18 实测黑屏）
            update = { view -> view.player = localPlayer },
            modifier = Modifier.fillMaxWidth().height(300.dp),
        )
        Text(status, modifier = Modifier.padding(12.dp))
        // 控制条：播放/暂停 + 进度 + 时间 + 音轨 + 字幕（对标主流播放器最小集）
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
            }) { Text(if (playing) stringResource(R.string.player_pause) else stringResource(R.string.player_play)) }
            Slider(
                value = position.toFloat().coerceAtMost(duration.toFloat().coerceAtLeast(1f)),
                valueRange = 1f..duration.toFloat().coerceAtLeast(2f),
                onValueChange = { v ->
                    position = v.toInt()
                    localPlayer?.seekTo(v.toLong() * 1000)
                },
                modifier = Modifier.width(220.dp),
            )
            Text("${mmss(position)} / ${mmss(duration)}", style = MaterialTheme.typography.bodySmall)
            TextButton(onClick = { reloadTracks(); audioDialog = true }) {
                Text(stringResource(R.string.player_audio))
            }
            TextButton(onClick = { reloadTracks(); subDialog = true }) {
                Text(stringResource(R.string.player_subtitle))
            }
        }
    }
}

/** 收集当前播放器的音轨/字幕选项 */
@OptIn(UnstableApi::class)
private fun collectTracks(player: ExoPlayer, type: Int): List<TrackOption> {
    val out = mutableListOf<TrackOption>()
    try {
        val overridden = (player.trackSelector as? DefaultTrackSelector)?.parameters?.overrides ?: emptyMap()
        for (group in player.currentTracks.groups) {
            if (group.type != type) continue
            val isOverridden = overridden.keys.any { it == group.mediaTrackGroup }
            for (i in 0 until group.length) {
                val format = group.getTrackFormat(i)
                val label = format.label ?: format.language ?: "轨道 ${i + 1}"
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
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("OK") }
        },
        text = {
            Column {
                if (offLabel != null) {
                    TextButton(onClick = { onPick(null) }, modifier = Modifier.fillMaxWidth()) {
                        Text(offLabel)
                    }
                }
                for (opt in options) {
                    TextButton(
                        onClick = { onPick(opt) },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(opt.label + if (opt.selected) " ✓" else "")
                    }
                }
            }
        },
    )
}
