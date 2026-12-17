package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * 转码执行器（FP-M06）：ffmpeg 进程池 + 任务持久化 + 产物回传 S3。
 * <ul>
 *   <li>提交即持久化（pending），虚拟线程异步执行，任务状态可查；</li>
 *   <li>输入用 S3 预签名直链（ffmpeg 直读），输出落临时目录后整目录回传 transcode/{itemId}/{profile}/；</li>
 *   <li>hls 类型产出 master.m3u8（分片参数由 profile.containerArgs 提供），其余类型单文件。</li>
 * </ul>
 */
public final class MediaTranscodeService implements AutoCloseable {

    private static final Logger LOG = LoggerFactory.getLogger(MediaTranscodeService.class);

    private final DataAccess data;
    private final MediaPluginConfig cfg;
    private final MediaStorage storage;
    private final TranscodeProfileService profiles;
    private final ExecutorService workers;
    private final Path workdir;
    private volatile Thread autoScanThread;
    private volatile boolean autoStopped;
    /** Q-P24: running ffmpeg processes by task id (cancelled tasks are killed so they stop producing output). */
    private final java.util.concurrent.ConcurrentHashMap<String, Process> running = new java.util.concurrent.ConcurrentHashMap<>();
    public MediaTranscodeService(DataAccess data, MediaPluginConfig cfg, MediaStorage storage,
            TranscodeProfileService profiles) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
        this.profiles = profiles;
        // 第226轮修正：僵死根因是 MediaTranscodeService.run() 里用 TranscodeMapper 查媒体条目
        // （类型混用 -> findById(itemId) 恒 null -> 误判"条目已删除" -> 跳过上传与状态更新），
        // 与线程模型无关 -> 恢复虚拟线程池（每任务一虚拟线程，claim 原子认领保证并发安全）。
        this.workers = Executors.newVirtualThreadPerTaskExecutor();
        this.workdir = Path.of(cfg.transcodeWorkdir());
    }

    /**
     * SE-9 自动转码定时任务：守护线程周期扫描最近入库的视频媒体，
     * 对尚无该档位任务且无进行中任务的条目自动提交转码（每轮最多补 5 个，避免挤占手动任务）。
     */
    public void startAutoScan() {
        if (!cfg.transcodeAutoEnabled()) {
            LOG.info("SE-9 自动转码未启用（transcode.auto-enabled=false）");
            return;
        }
        String profileName = cfg.transcodeAutoProfile();
        if (profiles.resolve(profileName) == null) {
            LOG.warn("SE-9 自动转码 profile 不存在，跳过启动: {}", profileName);
            return;
        }
        long interval = Math.max(60L, cfg.transcodeAutoIntervalSeconds());
        autoStopped = false;
        autoScanThread = Thread.ofVirtual().name("media-auto-transcode").start(() -> {
            LOG.info("SE-9 自动转码定时任务已启动 profile={} interval={}s", profileName, interval);
            while (!autoStopped) {
                try {
                    Thread.sleep(interval * 1000L);
                } catch (InterruptedException e) {
                    break;
                }
                try {
                    autoScanOnce(profileName);
                } catch (Exception e) {
                    LOG.warn("SE-9 自动扫描异常（下轮重试）: {}", e.toString());
                }
            }
            LOG.info("SE-9 自动转码定时任务已停止");
        });
    }

    /** 单轮扫描：最近 50 条视频中挑无同档位任务且无进行中任务的，自动提交（≤5/轮）。 */
    private void autoScanOnce(String profileName) {
        var mapper = data.mapper(MediaItemMapper.class);
        var tMapper = data.mapper(TranscodeMapper.class);
        if (tMapper.countActive() >= cfg.transcodeWorkers()) {
            return; // 执行器忙，本轮不补
        }
        int submitted = 0;
        for (MediaItem item : mapper.listRecent(50, 0)) {
            if (submitted >= 5 || tMapper.countActive() >= cfg.transcodeWorkers()) {
                break;
            }
            if (!isVideoKey(item.getObjectKey())) {
                continue;
            }
            boolean exists = tMapper.findByItem(item.getId()).stream()
                    .anyMatch(t -> profileName.equals(t.getProfile()));
            if (exists) {
                continue;
            }
            submit(item.getUserId(), item.getId(), profileName);
            LOG.info("SE-9 自动转码已提交 item={} profile={}", item.getId(), profileName);
            submitted++;
        }
        if (submitted > 0) {
            LOG.info("SE-9 本轮自动提交 {} 个转码任务", submitted);
        }
    }

    private static boolean isVideoKey(String key) {
        if (key == null) {
            return false;
        }
        String k = key.toLowerCase(java.util.Locale.ROOT);
        return k.endsWith(".mp4") || k.endsWith(".mkv") || k.endsWith(".avi")
                || k.endsWith(".mov") || k.endsWith(".webm") || k.endsWith(".flv")
                || k.endsWith(".wmv") || k.endsWith(".m4v") || k.endsWith(".ts");
    }

    /** SE-9 打磨：删媒体级联取消 pending/running 转码任务（返回取消数） */
    public int cancelForItem(String itemId) {
        int n = data.mapper(TranscodeMapper.class).cancelByItem(itemId);
        if (n > 0) {
            LOG.info("已取消条目的转码任务 item={} count={}", itemId, n);
        }
        return n;
    }

    /**
     * Q-P24: cancel a transcode task by id (explicit user cancel).
     *
     * <ul>
     *   <li>Only pending/running tasks move to cancelled (atomic SQL); terminal tasks return false
     *       and the endpoint answers idempotently with the current status;</li>
     *   <li>The ffmpeg process is killed, otherwise it would keep producing and overwrite the state with done;</li>
     *   <li>The task work directory is removed so no half-finished output stays behind.</li>
     * </ul>
     *
     * @return true when this call cancelled the task; false when it was already terminal
     */
    public boolean cancel(String taskId) {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        int affected = mapper.cancelById(taskId);
        if (affected <= 0) {
            return false;
        }
        Process process = running.remove(taskId);
        if (process != null) {
            process.destroyForcibly();
            LOG.info("转码任务已取消 task={}", taskId);
        }
        try {
            deleteRecursively(workdir.resolve(taskId));
        } catch (Exception cleanupFailure) {
            LOG.warn("转码取消后工作目录清理失败 task={} err={}", taskId, cleanupFailure.toString());
        }
        return true;
    }

    /** Q-P24: recursive delete (cleans half-finished output; failures are logged only). */
    private static void deleteRecursively(Path dir) throws java.io.IOException {
        if (!Files.exists(dir)) {
            return;
        }
        try (var stream = Files.walk(dir)) {
            for (Path path : stream.sorted(java.util.Comparator.reverseOrder()).toList()) {
                Files.deleteIfExists(path);
            }
        }
    }

    /** 持久化任务并投递执行（由端点在 201 后调用）。 */
    public TranscodeTask submit(String userId, String itemId, String profileIdOrName) {
        return submit(userId, itemId, profileIdOrName, null);
    }

    /**
     * 路径A（声道切换·转码派生）：带音轨序号的提交。
     *
     * <p>audioTrackIndex 非 null 时派生「单音轨产物」：ffmpeg 显式 -map 0:v:0 -map 0:a:&lt;n&gt;，
     * 产物落独立前缀 transcode/{itemId}/{profile}@a{n}/（与普通转码同前缀会互相覆盖）。
     * 仅 hls 类型可用（play/stream 的转码代理只消费 .m3u8 产物；mp4/frames 派生暂无消费路径）。
     */
    public TranscodeTask submit(String userId, String itemId, String profileIdOrName, Integer audioTrackIndex) {
        TranscodeProfile profile = profiles.resolve(profileIdOrName);
        if (profile == null) {
            throw new IllegalStateException("转码 profile 不存在: " + profileIdOrName);
        }
        if (audioTrackIndex != null) {
            if (audioTrackIndex < 0) {
                throw new IllegalArgumentException("audio_track_index 须为 ≥0 的整数: " + audioTrackIndex);
            }
            if (!"hls".equalsIgnoreCase(profile.getType())) {
                throw new IllegalArgumentException("音轨派生仅支持 hls 类型 profile: " + profile.getName());
            }
        }
        TranscodeTask task = new TranscodeTask();
        task.setId(UUID.randomUUID().toString());
        task.setUserId(userId);
        task.setItemId(itemId);
        task.setProfile(profile.getName());
        task.setAudioTrackIndex(audioTrackIndex);
        task.setStatus(TranscodeTask.PENDING);
        data.mapper(TranscodeMapper.class).insert(task);
        workers.submit(() -> run(task.getId()));
        return task;
    }

    private void run(String taskId) {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        mapper.claim(taskId);
        TranscodeTask task = mapper.findById(taskId);
        if (task == null) {
            return;
        }
        Path outDir = workdir.resolve(taskId);
        try {
            Files.createDirectories(outDir);
            MediaItem item = data.mapper(MediaItemMapper.class).findById(task.getItemId());
            if (item == null) {
                throw new IllegalStateException("媒体条目不存在: " + task.getItemId());
            }
            TranscodeProfile profile = profiles.resolve(task.getProfile());
            List<String> cmd = buildFfmpegCommand(storage.presignGetInternal(item.getObjectKey(), cfg.s3PresignTtl()), profile, outDir, task.getAudioTrackIndex());
            LOG.info("转码开始 task={} profile={} cmd={}", taskId, profile.getName(), String.join(" ", cmd));
            Process process = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            // Q-P24: register the process handle so cancellation can kill it.
            running.put(taskId, process);
            try (BufferedReader reader = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = reader.readLine()) != null) {
                    LOG.debug("ffmpeg[{}] {}", taskId, line);
                }
            }
            int code = process.waitFor();
            if (code != 0) {
                throw new IllegalStateException("ffmpeg 退出码 " + code);
            }
            // Racing guard: skip upload when the media item was deleted while ffmpeg ran.
            // MUST use MediaItemMapper: `mapper` is the TranscodeMapper (queries transcode_task),
            // so TranscodeMapper.findById(itemId) always returned null -> every task was
            // misjudged as "item deleted" -> upload + updateResult were skipped -> stuck at running/5%.
            if (data.mapper(MediaItemMapper.class).findById(task.getItemId()) == null) {
                LOG.info("item deleted, transcode output skipped task={}", taskId);
                mapper.updateResult(cancelledTask(task, "媒体已删除，转码产物未上传"));
                return;
            }
            String outputPrefix = transcodeStoragePrefix(task.getItemId(), profile.getName(), task.getAudioTrackIndex());
            for (Path file : listFiles(outDir)) {
                storage.upload(outputPrefix + file.getFileName(), file, Files.size(file));
            }
            task.setStatus(TranscodeTask.DONE);
            task.setProgress(100);
            task.setOutputKey(outputPrefix + outputName(profile));
            mapper.updateResult(task);
            LOG.info("转码完成 task={} output={}", taskId, task.getOutputKey());
        } catch (Exception failure) {
            // Q-P24: a cancelled task keeps its cancelled status (killing ffmpeg raises an exception here).
            TranscodeTask current = mapper.findById(taskId);
            if (current != null && TranscodeTask.CANCELLED.equals(current.getStatus())) {
                LOG.info("转码任务已取消（不覆盖状态）task={}", taskId);
                return;
            }
            task.setStatus(TranscodeTask.FAILED);
            task.setErrorMsg(String.valueOf(failure.getMessage()).substring(0, Math.min(500, String.valueOf(failure.getMessage()).length())));
            mapper.updateResult(task);
            LOG.warn("转码失败 task={} err={}", taskId, failure.toString());
        } finally {
            running.remove(taskId);
        }
    }

    /** 第226轮：条目在转码期间被删除时，任务必须落到终态（禁留在 running/5% 假装还在跑）。 */
    private static TranscodeTask cancelledTask(TranscodeTask task, String reason) {
        task.setStatus(TranscodeTask.FAILED);
        task.setErrorMsg(reason);
        task.setFinishedAt(java.time.LocalDateTime.now());
        return task;
    }

    /**
     * 组装 ffmpeg 命令（包内可见供单测）。audioTrackIndex 非 null 且 ≥0 时插入
     * {@code -map 0:v:0 -map 0:a:<n>}（置于 -i 之后、profile 参数之前）；null 时命令与既有形态逐字一致。
     */
    static List<String> buildFfmpegCommand(String inputUrl, TranscodeProfile profile, Path outDir, Integer audioTrackIndex) {
        List<String> cmd = new ArrayList<>();
        cmd.add("ffmpeg");
        cmd.add("-y");
        cmd.add("-i");
        cmd.add(inputUrl);
        if (audioTrackIndex != null && audioTrackIndex >= 0) {
            // 路径A 单音轨派生：显式映射「视频 + 所选音轨」。注意 ffmpeg 语义——一旦出现 -map，
            // 自动选流即失效，故视频必须显式 -map 0:v:0，否则产物只剩音轨。字幕流不映射（字幕另有通道）。
            cmd.add("-map");
            cmd.add("0:v:0");
            cmd.add("-map");
            cmd.add("0:a:" + audioTrackIndex);
        }
        cmd.addAll(split(profile.getArgs()));
        cmd.addAll(split(profile.getContainerArgs()));
        cmd.add(outDir.resolve(outputName(profile)).toString());
        return cmd;
    }

    private static String outputName(TranscodeProfile profile) {
        return "hls".equalsIgnoreCase(profile.getType()) ? "master.m3u8" : "output.mp4";
    }

    /**
     * 转码产物存储前缀（唯一事实源）：普通转码 transcode/{itemId}/{profile}/；
     * 音轨派生 transcode/{itemId}/{profile}@a{n}/（独立前缀防互相覆盖）。
     * stream/play 端点与转码 worker 必须同口径拼前缀，故放这里共享。
     */
    public static String transcodeStoragePrefix(String itemId, String profileName, Integer audioTrackIndex) {
        return "transcode/" + itemId + "/" + profileName
                + (audioTrackIndex != null ? "@a" + audioTrackIndex : "") + "/";
    }

    private static List<String> split(String raw) {
        List<String> out = new ArrayList<>();
        if (raw == null || raw.isBlank()) {
            return out;
        }
        for (String token : raw.trim().split("\s+")) {
            if (!token.isEmpty()) {
                out.add(token);
            }
        }
        return out;
    }

    private static List<Path> listFiles(Path dir) throws java.io.IOException {
        try (var stream = Files.walk(dir)) {
            return stream.filter(Files::isRegularFile).toList();
        }
    }

    @Override
    public void close() {
        autoStopped = true;
        if (autoScanThread != null) {
            autoScanThread.interrupt();
        }
        workers.shutdown();
        LOG.info("转码执行器已关闭");
    }
}
