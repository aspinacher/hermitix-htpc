package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.config.AppConfig;
import com.bb_docs.hermitix.media.db.MyBatisFactory;
import com.bb_docs.hermitix.media.db.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.db.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;

/**
 * 转码服务：FFmpeg 进程池 + 任务持久化 + 产物回传对象存储。
 *
 * <p>转码参数来自 {@link TranscodeProfileService}（数据库，客户端可配置），
 * 支持 profile 组（adaptive：多码率 HLS + master.m3u8，弱网自动降档）。
 * 详见 媒体文档/功能设计/转码参数.md。
 */
public final class TranscodeService implements AutoCloseable {

    private static final Logger log = LoggerFactory.getLogger(TranscodeService.class);

    private final AppConfig cfg;
    private final MyBatisFactory db;
    private final StorageService storage;
    private final TranscodeProfileService profiles;
    private final ExecutorService workers;
    private volatile boolean running = true;

    public TranscodeService(AppConfig cfg, MyBatisFactory db, StorageService storage,
                            TranscodeProfileService profiles) {
        this.cfg = cfg;
        this.db = db;
        this.storage = storage;
        this.profiles = profiles;
        this.workers = Executors.newFixedThreadPool(Math.max(1, cfg.transcodeWorkers()));
        startPollers();
    }

    private void startPollers() {
        for (int i = 0; i < Math.max(1, cfg.transcodeWorkers()); i++) {
            workers.submit(this::pollLoop);
        }
    }

    private void pollLoop() {
        while (running) {
            TranscodeTask task = null;
            try {
                // 原子认领：多 worker 并发时只有一个能抢占成功，
                // 否则两个 worker 会同时处理同一任务，后到者的目录清理会删掉先到者的输入文件
                String pendingId = db.query(s -> db.mapper(s, TranscodeMapper.class).firstPendingId());
                if (pendingId != null) {
                    Integer claimed = db.txReturning(s -> db.mapper(s, TranscodeMapper.class).claim(pendingId));
                    if (claimed != null && claimed == 1) {
                        task = db.query(s -> db.mapper(s, TranscodeMapper.class).findById(pendingId));
                    }
                }
                if (task != null) {
                    process(task);
                } else {
                    Thread.sleep(3000);
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            } catch (Exception e) {
                log.error("转码任务处理异常 id={} : {}", task == null ? "-" : task.getId(), e.toString());
                if (task != null) {
                    markFailed(task.getId(), e.getMessage());
                }
                sleep(3000);
            }
        }
    }

    /** 提交转码任务，返回任务 id。profile 接受 id 或 name（由 profile 注册表解析） */
    public String submit(String itemId, String profile) {
        String id = UUID.randomUUID().toString();
        TranscodeTask t = new TranscodeTask();
        t.setId(id);
        t.setItemId(itemId);
        t.setProfile(profile);
        t.setStatus(TranscodeTask.PENDING);
        t.setProgress(0);
        t.setCreatedAt(LocalDateTime.now());
        db.tx(s -> db.mapper(s, TranscodeMapper.class).insert(t));
        log.info("已提交转码 itemId={} profile={} task={}", itemId, profile, id);
        return id;
    }

    public TranscodeTask status(String id) {
        return db.query(s -> db.mapper(s, TranscodeMapper.class).findById(id));
    }

    public List<TranscodeTask> byItem(String itemId) {
        return db.query(s -> db.mapper(s, TranscodeMapper.class).findByItem(itemId));
    }

    private void process(TranscodeTask task) {
        MediaItem item = db.query(s -> db.mapper(s, MediaItemMapper.class).findById(task.getItemId()));
        if (item == null) {
            markFailed(task.getId(), "媒体条目不存在: " + task.getItemId());
            return;
        }
        setProgress(task.getId(), TranscodeTask.RUNNING, 5);

        // profile 从注册表解析（客户端可配置）；未提交过的新 profile 在此首次校验
        TranscodeProfile profile = profiles.resolve(task.getProfile());
        if (profile == null) {
            markFailed(task.getId(), "未知转码 profile: " + task.getProfile()
                    + "（可用: " + String.join(", ", profiles.list().stream()
                    .map(TranscodeProfile::getName).toList()) + "）");
            return;
        }

        Path workdir = Path.of(cfg.transcodeWorkdir(), task.getId());
        Path input = workdir.resolve("input.mp4");
        try {
            Files.createDirectories(workdir);
            // 1. 从对象存储拉取原始文件
            try (var in = storage.openRange(item.getObjectKey(), null)) {
                Files.copy(in, input);
            }
            setProgress(task.getId(), TranscodeTask.RUNNING, 20);

            // 2. 执行 FFmpeg：单 profile 一条命令；profile 组逐档执行后写 master.m3u8
            if (!profile.variantNames().isEmpty()) {
                List<String> variants = profile.variantNames();
                log.info("执行转码命令组 {} 共 {} 档", profile.getName(), variants.size());
                for (int i = 0; i < variants.size(); i++) {
                    TranscodeProfile sub = profiles.resolve(variants.get(i));
                    if (sub == null) {
                        markFailed(task.getId(), "profile 组引用了不存在的子 profile: " + variants.get(i));
                        return;
                    }
                    List<String> cmd = buildCommand(sub, input, workdir, variantPrefix(variants.get(i)));
                    log.info("执行转码命令({}/{}): {}", i + 1, variants.size(), String.join(" ", cmd));
                    List<String> tail = new ArrayList<>();
                    int code = run(cmd, tail);
                    if (code != 0) {
                        markFailed(task.getId(), "ffmpeg[" + sub.getName() + "] 退出码 " + code
                                + ": " + String.join(" | ", tail));
                        return;
                    }
                    setProgress(task.getId(), TranscodeTask.RUNNING,
                            30 + (int) (50.0 * (i + 1) / variants.size()));
                }
                writeMasterPlaylist(workdir, profile, variants);
            } else {
                List<String> cmd = buildCommand(profile, input, workdir, "");
                log.info("执行转码命令: {}", String.join(" ", cmd));
                List<String> tail = new ArrayList<>();
                int code = run(cmd, tail);
                if (code != 0) {
                    markFailed(task.getId(), "ffmpeg 退出码 " + code + ": " + String.join(" | ", tail));
                    return;
                }
                setProgress(task.getId(), TranscodeTask.RUNNING, 70);
            }

            // 3. 产物回传对象存储：transcode/{itemId}/{profile}/
            String prefix = "transcode/" + task.getItemId() + "/" + task.getProfile() + "/";
            String outputKey = uploadOutputs(workdir, input, prefix, profile);

            // 4. 完成
            final String finalOutputKey = outputKey;
            db.tx(s -> {
                TranscodeTask t = task;
                t.setStatus(TranscodeTask.DONE);
                t.setProgress(100);
                t.setOutputKey(finalOutputKey);
                t.setFinishedAt(LocalDateTime.now());
                db.mapper(s, TranscodeMapper.class).updateResult(t);
            });
            log.info("转码完成 task={} profile={} output={}", task.getId(), profile.getName(), outputKey);
        } catch (Exception e) {
            log.error("转码失败 task={} : {}", task.getId(), e.toString());
            markFailed(task.getId(), e.getMessage());
        } finally {
            deleteTreeQuietly(workdir);
        }
    }

    /** 子 profile 输出前缀：index_{name}.m3u8 / seg_{name}_%03d.ts */
    private static String variantPrefix(String name) {
        return name + "_";
    }

    /**
     * 上传工作目录产物，返回代表"播放入口"的 key：
     * HLS/master 取播放列表文件名，其余取排序后最后一个文件。
     */
    private String uploadOutputs(Path workdir, Path input, String prefix, TranscodeProfile profile)
            throws IOException {
        boolean playlistType = "hls".equalsIgnoreCase(profile.getType());
        String wanted = profile.getOutputPath() == null || profile.getOutputPath().isBlank()
                ? "index.m3u8"
                : Path.of(profile.getOutputPath()).getFileName().toString();
        String outputKey = null;
        try (Stream<Path> files = Files.list(workdir)) {
            List<Path> outputs = files
                    .filter(p -> !p.equals(input))
                    .sorted(Comparator.comparing(p -> p.getFileName().toString()))
                    .toList();
            for (Path p : outputs) {
                String key = prefix + p.getFileName();
                storage.upload(key, p);
                if (playlistType) {
                    if (p.getFileName().toString().equals(wanted)) {
                        outputKey = key;
                    }
                } else {
                    outputKey = key;
                }
            }
        }
        return outputKey;
    }

    /** master.m3u8：引用各档 index_{name}.m3u8，BANDWIDTH 取 profile 声明的码率 */
    private void writeMasterPlaylist(Path workdir, TranscodeProfile profile, List<String> variants)
            throws IOException {
        StringBuilder sb = new StringBuilder();
        sb.append("#EXTM3U\n");
        sb.append("#EXT-X-VERSION:3\n");
        for (String name : variants) {
            TranscodeProfile sub = profiles.resolve(name);
            String index = "index_" + name + ".m3u8";
            if (!Files.exists(workdir.resolve(index))) {
                throw new IOException("子档产物缺失: " + index);
            }
            int bandwidth = estimateBandwidth(sub);
            String resolution = estimateResolution(sub);
            sb.append("#EXT-X-STREAM-INF:BANDWIDTH=").append(bandwidth);
            if (resolution != null) {
                sb.append(",RESOLUTION=").append(resolution);
            }
            sb.append(",NAME=\"").append(name).append("\"\n");
            sb.append(index).append("\n");
        }
        Files.writeString(workdir.resolve(Path.of(profile.getOutputPath()).getFileName().toString()),
                sb.toString(), StandardCharsets.UTF_8);
    }

    /** 从 args 文本粗解析码率（-b:v 4M → 4000000），仅用于 master.m3u8 的 BANDWIDTH */
    private static int estimateBandwidth(TranscodeProfile profile) {
        String args = profile.getArgs();
        if (args == null) {
            return 1_000_000;
        }
        for (int i = 0; i < args.length(); i++) {
            int idx = args.indexOf("-b:v", i);
            if (idx < 0) break;
            int end = idx + 3;
            int sp = args.indexOf(' ', end);
            if (sp < 0) sp = args.length();
            String value = args.substring(end, sp).trim();
            try {
                if (value.endsWith("k") || value.endsWith("K")) {
                    return (int) (Double.parseDouble(value.substring(0, value.length() - 1)) * 1000);
                }
                if (value.endsWith("M") || value.endsWith("m")) {
                    return (int) (Double.parseDouble(value.substring(0, value.length() - 1)) * 1_000_000);
                }
                return Integer.parseInt(value);
            } catch (NumberFormatException ignored) {
                return 1_000_000;
            }
        }
        return 1_000_000;
    }

    private static String estimateResolution(TranscodeProfile profile) {
        String args = profile.getArgs();
        if (args == null) {
            return null;
        }
        int idx = args.indexOf("scale=-2:");
        if (idx < 0) {
            return null;
        }
        int end = idx + "scale=-2:".length();
        int sp = args.indexOf(' ', end);
        String value = (sp < 0 ? args.substring(end) : args.substring(end, sp)).trim();
        if (!value.matches("\\d+")) {
            return null;
        }
        return "?x" + value;
    }

    /**
     * 组装 ffmpeg 命令：ffmpeg -y -i <input> <args> <containerArgs> <output>。
     *
     * @param variantPrefix 子档前缀（hls 的 index/seg 文件名加前缀，见 {@link #variantPrefix}）
     */
    private List<String> buildCommand(TranscodeProfile profile, Path input, Path workdir,
                                      String variantPrefix) throws IOException {
        List<String> cmd = new ArrayList<>();
        cmd.add(cfg.ffmpegPath());
        cmd.add("-y");
        cmd.add("-i");
        cmd.add(input.toString());
        cmd.addAll(TranscodeProfiles.tokenize(profile.getArgs() == null ? "" : profile.getArgs()));

        String output = profile.getOutputPath();
        if (output == null || output.isBlank()) {
            output = TranscodeProfiles.Type.parse(profile.getType()).defaultOutput();
        }
        // 子档：index.m3u8 → index_{name}.m3u8，seg_%03d.ts → seg_{name}_%03d.ts
        String effectiveOutput = variantPrefix.isEmpty() ? output : prefixVariant(output, variantPrefix);

        // 容器参数：profile 覆盖 > 类型默认
        List<String> containerArgs = profile.getContainerArgs() != null && !profile.getContainerArgs().isBlank()
                ? TranscodeProfiles.tokenize(profile.getContainerArgs())
                : TranscodeProfiles.Type.parse(profile.getType()).containerArgs();
        cmd.addAll(replaceVariantTokens(containerArgs, variantPrefix));

        Path out = workdir.resolve(effectiveOutput);
        if (effectiveOutput.indexOf('/') >= 0) {
            Files.createDirectories(out.getParent());
        }
        cmd.add(out.toString());
        return cmd;
    }

    /** 把输出模板里的 index/seg 文件名加上子档前缀 */
    private static String prefixVariant(String output, String variantPrefix) {
        return output.replace("index.", "index_" + variantPrefix)
                .replace("seg_", "seg_" + variantPrefix);
    }

    /** 容器参数里的 seg_%03d.ts 等也要同步加前缀 */
    private static List<String> replaceVariantTokens(List<String> tokens, String variantPrefix) {
        if (variantPrefix.isEmpty()) {
            return tokens;
        }
        List<String> out = new ArrayList<>(tokens.size());
        for (String t : tokens) {
            out.add(t.replace("seg_%03d.ts", "seg_" + variantPrefix + "%03d.ts"));
        }
        return out;
    }

    /**
     * 执行 ffmpeg 并完整读取其合并输出（防止管道缓冲写满导致死锁）。
     *
     * @param outputTail 出参：进程输出最后 3 行，失败时写入任务错误信息便于排障
     */
    private int run(List<String> cmd, List<String> outputTail) throws IOException, InterruptedException {
        ProcessBuilder pb = new ProcessBuilder(cmd).redirectErrorStream(true);
        Process p = pb.start();
        List<String> lines = new ArrayList<>();
        try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
            String line;
            while ((line = r.readLine()) != null) {
                lines.add(line);
                if (lines.size() > 500) {
                    lines.remove(0);
                }
            }
        }
        int code = p.waitFor();
        int from = Math.max(0, lines.size() - 3);
        outputTail.addAll(lines.subList(from, lines.size()));
        return code;
    }

    private void setProgress(String id, String status, int progress) {
        db.tx(s -> db.mapper(s, TranscodeMapper.class).updateProgress(id, status, progress));
    }

    private void markFailed(String id, String reason) {
        try {
            TranscodeTask t = new TranscodeTask();
            t.setId(id);
            t.setStatus(TranscodeTask.FAILED);
            t.setProgress(0);
            t.setErrorMsg(reason == null ? "unknown" : truncate(reason, 480));
            t.setFinishedAt(LocalDateTime.now());
            db.tx(s -> db.mapper(s, TranscodeMapper.class).updateResult(t));
        } catch (Exception e) {
            log.error("标记失败时异常 id={} : {}", id, e.toString());
        }
    }

    private String truncate(String s, int max) {
        return s.length() <= max ? s : s.substring(0, max);
    }

    private void deleteTreeQuietly(Path dir) {
        try (Stream<Path> walk = Files.walk(dir)) {
            walk.sorted(Comparator.reverseOrder()).forEach(this::deleteFileQuietly);
        } catch (IOException ignored) {
        }
    }

    private void deleteFileQuietly(Path p) {
        try {
            Files.deleteIfExists(p);
        } catch (IOException ignored) {
        }
    }

    private void sleep(long ms) {
        try {
            Thread.sleep(ms);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    @Override
    public void close() {
        running = false;
        workers.shutdown();
        try {
            if (!workers.awaitTermination(5, TimeUnit.SECONDS)) {
                workers.shutdownNow();
            }
        } catch (InterruptedException e) {
            workers.shutdownNow();
            Thread.currentThread().interrupt();
        }
    }
}